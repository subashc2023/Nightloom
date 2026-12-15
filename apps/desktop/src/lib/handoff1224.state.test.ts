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

// Item 1224 (his bug, 2026-12-07 9:33 PM: "why are chats still auto
// handoffing … in order to actually test compaction"). His "Exam 4" chat, at
// 192k of 1M (108k under its line), ended an ordinary reply holding a next
// chat's prompt while he was away from the window; Nightloom started "Exam 5"
// and sent the prompt with no click (544's `handOffUnattended`, route
// "unattended" in handoffs.jsonl). Compaction is the default (blocker 2417):
// no path starts the next chat, sends its prompt or queues the wrap-up
// without his click. The real `state.svelte.ts`, only the backend scripted.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(async () => new Promise(() => {})),
  canSendInChat: vi.fn(async () => null),
  reserveChatAgent: vi.fn(async () => true),
  armWake: vi.fn(async () => null),
  scheduleLog: vi.fn(async () => null),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  openSession: vi.fn(async () => {
    throw new Error("no chat is opened by itself");
  }),
  planUsage: vi.fn(async () => null),
  notify: vi.fn(async () => null),
  continueChat: vi.fn(async () => "chat-next"),
  chatHistoryMeta: vi.fn(async () => null),
  continueSession: vi.fn(async () => ({ session: "chat-next", events: [], forked: true })),
  idleSeconds: vi.fn(async () => 0),
  powerHold: vi.fn(async () => null),
  autoCompactChat: vi.fn(async () => ({ never: false, takes: false })),
}));

const api = await import("./api");
const { app, clearResumes, switchAside } = await import("./state.svelte");
const resumesMod = await import("./state/resumes.svelte");
const { checkAwayHandoffs, noteTurnLimit } = resumesMod;
const { handoff, markAttended, markUnattended, noteActivity, noteAgentTurnEnd, noteCompacted, resetHandoff, setMarkAt } = await import("./handoff.svelte");

const HOME = { id: "p-college", name: "College" };
const EXAM4 = "chat-exam4";
const OTHER = "chat-other";
const ok = { delivered: [], notices: [], is_error: false, refused: [], limit: null };
const REPLY =
  "Upload the final's study guide, then start the new chat with this:\n\n<handoff>\nFinal exam prep for ICS 51. First read the thread's Start here.\n</handoff>\n";

function look(chat: string | null) {
  app.activeSessionId = chat;
  app.project = HOME as never;
}
async function settle(): Promise<void> {
  for (let i = 0; i < 60; i++) await Promise.resolve();
}
/** He has left: nothing typed for 10 min, no input on the Mac for 15. */
function leave() {
  noteActivity(Date.now() - 600_000);
  vi.mocked(api.idleSeconds).mockImplementation(async () => 900);
}
/** Nothing went to any chat, no next chat started, no wrap-up queued or armed. */
function nothingWent() {
  expect(api.continueChat).not.toHaveBeenCalled();
  expect(api.continueSession).not.toHaveBeenCalled();
  expect(api.sendAgent).not.toHaveBeenCalled();
  expect(api.powerHold).not.toHaveBeenCalledWith("handoff", true);
  expect(handoff.queuedId).toBe(0);
  for (const call of vi.mocked(api.armWake).mock.calls) if (call[0] === "handoff-away") expect(call[1]).toBeNull();
}

beforeEach(() => {
  vi.clearAllMocks();
  clearResumes();
  resetHandoff();
  for (const k of Object.keys(app.background)) delete app.background[k];
  for (const c of [EXAM4, OTHER, "chat-next"]) {
    markAttended(c);
    setMarkAt("chat", c, null);
  }
  app.connection = { engine: "claude-code", contextLimit: 1_000_000 } as never;
  app.busy = false;
  app.toasts = [];
  app.sessions = [];
  app.limitPause = null;
  app.events = [
    { event: "user_message", text: "what's next" },
    { event: "assistant_message", text: REPLY },
  ] as never;
  noteActivity(Date.now());
  vi.mocked(api.idleSeconds).mockImplementation(async () => 0);
});

describe("1224 — no chat hands off without his click", () => {
  it("his shot: an ordinary reply below the line holds a next chat's prompt, he is away, on screen — nothing starts", async () => {
    look(EXAM4);
    switchAside(EXAM4);
    leave();
    noteAgentTurnEnd(EXAM4, 192_000, 1_000_000, app.events, true);
    expect(handoff.stage).toBe("idle");
    noteTurnLimit(EXAM4, ok as never, HOME, REPLY);
    await settle();
    await checkAwayHandoffs();
    await settle();
    nothingWent();
  });

  it("the same reply in an unattended chat off screen — nothing starts", async () => {
    look(EXAM4);
    switchAside(EXAM4);
    markUnattended(EXAM4);
    look(OTHER);
    leave();
    noteTurnLimit(EXAM4, ok as never, HOME, REPLY);
    await settle();
    nothingWent();
  });

  it("past the line and away: no wrap-up is queued or sent, the card waits; the clock's compaction puts it away", async () => {
    look(EXAM4);
    switchAside(EXAM4);
    leave();
    // The crossing itself, with him away.
    noteAgentTurnEnd(EXAM4, 800_000, 1_000_000, [], true);
    expect(handoff.stage).toBe("due");
    // A later turn's end in a chat Nightloom last drove.
    markUnattended(EXAM4);
    noteAgentTurnEnd(EXAM4, 810_000, 1_000_000, [], true);
    // The away check, with compaction off for this chat (the clock does not take it).
    await checkAwayHandoffs();
    await settle();
    nothingWent();
    expect(handoff.stage).toBe("due");
    // The auto-compact clock (1063) compacts it before its cache goes cold.
    noteCompacted(EXAM4);
    expect(handoff.stage).toBe("idle");
    nothingWent();
  });

  it("no engine's turn end hands off: ChatGPT/Gemini's `noteCodexHandOff` is gone", () => {
    expect("noteCodexHandOff" in resumesMod).toBe(false);
  });
});

// Item 1277 (2026-12-14, his "we're already done with handoff"): with the app's own setting, a reading past the
// mark — 311k of a 1M window, like his aside's chat — raises no notice, present or away; the chat stays idle.
describe("item 1277: no notice by itself", () => {
  it("a turn's end past the mark leaves the chat idle, present or away", () => {
    autoNotice1277.on = false;
    look(EXAM4);
    noteAgentTurnEnd(EXAM4, 311_000, 1_000_000, [], true);
    expect(handoff.stage).toBe("idle");
    leave();
    noteAgentTurnEnd(EXAM4, 320_000, 1_000_000, [], false);
    expect(handoff.stage).toBe("idle");
    expect(api.sendAgent).not.toHaveBeenCalled();
  });
});
