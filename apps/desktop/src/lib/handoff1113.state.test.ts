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

// Item 1113 (his bug, 2026-12-02 5:49 PM, PoC 6: "wtf so it first compacted
// n then handed off based on the compacted history??? thats like least
// optimal no?"): compaction and hand-off exclude each other.
// (a) a compaction puts the chat's hand-off card away; it comes back only
//     when a reading passes the mark again;
// (b) the away wrap-up yields to the auto-compact clock (his answer, 1110),
//     and never fires on a card the open chat's compaction made stale;
// (c) a chat already handed off is never wrapped up again;
// (d) Undo brings the full chat's reading back, and the card with it.
// The real state modules with only the backend scripted, as
// `handoff912.state.test.ts` does.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(),
  canSendInChat: vi.fn(async () => null),
  reserveChatAgent: vi.fn(async () => true),
  armWake: vi.fn(async () => null),
  scheduleLog: vi.fn(async () => null),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
  notify: vi.fn(async () => null),
  chatHistoryMeta: vi.fn(async () => null),
  idleSeconds: vi.fn(async () => 0),
  powerHold: vi.fn(async () => null),
  autoCompactChat: vi.fn(async () => ({ never: false, takes: false })),
  uncompactClaude: vi.fn(async () => null),
}));

const api = await import("./api");
const { app, clearResumes, switchAside } = await import("./state.svelte");
const { checkAwayHandoffs } = await import("./state/resumes.svelte");
const { handedOff, handoff, markAttended, markUnattended, noteActivity, noteAgentTurnEnd, noteCompacted, noteFill, noteRewound, resetHandoff, setMarkAt, waitingCards } =
  await import("./handoff.svelte");
const { freshlyCompacted } = await import("./autoCompact");
const { undoCompact } = await import("./compactCc.svelte");
const { drafts } = await import("./drafts.svelte");
const autoCompactSrc = (await import("./autoCompact.svelte.ts?raw")).default;
const { resetViewState } = await import("./viewState");

const PROJECT = { id: "p-value", name: "Value generalization" };
const A = "chat-poc6";
const NEXT = "chat-poc7";
const LIMIT = 400_000;
const PAST = 310_000; // past the 70% mark of 400k, as PoC 6 was at 8:00 AM

const send = vi.mocked(api.sendAgent);
const takes = vi.mocked(api.autoCompactChat);

async function settle(): Promise<void> {
  for (let i = 0; i < 60; i++) await Promise.resolve();
}
function leave() {
  noteActivity(Date.now() - 600_000);
  vi.mocked(api.idleSeconds).mockImplementation(async () => 900);
}
/** PoC 6 on screen, its card up after a turn that ended a moment ago. */
function cardUp() {
  app.activeSessionId = A;
  app.project = PROJECT as never;
  switchAside(A);
  noteAgentTurnEnd(A, PAST, LIMIT, [], true);
  expect([handoff.chat, handoff.stage]).toEqual([A, "due"]);
}
const queued = (chat: string) => (drafts as unknown as { queues?: Record<string, unknown[]> }).queues?.[chat] ?? null;

const disk = new Map<string, string>();
const fakeStorage = { getItem: (k: string) => disk.get(k) ?? null, setItem: (k: string, v: string) => void disk.set(k, v) };

beforeEach(() => {
  vi.clearAllMocks();
  disk.clear();
  resetViewState(fakeStorage);
  clearResumes();
  resetHandoff();
  for (const k of Object.keys(app.background)) delete app.background[k];
  for (const c of [A, NEXT]) {
    markAttended(c);
    setMarkAt("chat", c, null);
  }
  app.connection = { engine: "claude-code", contextLimit: LIMIT } as never;
  app.busy = false;
  app.sessions = [];
  app.events = [];
  noteActivity(Date.now());
  vi.mocked(api.idleSeconds).mockImplementation(async () => 0);
  takes.mockImplementation(async () => ({ never: false, takes: false }));
  send.mockReset();
  send.mockImplementation((() => new Promise(() => {})) as never);
});

describe("1113 (a) — a compaction puts the hand-off card away", () => {
  it("the card goes, the away check sends nothing, and a later reading past the mark brings it back", async () => {
    cardUp();
    noteCompacted(A);
    expect(handoff.stage).toBe("idle");
    expect(waitingCards()).toEqual([]);
    leave();
    await checkAwayHandoffs();
    await settle();
    expect(send).not.toHaveBeenCalled();
    // The compacted chat's own reply, well under the mark: still no card.
    noteAgentTurnEnd(A, 40_000, LIMIT, [], true);
    expect(handoff.stage).toBe("idle");
    // It fills past the mark again: the card is back.
    noteAgentTurnEnd(A, PAST, LIMIT, [], true);
    expect(handoff.stage).toBe("due");
  });

  it("a crossing while he is away queues nothing (1224; was 544's queued wrap-up), and the compaction puts the card away", () => {
    app.activeSessionId = A;
    noteFill(A, 10_000, LIMIT, true, [], true);
    noteFill(A, PAST, LIMIT, true, [], true);
    expect(handoff.queuedId).toBe(0);
    noteCompacted(A);
    expect(handoff.queuedId).toBe(0);
    expect(handoff.stage).toBe("idle");
    const q = queued(A);
    if (q) expect(q).toHaveLength(0);
  });

  it("a chat not on screen: its kept card goes too", () => {
    cardUp();
    app.activeSessionId = NEXT;
    noteAgentTurnEnd(NEXT, 10_000, LIMIT, [], true);
    expect(waitingCards()).toEqual([A]);
    noteCompacted(A);
    expect(waitingCards()).toEqual([]);
  });

  it("every compaction event (click, auto-cold, fly) is wired to it", () => {
    expect(autoCompactSrc).toMatch(/if \(e\.stage === "done"\) noteCompacted\(e\.chat\);/);
  });
});

// ~~1113 (b): the away wrap-up yields when the clock will compact, else goes~~
// — item 1224 (2026-12-07): the away wrap-up is gone; the clock (1063) is the
// only thing that acts on a chat he left past its mark.
describe("1224 (was 1113 b) — the away check never sends; the compaction is the only automatic step", () => {
  for (const [name, answer] of [
    ["the clock will compact it", async () => ({ never: false, takes: true })],
    ["the clock will not (off, never, tried, cold)", async () => ({ never: false, takes: false })],
    [
      "an older backend that says nothing",
      async () => {
        throw new Error("unknown command");
      },
    ],
  ] as const) {
    it(`${name}: nothing is sent, the card waits`, async () => {
      cardUp();
      takes.mockImplementation(answer as never);
      leave();
      await checkAwayHandoffs();
      await settle();
      expect(send).not.toHaveBeenCalled();
      expect(handoff.stage).toBe("due");
    });
  }

  it("a card the open chat's compaction made stale (an event the window missed) is never wrapped up", async () => {
    cardUp();
    const compaction = {
      event: "hand_off",
      brief: "# Carried ledger",
      context: PAST,
      reason: "compact",
      at: "2026-12-02T16:00:57Z",
      compact: { from_session: "cli-full", record: "r", turn: "T0257", trigger: "auto-cold" },
    };
    app.events = [{ event: "assistant_message", blocks: [], at: "2026-12-02T07:36:00Z" }, compaction] as never;
    expect(freshlyCompacted(app.events)).toBe(true);
    leave();
    await checkAwayHandoffs();
    await settle();
    expect(send).not.toHaveBeenCalled();
    // Undone (the session it left recorded again): not compacted any more.
    expect(freshlyCompacted([...app.events, { event: "agent_session", id: "cli-full" }] as never)).toBe(false);
    // A reply after it: the chat runs on the ledger, its own readings count.
    expect(freshlyCompacted([...app.events, { event: "assistant_message", blocks: [] }] as never)).toBe(false);
  });
});

describe("1113 (c) — a chat already handed off is never wrapped up again", () => {
  function handedToNext() {
    app.sessions = [{ id: NEXT, forked_from: { session: A, index: 258, reason: "handoff" } }] as never;
  }

  it("its card does not wait for the away check, and nothing is sent", async () => {
    cardUp();
    handedToNext();
    expect(handedOff(A)).toBe(true);
    expect(waitingCards()).toEqual([]);
    leave();
    await checkAwayHandoffs();
    await settle();
    expect(send).not.toHaveBeenCalled();
  });

  it("no reading queues its wrap-up, even an unattended chat crossing the mark with him away", () => {
    handedToNext();
    markUnattended(A);
    app.activeSessionId = A;
    noteFill(A, 10_000, LIMIT, true, [], true);
    noteFill(A, PAST, LIMIT, true, [], true);
    expect(handoff.queuedId).toBe(0);
  });

  it("a fork that is not a hand-off does not count", () => {
    app.sessions = [{ id: NEXT, forked_from: { session: A, index: 3, reason: "edit" } }] as never;
    expect(handedOff(A)).toBe(false);
  });
});

describe("1113 (d) — Undo of a compaction", () => {
  it("brings the full chat's reading back: past the mark, the card returns (read as a rewind: nothing queued)", () => {
    cardUp();
    noteCompacted(A);
    expect(handoff.stage).toBe("idle");
    noteRewound(A, PAST, LIMIT);
    expect(handoff.stage).toBe("due");
    expect(handoff.queuedId).toBe(0);
  });

  it("every Undo that went through tells the window, which re-reads the open chat", async () => {
    const seen: string[] = [];
    const { onCompactUndone } = await import("./compactCc.svelte");
    onCompactUndone((c) => seen.push(c));
    expect(await undoCompact(A, PROJECT.id, () => {}, () => {}, [])).toBe(true);
    expect(seen).toEqual([A]);
    vi.mocked(api.uncompactClaude).mockImplementationOnce(async () => {
      throw new Error("no");
    });
    expect(await undoCompact(A, PROJECT.id, () => {}, () => {}, [])).toBe(false);
    expect(seen).toEqual([A]);
    expect(autoCompactSrc).toMatch(/onCompactUndone\(\(chat\) => \{\s*if \(chat === app\.activeSessionId\) noteRewound\(/);
  });
});
