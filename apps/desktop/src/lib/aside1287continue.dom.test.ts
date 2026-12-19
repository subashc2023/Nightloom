// @vitest-environment happy-dom
/*
 * Item 1287 (his words, 2026-12-15: "clearly I was seeing something that either wasn't meant for me or was meant for
 * something else … it's talking about me in the third person"): his PoC 7 labeling aside ended a reply with
 * `<continue-later at="+80m">…</continue-later>` — drawn as bare words and never scheduled, because only a main
 * chat's turn end read the tag. An aside's turn end now makes the same entry (keyed by its thread's uid), the same
 * clock sends it into that aside — off screen, in its own chat — and the reply draws the tag as a labelled note.
 */
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Aside } from "./state.svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
const calls: { cmd: string; args: Record<string, unknown> }[] = [];
/** What each `ask_aside` answers, in order; empty → a plain answer. */
const answers: Record<string, unknown>[] = [];
const plain = { answer: "an answer", is_error: false, notices: [], cache_read: 0, changes: [], pin: { session: "sess-b-aside", mode: "pinned" } };
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    if (cmd === "transcript") return [];
    if (cmd === "ask_aside") {
      const a = answers.shift();
      if (a && "throw" in a) throw a.throw;
      return { ...plain, ...(a ?? {}) };
    }
    return null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app, asideOf, asideStash, followUpAside, resumes, clearResumes, limitWakeDue } = await import("./state.svelte");
const { chatHome } = await import("./state/asides.svelte");
const { asideResumeClick, asideResumeOf } = await import("./state/resumes.svelte");
const { chatChoice } = await import("./state/connection.svelte");
const { asideResumeKey, continueMessage, readResumes, writeResumes, CONTINUE_MIN_MS } = await import("./chatResume");
const { RESUME_MARGIN_MS } = await import("./limit");
const { renderReply } = await import("./markdown");

const ASK = 'Checked the labels.\n\n<continue-later at="+80m">Check whether the fact-label rerun finished, then write the morning report.</continue-later>';
const KEY = asideResumeKey("uid-1");

function thread(id: number, over: Partial<Aside> = {}): Aside {
  return {
    id,
    uid: `uid-${id}`,
    quote: null,
    draft: false,
    anchor: null,
    turns: [{ seq: 9000 + id, question: "earlier", partial: "earlier answer", answer: "earlier answer", error: null, cancelled: false, cacheRead: 0, pinned: true }],
    cli: { session: "sess-b-aside", baseSession: "sess-b", sync: 1 },
    ...over,
  } as unknown as Aside;
}

const asks = () => calls.filter((c) => c.cmd === "ask_aside");
const logs = () => calls.filter((c) => c.cmd === "schedule_log").map((c) => String(c.args.line ?? c.args.text ?? JSON.stringify(c.args)));
async function settle(): Promise<void> {
  for (let i = 0; i < 60; i++) await Promise.resolve();
}

beforeEach(() => {
  calls.length = 0;
  answers.length = 0;
  clearResumes();
  asideStash.clear();
  app.asides = [];
  app.events = [];
  app.busy = false;
  app.toasts = [];
  // Another chat is open, on another engine: the aside's own chat decides.
  app.activeSessionId = "chat-a";
  app.connection = { engine: "codex" } as never;
  chatChoice.choices.chats["chat-b"] = { engine: "claude-code", provider: "", model: "", agentModel: "opus" };
  chatHome.set("chat-b", { project: "proj-b", name: "B's project" });
});

/** Chat B's aside, off screen, answers `ASK` to a follow-up. */
async function askedOffScreen(): Promise<Aside> {
  asideStash.set("chat-b", [thread(1)]);
  const a = asideOf("chat-b", 1)!;
  answers.push({ answer: ASK });
  await followUpAside("label the rest", a);
  return a;
}

describe("1287: an aside's <continue-later> is scheduled like a chat's", () => {
  it("off screen, another chat open: the answer makes the thread's own entry, in its chat and project, logged", async () => {
    const before = Date.now();
    const a = await askedOffScreen();
    const r = resumes[KEY];
    expect(r).toBeDefined();
    expect(r!.why).toBe("asked");
    expect(r!.aside).toEqual({ chat: "chat-b", uid: "uid-1" });
    expect(r!.project.id).toBe("proj-b");
    expect(r!.at! - before).toBeGreaterThanOrEqual(80 * 60_000 - 1000);
    expect(r!.at! - Date.now()).toBeLessThanOrEqual(80 * 60_000 + 1000);
    expect(r!.text).toBe(continueMessage({ text: "Check whether the fact-label rerun finished, then write the morning report." }));
    expect(r!.pause?.text).toMatch(/^This aside asked Nightloom to continue it then/);
    expect(asideResumeOf(a)).toBe(r);
    // The open chat's card is untouched: the entry is the aside's.
    expect(app.limitPause).toBeNull();
    expect(logs().some((l) => /resume asked aside:uid-1/.test(l))).toBe(true);
    // Its chat's agent spec is kept for the time (another project may be open then).
    expect(calls.some((c) => c.cmd === "reserve_chat_agent" && c.args.chat === "chat-b")).toBe(true);
  });

  it("1363: his follow-up 10 min later answered with the same +80m ask keeps the first time (~70 min left)", async () => {
    const a = await askedOffScreen();
    const first = resumes[KEY]!.at!;
    const t = Date.now();
    const spy = vi.spyOn(Date, "now").mockImplementation(() => t + 10 * 60_000);
    try {
      answers.push({ answer: ASK });
      await followUpAside("and the rest?", a);
      expect(resumes[KEY]!.at).toBe(first);
      expect(resumes[KEY]!.pause?.movedFromMs).toBeUndefined();
      expect(logs().some((l) => /resume asked aside:uid-1 .* kept/.test(l))).toBe(true);
      // Another time moves it, and says from when.
      answers.push({ answer: ASK.replace("+80m", "+20m") });
      await followUpAside("sooner?", a);
      expect(resumes[KEY]!.at! - (t + 10 * 60_000)).toBe(20 * 60_000);
      expect(resumes[KEY]!.pause?.movedFromMs).toBe(first);
    } finally {
      spy.mockRestore();
    }
  });

  it("at its time the continue message goes into that aside, off screen, by its own send; a plain answer ends it", async () => {
    const a = await askedOffScreen();
    resumes[KEY]!.at = Date.now() - 1000;
    calls.length = 0;
    limitWakeDue();
    await settle();
    const sent = asks();
    expect(sent).toHaveLength(1);
    expect(sent[0]!.args).toMatchObject({ chat: "chat-b", project: "proj-b" });
    expect(String(sent[0]!.args.text)).toContain("[Nightloom, not from Swaraag: you asked to be continued");
    expect((sent[0]!.args.pin as { session?: string }).session).toBe("sess-b-aside");
    expect(a.turns).toHaveLength(3);
    expect(a.turns[2]!.answer).toBe("an answer");
    expect(resumes[KEY]).toBeUndefined();
    expect(logs().some((l) => /resume sent aside:uid-1/.test(l))).toBe(true);
    // Nothing was sent into the open chat.
    expect(calls.some((c) => c.cmd === "send_agent")).toBe(false);
  });

  it("the continued answer that asks again makes the next entry — every time, unattended", async () => {
    await askedOffScreen();
    resumes[KEY]!.at = Date.now() - 1000;
    answers.push({ answer: ASK.replace("+80m", "+2h") });
    limitWakeDue();
    await settle();
    expect(resumes[KEY]?.why).toBe("asked");
    expect(resumes[KEY]!.at! - Date.now()).toBeGreaterThan(110 * 60_000);
  });

  it("he sends into the aside before the time: the entry is dropped (that message continued it)", async () => {
    const a = await askedOffScreen();
    await followUpAside("actually, stop", a);
    expect(resumes[KEY]).toBeUndefined();
  });

  it("a failed answer, a stop, a tag inside a code block: no entry", async () => {
    asideStash.set("chat-b", [thread(1)]);
    const a = asideOf("chat-b", 1)!;
    answers.push({ answer: ASK, is_error: true, notices: ["boom"] });
    await followUpAside("q", a);
    expect(resumes[KEY]).toBeUndefined();
    answers.push({ answer: 'Like this:\n\n```\n<continue-later at="reset">x</continue-later>\n```\n' });
    await followUpAside("q2", a);
    expect(resumes[KEY]).toBeUndefined();
  });

  it("a hand-off block does not swallow the ask in an aside (it never hands off, item 1277)", async () => {
    asideStash.set("chat-b", [thread(1)]);
    const a = asideOf("chat-b", 1)!;
    answers.push({ answer: `<handoff>\nNext chat: go on.\n</handoff>\n\n${ASK}` });
    await followUpAside("q", a);
    expect(resumes[KEY]?.why).toBe("asked");
  });

  it("the usage limit stops the aside: its entry is timed for the reset and continues it by itself", async () => {
    asideStash.set("chat-b", [thread(1)]);
    const a = asideOf("chat-b", 1)!;
    const reset = Date.now() + 3600_000;
    answers.push({ answer: "partial", limit: { resets_at: reset / 1000, window: "five_hour", text: "You've hit your session limit", subagents: [] } });
    await followUpAside("q", a);
    const r = resumes[KEY]!;
    expect(r.why).toBe("limit");
    expect(r.at).toBe(reset + RESUME_MARGIN_MS);
    expect(r.aside).toEqual({ chat: "chat-b", uid: "uid-1" });
    expect(a.turns[1]!.limit).toBeDefined();
    r.at = Date.now() - 1000;
    limitWakeDue();
    await settle();
    expect(asks()).toHaveLength(2);
    expect(String(asks()[1]!.args.text)).toContain("usage limit");
    expect(resumes[KEY]).toBeUndefined();
  });

  it("the aside was closed before its time: the entry is dropped, nothing is sent", async () => {
    await askedOffScreen();
    asideStash.set("chat-b", []);
    resumes[KEY]!.at = Date.now() - 1000;
    calls.length = 0;
    limitWakeDue();
    await settle();
    expect(asks()).toHaveLength(0);
    expect(resumes[KEY]).toBeUndefined();
  });

  it("not sent (its chat's project not open since launch): the entry is kept for his click, off the clock", async () => {
    await askedOffScreen();
    resumes[KEY]!.at = Date.now() - 1000;
    answers.push({ throw: "Not sent — this aside's chat is in a project Nightloom has not opened since launch" });
    limitWakeDue();
    await settle();
    expect(resumes[KEY]).toBeDefined();
    expect(resumes[KEY]!.at).toBeNull();
    expect(resumes[KEY]!.note).toMatch(/Not sent/);
  });

  it("the card's Cancel stops the time; pressed again it sets it again (never sooner than the floor)", async () => {
    const a = await askedOffScreen();
    asideResumeClick(a);
    expect(resumes[KEY]!.at).toBeNull();
    asideResumeClick(a);
    expect(resumes[KEY]!.at! - Date.now()).toBeGreaterThan(CONTINUE_MIN_MS - 1000);
  });

  it("the open chat's own aside works the same (on screen)", async () => {
    app.activeSessionId = "chat-b";
    app.connection = { engine: "claude-code" } as never;
    app.project = { id: "proj-b", name: "B's project" } as never;
    const t = thread(2);
    app.asides = [t];
    answers.push({ answer: ASK });
    await followUpAside("q", app.asides[0]!);
    expect(resumes[asideResumeKey("uid-2")]?.aside).toEqual({ chat: "chat-b", uid: "uid-2" });
  });
});

describe("1287: entries survive a relaunch", () => {
  it("an aside's entry round-trips through the store with its thread; one without a readable thread is left out", async () => {
    await askedOffScreen();
    const back = readResumes(writeResumes(resumes));
    expect(back[KEY]).toEqual(JSON.parse(JSON.stringify(resumes[KEY])));
    expect(back[KEY]!.aside).toEqual({ chat: "chat-b", uid: "uid-1" });
    const raw = JSON.parse(writeResumes(resumes));
    raw["aside:nope"] = { ...raw[KEY], aside: { chat: "chat-b", uid: "other" } };
    raw["aside:bare"] = { ...raw[KEY], aside: undefined };
    const read = readResumes(JSON.stringify(raw));
    expect(read["aside:nope"]).toBeUndefined();
    expect(read["aside:bare"]).toBeUndefined();
    expect(read[KEY]).toBeDefined();
  });
});

describe("1287: the reply draws the tag as a labelled note, never bare words", () => {
  it("a line-start tag is a note with its time; the words are inside the note", () => {
    const html = renderReply(ASK);
    const box = document.createElement("div");
    box.innerHTML = html;
    const note = box.querySelector(".continue-note");
    expect(note).not.toBeNull();
    expect(note!.querySelector(".continue-note-label")!.textContent).toBe("Note to itself for when Nightloom continues it · in 80 min");
    expect(note!.querySelector(".continue-note-text")!.textContent).toContain("Check whether the fact-label rerun finished");
    // Nothing of it outside the note: the paragraph before is the reply's own.
    const outside = [...box.children].filter((c) => !c.classList.contains("continue-note")).map((c) => c.textContent).join(" ");
    expect(outside).not.toContain("fact-label");
    expect(html).not.toContain("&lt;continue-later");
  });

  it("reset / weekly / a clock time read in words; a tag shown in code stays code", () => {
    expect(renderReply('<continue-later at="reset">x</continue-later>')).toContain("after the 5-hour reset");
    expect(renderReply('<continue-later at="weekly">x</continue-later>')).toContain("after the weekly reset");
    expect(renderReply('<continue-later at="06:35">x</continue-later>')).toContain("at 06:35");
    expect(renderReply("<continue-later>x</continue-later>")).toContain("after the 5-hour reset");
    const code = renderReply('```\n<continue-later at="reset">x</continue-later>\n```\n');
    expect(code).not.toContain("continue-note");
    expect(renderReply('Use `<continue-later at="reset">x</continue-later>` in a reply.')).not.toContain("continue-note");
  });
});

const { releaseSpec } = await import("./scheduled.svelte");
const reserves = (keep: boolean) => calls.filter((c) => c.cmd === "reserve_chat_agent" && c.args.chat === "chat-b" && c.args.keep === keep);

describe("1287 review: the chat's agent spec kept for an aside continuation is let go when it leaves", () => {
  it("sent, answered with no new ask: released", async () => {
    await askedOffScreen();
    expect(reserves(true)).toHaveLength(1);
    resumes[KEY]!.at = Date.now() - 1000;
    limitWakeDue();
    await settle();
    expect(resumes[KEY]).toBeUndefined();
    expect(reserves(false)).toHaveLength(1);
  });

  it("sent, and the answer asks again: kept", async () => {
    await askedOffScreen();
    resumes[KEY]!.at = Date.now() - 1000;
    answers.push({ answer: ASK });
    limitWakeDue();
    await settle();
    expect(resumes[KEY]?.at).not.toBeNull();
    expect(reserves(false)).toHaveLength(0);
  });

  it("dropped (aside closed), cancelled, or ended by his own message: released", async () => {
    await askedOffScreen();
    asideStash.set("chat-b", []);
    resumes[KEY]!.at = Date.now() - 1000;
    limitWakeDue();
    await settle();
    expect(reserves(false)).toHaveLength(1);

    calls.length = 0;
    const a = await askedOffScreen();
    asideResumeClick(a);
    expect(reserves(false)).toHaveLength(1);

    calls.length = 0;
    await askedOffScreen();
    await followUpAside("never mind", asideOf("chat-b", 1)!);
    expect(resumes[KEY]).toBeUndefined();
    expect(reserves(false)).toHaveLength(1);
  });

  it("refused (not sent): kept for his retry", async () => {
    await askedOffScreen();
    resumes[KEY]!.at = Date.now() - 1000;
    answers.push({ throw: "Not sent — this aside's chat is in a project Nightloom has not opened since launch" });
    limitWakeDue();
    await settle();
    expect(reserves(false)).toHaveLength(0);
  });

  it("the chat's own scheduled message leaving does not let the spec go while an aside continuation waits", async () => {
    await askedOffScreen();
    releaseSpec("chat-b");
    expect(reserves(false)).toHaveLength(0);
    // A second aside of the same chat waiting keeps it when the first goes.
    asideStash.set("chat-b", [thread(1), thread(3)]);
    answers.push({ answer: ASK });
    await followUpAside("q", asideOf("chat-b", 3)!);
    await followUpAside("stop", asideOf("chat-b", 1)!);
    expect(resumes[KEY]).toBeUndefined();
    expect(resumes[asideResumeKey("uid-3")]).toBeDefined();
    expect(reserves(false)).toHaveLength(0);
  });
});
