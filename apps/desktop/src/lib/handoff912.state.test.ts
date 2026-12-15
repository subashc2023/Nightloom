import { beforeEach, describe, expect, it, vi } from "vitest";
// test-change: item 1277 (2026-12-14) — no reading raises the hand-off notice by itself any more
// (`autoNotice`, off in the app); these tests cover the notice's machinery, kept for his own Hand off,
// so they turn the old rule back on for themselves.
import { autoNotice as autoNotice1277 } from "./handoff.svelte";
import { afterEach as afterEach1277, beforeEach as beforeEach1277 } from "vitest";
beforeEach1277(() => {
  autoNotice1277.on = true;
});
afterEach1277(() => {
  autoNotice1277.on = false;
});

// Item 912 (his bug, 2026-11-23 3:25 PM: the card waited 1.5 h while he was
// away and nothing happened; his words: "if i like dont touch my mac for
// like 10min … nightloom should hold a caffeinate -dis during that period").
// ~~A card waiting in an idle chat was wrapped up once the Mac had been left
// for ten minutes, the chain ran on with no click, the Mac was held awake~~
// — removed 2026-12-07, item 1224 (his "why are chats still auto
// handoffing … in order to actually test compaction"). The real
// `state.svelte.ts` with only the backend scripted: the away check sends
// nothing, holds nothing and arms no wake, whatever the card's state; a chat
// he left past its mark is the auto-compact clock's (1063) or waits for him.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(),
  canSendInChat: vi.fn(async () => null),
  reserveChatAgent: vi.fn(async () => true),
  armWake: vi.fn(async () => null),
  scheduleLog: vi.fn(async () => null),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  openSession: vi.fn(async () => {
    throw new Error("the chain must not open a chat");
  }),
  planUsage: vi.fn(async () => null),
  notify: vi.fn(async () => null),
  continueChat: vi.fn(async () => "chat-next"),
  chatHistoryMeta: vi.fn(async () => null),
  continueSession: vi.fn(async () => ({ session: "chat-next", events: [], forked: true })),
  idleSeconds: vi.fn(async () => 0),
  powerHold: vi.fn(async () => null),
}));

const api = await import("./api");
const { app, clearResumes, switchAside } = await import("./state.svelte");
const { armAwayCheck, checkAwayHandoffs } = await import("./state/resumes.svelte");
const { handoff, markAttended, markUnattended, noteActivity, noteAgentTurnEnd, resetHandoff, setMarkAt, NEVER, warmForAwayWrapUp } = await import(
  "./handoff.svelte"
);
const { fold, setCardSize, unfold } = await import("./handoffFold.svelte");
const { resetViewState } = await import("./viewState");
const composerSrc = (await import("./Composer.svelte?raw")).default;

const COLLEGE = { id: "p-college", name: "College" };
const VALUE = { id: "p-value", name: "Value generalization" };
const A = "chat-a";
const OTHER = "chat-on-screen";
const LIMIT = 200_000;
const PAST = 150_000; // past the 70% mark of 200k

const send = vi.mocked(api.sendAgent);
const hold = vi.mocked(api.powerHold);
const turns = new Map<string, (r: unknown) => void>();

function look(chat: string | null, project: { id: string; name: string }) {
  app.activeSessionId = chat;
  app.project = project as never;
}
async function settle(): Promise<void> {
  for (let i = 0; i < 60; i++) await Promise.resolve();
}
/** He has left the Mac: nothing typed for 10 min, no input for 15. */
function leave() {
  noteActivity(Date.now() - 600_000);
  vi.mocked(api.idleSeconds).mockImplementation(async () => 900);
}

/** Chat A's card is up while he is present; then he moves to another chat,
 *  leaving A as Nightloom last drove it (unattended) — an off-screen card. */
function cardOffScreen() {
  look(A, COLLEGE);
  switchAside(A); // what opening a chat does: this launch knows where it lives
  noteAgentTurnEnd(A, PAST, LIMIT, [], true);
  expect([handoff.chat, handoff.stage, handoff.queuedId]).toEqual([A, "due", 0]);
  markUnattended(A);
  look(OTHER, VALUE);
  noteAgentTurnEnd(OTHER, 10_000, LIMIT, [], true);
}

/** The disk `viewState` keeps the card's size on (1106), shared across a "relaunch". */
const disk = new Map<string, string>();
const fakeStorage = { getItem: (k: string) => disk.get(k) ?? null, setItem: (k: string, v: string) => void disk.set(k, v) };

beforeEach(() => {
  vi.clearAllMocks();
  disk.clear();
  resetViewState(fakeStorage);
  clearResumes();
  resetHandoff();
  turns.clear();
  for (const k of Object.keys(app.background)) delete app.background[k];
  for (const c of [A, OTHER, "chat-next"]) {
    markAttended(c);
    setMarkAt("chat", c, null);
  }
  app.connection = { engine: "claude-code", contextLimit: LIMIT } as never;
  app.connecting = false;
  app.busy = false;
  app.error = null;
  app.toasts = [];
  app.sessions = [];
  app.events = [];
  app.limitPause = null;
  app.limitResumeAt = null;
  noteActivity(Date.now());
  vi.mocked(api.idleSeconds).mockImplementation(async () => 0);
  send.mockReset();
  send.mockImplementation(((...args: unknown[]) => {
    const target = args[7] as { chat: string } | undefined;
    return new Promise((r) => turns.set(target?.chat ?? "screen", r));
  }) as never);
});

describe("1224 (was 912) — the away check never wraps up, never starts a chain", () => {
  /** Nothing sent, nothing held, no wake armed for a time. */
  function nothing() {
    expect(send).not.toHaveBeenCalled();
    expect(api.continueChat).not.toHaveBeenCalled();
    expect(hold).not.toHaveBeenCalledWith("handoff", true);
    for (const call of vi.mocked(api.armWake).mock.calls) if (call[0] === "handoff-away") expect(call[1]).toBeNull();
  }

  it("on screen: he leaves the Mac for ten minutes with the card up — nothing is sent, the card waits", async () => {
    look(A, COLLEGE);
    noteAgentTurnEnd(A, PAST, LIMIT, [], true);
    expect(handoff.stage).toBe("due");
    armAwayCheck();
    leave();
    await checkAwayHandoffs();
    await settle();
    nothing();
    expect(handoff.stage).toBe("due");
    expect(handoff.queuedId).toBe(0);
  });

  it("off screen, an unattended chat's card: nothing is sent, no next chat, the Mac is not held", async () => {
    cardOffScreen();
    leave();
    await checkAwayHandoffs();
    await settle();
    nothing();
    expect(app.background["chat-next"]).toBeUndefined();
  });

  it("minimized or not (1106), a never mark (545) or none: the same nothing", async () => {
    look(A, COLLEGE);
    noteAgentTurnEnd(A, PAST, LIMIT, [], true);
    fold(A, "due");
    leave();
    await checkAwayHandoffs();
    unfold(A);
    setCardSize(A, "due", "mini");
    setMarkAt("chat", A, NEVER);
    await checkAwayHandoffs();
    await settle();
    nothing();
  });

  it("1105's pure rule is kept: a card raised with no turn this launch counts as cold", () => {
    expect(warmForAwayWrapUp("chat-opened-after-relaunch")).toBe(false);
  });

  it("wiring: the backend's handoff-away wake still has its listener, which only clears it", async () => {
    const schedSrc = (await import("./scheduleRuntime.ts?raw")).default;
    expect(schedSrc).toContain('e.payload === "handoff-away") void checkAwayHandoffs();');
    expect(composerSrc).toContain("untrack(() => armAwayCheck());");
    armAwayCheck();
    armAwayCheck();
    for (const call of vi.mocked(api.armWake).mock.calls) expect(call[1]).toBeNull();
  });
});
