import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// Item 1363 (his words, 2026-12-18: "it definitely restarts to fifty minutes every single time, which is bad"): his
// Colab chat ended four replies in two minutes with the same `<continue-later at="+50m">` (schedule.log 5:35–5:37 PM),
// and each set a fresh now + 50 min. The timer now counts to the moment it was first set for: a repeated ask keeps it;
// another time moves it, and the card says its reply did. The real `state.svelte.ts`, only the backend scripted.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(async () => new Promise(() => {})),
  reserveChatAgent: vi.fn(async () => true),
  armWake: vi.fn(async () => null),
  scheduleLog: vi.fn(async () => null),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
  notify: vi.fn(async () => null),
}));

const { app, clearResumes, resumes } = await import("./state.svelte");
const { noteTurnLimit } = await import("./state/resumes.svelte");
const { keepAskedTime, askedResume, readResumes, writeResumes } = await import("./chatResume");
const { RESUME_MARGIN_MS } = await import("./limit");

const CHAT = "chat-colab";
const HOME = { id: "p-research", name: "Research" };
const ok = { delivered: [], notices: [], is_error: false, refused: [], limit: null };
const ask = (at: string, what = "check the FP8 run") => `Waiting on the run.\n\n<continue-later at="${at}">${what}</continue-later>\n`;
const MIN = 60_000;
const T0 = Date.UTC(2026, 11, 19, 1, 35, 45);

let now = T0;
beforeEach(() => {
  now = T0;
  vi.spyOn(Date, "now").mockImplementation(() => now);
  clearResumes();
  app.connection = { engine: "claude-code", contextLimit: 200_000 } as never;
  app.activeSessionId = CHAT;
  app.project = HOME as never;
  app.planUsage = null;
});
afterEach(() => vi.restoreAllMocks());

const left = () => ((resumes[CHAT]!.at as number) - now) / MIN;

describe("1363: a continue-later timer counts to the time first set", () => {
  it("his case: a 50-min ask, then he sends and the reply asks +50m again 10 min later — ~40 min left, not 50", () => {
    noteTurnLimit(CHAT, ok as never, HOME, ask("+50m"));
    expect(left()).toBe(50);
    now += 10 * MIN;
    noteTurnLimit(CHAT, ok as never, HOME, ask("+50m", "check it again"));
    expect(left()).toBe(40);
    // The newer note is taken; the card's time and ring start stay the first ask's, and nothing says it moved.
    expect(resumes[CHAT]!.text).toContain("check it again");
    expect(resumes[CHAT]!.pause!.resetsAtMs! + RESUME_MARGIN_MS).toBe(T0 + 50 * MIN);
    expect(resumes[CHAT]!.pause!.hitAtMs).toBe(T0);
    expect(resumes[CHAT]!.pause!.movedFromMs).toBeUndefined();
  });

  it("four repeats in two minutes (his log) never push it out", () => {
    for (const dt of [0, 21_000, 79_000, 131_000]) {
      now = T0 + dt;
      noteTurnLimit(CHAT, ok as never, HOME, ask("+50m"));
    }
    expect(resumes[CHAT]!.at).toBe(T0 + 50 * MIN);
  });

  it("the same ask written another way (+50 min) is a repeat", () => {
    noteTurnLimit(CHAT, ok as never, HOME, ask("+50m"));
    now += 5 * MIN;
    noteTurnLimit(CHAT, ok as never, HOME, ask("+50 min"));
    expect(resumes[CHAT]!.at).toBe(T0 + 50 * MIN);
  });

  it("a reply asking another time moves it — the card says from when", () => {
    noteTurnLimit(CHAT, ok as never, HOME, ask("+50m"));
    now += 10 * MIN;
    noteTurnLimit(CHAT, ok as never, HOME, ask("+90m"));
    expect(left()).toBe(90);
    expect(resumes[CHAT]!.pause!.movedFromMs).toBe(T0 + 50 * MIN);
    expect(resumes[CHAT]!.pause!.hitAtMs).toBe(T0);
    // A repeat of the new ask keeps the new time and the note.
    now += 5 * MIN;
    noteTurnLimit(CHAT, ok as never, HOME, ask("+90m"));
    expect(resumes[CHAT]!.at).toBe(T0 + 100 * MIN);
    expect(resumes[CHAT]!.pause!.movedFromMs).toBe(T0 + 50 * MIN);
    // The card's pause is what the transcript shows (`showResume`).
    expect(app.limitPause?.movedFromMs).toBe(T0 + 50 * MIN);
  });

  it("a reply with no ask still ends it (543m), and the next ask starts fresh", () => {
    noteTurnLimit(CHAT, ok as never, HOME, ask("+50m"));
    now += 10 * MIN;
    noteTurnLimit(CHAT, ok as never, HOME, "Done.");
    expect(resumes[CHAT]).toBeUndefined();
    noteTurnLimit(CHAT, ok as never, HOME, ask("+50m"));
    expect(left()).toBe(50);
  });

  it("an ask after the first one's time has come is fresh", () => {
    noteTurnLimit(CHAT, ok as never, HOME, ask("+50m"));
    now += 51 * MIN;
    noteTurnLimit(CHAT, ok as never, HOME, ask("+50m"));
    expect(left()).toBe(50);
  });
});

describe("1363: keepAskedTime, pure", () => {
  const P = { id: null, name: null };
  it("an entry kept from before the field (no ask) is a repeat unless sooner; one he cancelled is not kept", () => {
    const first = askedResume("c", P, { at: "+50m", text: "" }, null, T0);
    const legacy = { ...first };
    delete legacy.ask;
    const later = T0 + 10 * MIN;
    expect(keepAskedTime(legacy, askedResume("c", P, { at: "+50m", text: "" }, null, later), later).at).toBe(T0 + 50 * MIN);
    expect(keepAskedTime(legacy, askedResume("c", P, { at: "+20m", text: "" }, null, later), later).at).toBe(later + 20 * MIN);
    const cancelled = { ...first, at: null };
    expect(keepAskedTime(cancelled, askedResume("c", P, { at: "+50m", text: "" }, null, later), later).at).toBe(later + 50 * MIN);
  });

  it("the ask and the moved time survive a relaunch", () => {
    const first = askedResume("c", P, { at: "+50m", text: "" }, null, T0);
    const moved = keepAskedTime(first, askedResume("c", P, { at: "+90m", text: "" }, null, T0 + MIN), T0 + MIN);
    const back = readResumes(writeResumes({ c: moved })).c!;
    expect(back.ask).toBe("+90m");
    expect(back.pause!.movedFromMs).toBe(T0 + 50 * MIN);
  });
});
