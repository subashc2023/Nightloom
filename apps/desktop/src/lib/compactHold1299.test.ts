import { beforeEach, describe, expect, it, vi } from "vitest";

/*
 * Nightshift item 1299 (his question, 2026-12-15): Send stayed live while a chat compacted, and a message sent
 * then went to the old session and silently aborted the compaction ("A message went in while compacting —
 * nothing changed"). Now a send mid-compaction waits in the queue with a line, and goes when it lands.
 * Against a stubbed backend.
 */
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(async () => ({ delivered: [], notices: [], is_error: false, refused: [] })),
  send: vi.fn(async () => null),
  injectMessage: vi.fn(async () => false),
  listSessions: vi.fn(async () => []),
  transcript: vi.fn(async () => []),
}));

const api = await import("./api");
const { drafts, enqueueMessage, readDraft, releaseCompactWaits, serializeDrafts, loadDrafts } = await import("./drafts.svelte");
const st = await import("./state.svelte");
const { app, openChatKey, remoteSend } = st;
const { compacting } = await import("./compactCc.svelte");
const { busyActing } = await import("./busySwap.svelte");
const { offerKey } = await import("./busySwap");
const { compactHolds, holds, noteHold, HOLD_STALE_MS } = await import("./compactHold.svelte");
const remoteSrc = (await import("./remoteHandlers.ts?raw")).default as string;
const asidesSrc = (await import("./state/asides.svelte.ts?raw")).default as string;
const busyRs = (await import("../../src-tauri/src/busy_stretch.rs?raw")).default as string;

const CHAT = "chat-1299";
const sendAgent = vi.mocked(api.sendAgent);

beforeEach(() => {
  vi.clearAllMocks();
  for (const k of Object.keys(drafts)) delete drafts[k];
  for (const k of Object.keys(compacting)) delete compacting[k];
  for (const k of Object.keys(holds)) delete holds[k];
  for (const k of Object.keys(busyActing)) delete busyActing[k];
  app.project = { id: "p1", name: "P" } as never;
  app.activeSessionId = CHAT;
  app.sessions = [{ id: CHAT, title: "Research" }] as never;
  app.events = [];
  app.busy = false;
  app.parked = null;
  app.error = null;
  app.toasts = [];
  app.pendingApprovals = [];
  app.limitPause = null;
  app.view = "chat";
  app.draft.engine = "claude-code";
  app.connection = { engine: "claude-code", provider: "claude-code", model: "m", tools: [] } as never;
});

describe("1299: the phone's message while the chat compacts", () => {
  it("waits in the Mac's queue with the compaction mark, and no turn starts in the old session", async () => {
    compacting[CHAT] = { stage: "running", message: "" };
    const out = await remoteSend(CHAT, "from the phone");
    expect(out).toBe("queued");
    expect(sendAgent).not.toHaveBeenCalled();
    const row = readDraft(openChatKey()).queue[0]!;
    expect(row.text).toBe("from the phone");
    expect(row.compactWait).toBe(true);
  });

  it("goes at once when nothing compacts (unchanged)", async () => {
    await remoteSend(CHAT, "plain");
    expect(sendAgent).toHaveBeenCalledTimes(1);
    expect(readDraft(openChatKey()).queue).toHaveLength(0);
  });
});

describe("1299: what holds a send", () => {
  it("the chat's own compaction, running only", () => {
    expect(compactHolds(CHAT)).toBe(false);
    compacting[CHAT] = { stage: "running" } as never;
    expect(compactHolds(CHAT)).toBe(true);
    compacting[CHAT] = { stage: "done" } as never;
    expect(compactHolds(CHAT)).toBe(false);
  });

  it("a pinned aside's compaction holds that aside only, not its chat; a lost 'off' expires", () => {
    const now = 1_000_000;
    noteHold(CHAT, "uid-a", true, now);
    expect(compactHolds(CHAT, "uid-a", now + 1000)).toBe(true);
    expect(compactHolds(CHAT, null, now + 1000)).toBe(false);
    expect(compactHolds(CHAT, "uid-b", now + 1000)).toBe(false);
    expect(compactHolds(CHAT, "uid-a", now + HOLD_STALE_MS + 1)).toBe(false);
    noteHold(CHAT, "uid-a", false, now);
    expect(compactHolds(CHAT, "uid-a", now + 1000)).toBe(false);
  });

  it("a chat's compaction does not hold its pinned aside (its own session)", () => {
    compacting[CHAT] = { stage: "running" } as never;
    expect(compactHolds(CHAT, "uid-a")).toBe(false);
  });

  it("his Continue from summary being written holds", () => {
    busyActing[offerKey(CHAT, null)] = true;
    expect(compactHolds(CHAT)).toBe(true);
  });

  it("the busy-stretch summary made unseen does not hold (a send is meant to cancel it, item 1271)", () => {
    const look = busyRs.slice(busyRs.indexOf("pub fn look("), busyRs.indexOf("/// Drop a held summary"));
    expect(look).not.toContain("emit_hold(");
  });
});

describe("1299: the held row", () => {
  it("keeps its mark across a restart, and loses it when the compaction ends", () => {
    const key = openChatKey();
    enqueueMessage(key, "held", [], [], true);
    enqueueMessage(key, "ordinary", []);
    const raw = serializeDrafts(drafts);
    const back = loadDrafts({ getItem: () => raw });
    expect(back[key]!.queue.map((q) => q.compactWait ?? false)).toEqual([true, false]);
    expect(releaseCompactWaits(key)).toBe(true);
    expect(readDraft(key).queue.some((q) => q.compactWait)).toBe(false);
    expect(releaseCompactWaits(key)).toBe(false);
  });

  it("the phone's aside refuses a pinned aside being compacted, keeping his words (source)", () => {
    expect(remoteSrc).toContain("compactHolds(here, a.uid)");
  });

  it("1299b: one thread rule — askAside and the phone's thread-less aside both read composerAsideThread", () => {
    const t = (partial: string, answer: string | null) => ({ seq: 1, question: "q", partial, answer, error: null, cancelled: false, cacheRead: 0 });
    const answered = { id: 1, quote: null, draft: false, turns: [t("a", "a")], anchor: null };
    const passage = { id: 2, quote: { text: "p" }, draft: false, turns: [t("b", "b")], anchor: null };
    app.asides = [answered, passage] as never;
    expect(st.composerAsideThread()?.id).toBe(1);
    // Asking, or nothing answered yet: a new card opens instead.
    app.asides = [{ ...answered, turns: [t("", null)] }] as never;
    expect(st.composerAsideThread()).toBeNull();
    app.asides = [];
    expect(remoteSrc).toContain("const on = composerAsideThread();");
    expect(asidesSrc).toContain("composerAsideThread() : null;");
  });
});
