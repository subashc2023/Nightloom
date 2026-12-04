import { beforeEach, describe, expect, it, vi } from "vitest";

// Item 1121, window half: a ChatGPT (Codex) chat runs what a Claude chat runs, down the same commands
// (`1121-contract-2026-12-03.md`), the backend mocked. One test per row of the usage pass's
// "Window half" table (`notes/runner-design/1121-usage-pass-2026-12-03.md`).

vi.mock("./rewindRestore", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./rewindRestore")>()),
  rewindFiles: vi.fn(async () => ({ files: [] })),
}));

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendCodex: vi.fn(),
  steerCodex: vi.fn(),
  rewind: vi.fn(async () => []),
  removeMessage: vi.fn(async () => ({ events: [] })),
  removeBlock: vi.fn(async () => ({ events: [] })),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
  notify: vi.fn(async () => null),
  idleSeconds: vi.fn(async () => 0),
  powerHold: vi.fn(async () => null),
  promptPending: vi.fn(async () => null),
  claudeAuthStatus: vi.fn(async () => null),
  codexStatus: vi.fn(async () => ({ installed: true, binary: "/x/codex", version: "1", signed_in: true, install_hint: "" })),
  codexModels: vi.fn(async () => []),
  compactClaude: vi.fn(),
}));

const api = await import("./api");
const restore = await import("./rewindRestore");
const { app, rewindTo, removeTurn, removeBlock, restoreBlock, stopSend } = await import("./state.svelte");
const { steerRow, STEER_KEPT } = await import("./state/queue.svelte");
const { enqueueMessage, readDraft } = await import("./drafts.svelte");
const { compactShown, compactBlock, compactTip, compactNow, activeCompact } = await import("./compactCc.svelte");
const { dividerWords, handOffsOf } = await import("./home");
const { undoOffered } = await import("./autoCompact");
const { takesFiles, splitChips } = await import("./attachFiles.svelte");
const { draftAside, blankAside } = await import("./state/asides.svelte");

const CHAT = "c0de0000-0000-4000-8000-000000001121";
const CONN = { engine: "codex", provider: "codex", model: "gpt-6-luna", contextLimit: 272_000, thinking: "default", tools: true, price: null, mcp: [], reviewers: [], workspace: "/w", search: null, knowledge: null, agent: null, folders: [] } as never;
const toastTexts = () => app.toasts.map((t) => t.text);
const AT = "2026-12-03T17:00:00.000Z";
const LOG = [
  { event: "user_message", text: "make a file", at: AT },
  { event: "assistant_message", blocks: [{ type: "tool_use", id: "t1", name: "Write", input: { file_path: "/w/a.txt" } }, { type: "text", text: "done" }], at: AT },
] as never[];

beforeEach(() => {
  vi.clearAllMocks();
  app.activeSessionId = CHAT;
  app.connection = CONN;
  app.busy = false;
  app.error = null;
  app.events = LOG.slice();
  app.toasts.length = 0;
  app.rewindConfirm = null;
  app.asides.length = 0;
  stopSend.key = null;
  stopSend.qid = null;
});

describe("rewind on a ChatGPT chat", () => {
  it("Rewind: the log rewinds by the same command, with no files confirm, and the toast says files stay", async () => {
    await rewindTo(0, true);
    expect(api.rewind).toHaveBeenCalledTimes(1);
    expect(restore.rewindFiles).not.toHaveBeenCalled();
    expect(app.rewindConfirm).toBeNull();
    expect(app.rewindRestore).toBeNull();
    expect(app.rewoundWrites).toBeNull();
    expect(toastTexts().some((t) => t.includes("Rewind on a ChatGPT chat restores the conversation only, not files"))).toBe(true);
  });
  it("Remove / restore one message or block: refused with Codex's sentence, nothing sent", async () => {
    await removeTurn(0);
    expect(await removeBlock(1, 0)).toBe(false);
    await restoreBlock(1, 0);
    expect(api.removeMessage).not.toHaveBeenCalled();
    expect(api.removeBlock).not.toHaveBeenCalled();
    expect(toastTexts().filter((t) => t.startsWith("Codex's history can only be cut from its end"))).toHaveLength(3);
  });
});

describe("send now mid-reply", () => {
  const key = () => `steer-${Math.random()}`;
  it("Send now: the row joins the running reply by steer_codex, with its files, and leaves the queue", async () => {
    const k = key();
    const img = { id: 1, kind: "image", media_type: "image/png", name: "a.png", data: "AAAA" } as never;
    const q = enqueueMessage(k, "also check b", [img]);
    vi.mocked(api.steerCodex).mockResolvedValueOnce(undefined);
    expect(await steerRow(k, q.id)).toBe("sent");
    expect(api.steerCodex).toHaveBeenCalledWith("also check b", [{ media_type: "image/png", data: "AAAA" }], [], [], expect.stringMatching(/^codex-steer-\d+$/));
    expect(readDraft(k).queue).toHaveLength(0);
  });
  it("Send now as the turn ends: 'no reply is running' sends it at once as a normal message (first in the queue, forced)", async () => {
    const k = key();
    enqueueMessage(k, "first", []);
    const q = enqueueMessage(k, "second", []);
    vi.mocked(api.steerCodex).mockRejectedValueOnce("no reply is running");
    expect(await steerRow(k, q.id)).toBe("not_running");
    expect(readDraft(k).queue.map((r) => r.text)).toEqual(["second", "first"]);
    expect([stopSend.key, stopSend.qid]).toEqual([k, q.id]);
  });
  it("Send now fails otherwise: the words stay queued and a toast says why", async () => {
    const k = key();
    const q = enqueueMessage(k, "keep me", []);
    vi.mocked(api.steerCodex).mockRejectedValueOnce("ChatGPT is signed out");
    expect(await steerRow(k, q.id)).toBe("none");
    expect(readDraft(k).queue.map((r) => r.text)).toEqual(["keep me"]);
    expect(stopSend.qid).toBeNull();
    expect(toastTexts()).toContain(`Not sent into the reply: ChatGPT is signed out. ${STEER_KEPT}`);
  });
});

describe("compaction", () => {
  const facts = { chat: CHAT, engine: "codex", mode: "normal", busy: false, hasSession: true };
  it("Compact: shown on a ChatGPT chat, with its own two-line tip; no thread yet says so", () => {
    expect(compactShown(facts)).toBe(true);
    expect(compactShown({ ...facts, mode: "incognito" })).toBe(false);
    expect(compactBlock(facts, undefined)).toBeNull();
    expect(compactBlock({ ...facts, hasSession: false }, undefined)).toBe("Nothing to compact yet.\nThis chat has no Codex thread.");
    expect(compactTip("codex").split("\n")).toHaveLength(2);
    expect(compactTip("codex")).toMatch(/^Codex compacts on OpenAI's server/);
  });
  it("Compact runs the same command and says the thread continues (no ledger)", async () => {
    vi.mocked(api.compactClaude).mockResolvedValueOnce({ turn: "4:10 PM" } as never);
    const toasts: string[] = [];
    await compactNow(CHAT, null, (t) => toasts.push(t), () => {}, "mac", "click", true);
    expect(api.compactClaude).toHaveBeenCalledWith(CHAT, null, "click", "mac");
    expect(toasts[0]).toBe("Compacted at 4:10 PM — the next message continues the compacted thread");
  });
  it("The compaction's divider: one line that Codex keeps its summary, where a Claude chat shows the ledger", () => {
    const h = { context: 212_000, at: AT, brief: "", reason: "compact" as const };
    const w = dividerWords(h, true);
    expect(w.line).toContain("→ compacted by Codex");
    expect(w.body).toBe("Codex keeps its summary to itself (it compacts on OpenAI's server).");
    expect(dividerWords({ ...h, brief: "the ledger" }, false)).toMatchObject({ head: "What the fresh start was given", body: "the ledger" });
  });
});

describe("the seam: a Codex Compact in the log, as Rust writes it", () => {
  // `codex/compact.rs` `mark_turn` (resume of wave 1): his Compact leaves a `compact` hand-off with no brief
  // and no record, `from_session` the Codex mark before it, then the compaction turn's mark. Pinned on the
  // Rust side by `compact_leaves_its_line_and_mark_and_its_undo_forks_before_it` and
  // `the_compact_line_is_the_json_the_window_reads`.
  const T = "thr_1";
  const log = [
    { event: "user_message", text: "one", at: AT },
    { event: "agent_session", agent: "codex", id: `${T}#turn_1`, at: AT },
    { event: "assistant_message", text: "hi", at: AT },
    { event: "hand_off", brief: "", context: 1234, reason: "compact", compact: { from_session: `${T}#turn_1`, record: "", turn: "T0001" }, at: AT },
    { event: "agent_session", agent: "codex", id: `${T}#turn_2`, at: AT },
  ] as never as import("./types").SessionEvent[];
  it("draws the divider with its Undo while the chat lives on the compaction", () => {
    const live = activeCompact(log);
    expect(live).toMatchObject({ from_session: `${T}#turn_1`, turn: "T0001", index: 3 });
    const [h] = handOffsOf(log);
    expect(h).toMatchObject({ index: 3, reason: "compact", trigger: "click", undone: false });
    expect(undoOffered(h, live?.index)).toBe(true);
    expect(dividerWords(h, true).line).toContain("→ compacted by Codex");
  });
  it("takes the Undo away once Undo wrote the mark before it back", () => {
    const undone = [...log, { event: "agent_session", agent: "codex", id: `${T}#turn_1`, at: AT }] as never as import("./types").SessionEvent[];
    expect(activeCompact(undone)).toBeNull();
    const [h] = handOffsOf(undone);
    expect(h.undone).toBe(true);
    expect(undoOffered(h, null)).toBe(false);
  });
});

describe("attachments and asides", () => {
  it("Attachments: a ChatGPT chat takes files as Claude Code does; a long PDF goes as a file", () => {
    expect([takesFiles("codex"), takesFiles("claude-code"), takesFiles("provider")]).toEqual([true, true, false]);
    const w = splitChips([{ id: 1, kind: "file", name: "x.bin", media_type: "application/octet-stream", data: "QQ" } as never]);
    expect(w.files).toEqual([{ name: "x.bin", data: "QQ" }]);
  });
  it("Asides: a passage's aside and an empty aside open on a ChatGPT chat", () => {
    expect(draftAside({ text: "a passage", source: "reply" } as never)).not.toBeNull();
    expect(blankAside()).not.toBeNull();
  });
});
