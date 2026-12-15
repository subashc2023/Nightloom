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

// Item 1121 wave 2 (c), window side: a ChatGPT (Codex) chat's turn end feeds the context-full hand-off as a
// Claude Code turn's does (the fill against the ChatGPT model's window; the wrap-up's reply read for its
// start prompt; a failed wrap-up back to the notice), and the phone/Home feed hears a ChatGPT turn's own
// end — "limit" and "failed", not "done". The backend is scripted.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  connectCodex: vi.fn(),
  sendCodex: vi.fn(),
  send: vi.fn(),
  sendAgent: vi.fn(),
  connectAgent: vi.fn(),
  codexStatus: vi.fn(async () => ({ installed: true, binary: "/x/codex", version: "1", signed_in: true, install_hint: "" })),
  codexModels: vi.fn(async () => []),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
  notify: vi.fn(async () => null),
  pushNote: vi.fn(async () => null),
  idleSeconds: vi.fn(async () => 0),
  powerHold: vi.fn(async () => null),
  promptPending: vi.fn(async () => null),
  claudeAuthStatus: vi.fn(async () => null),
}));

const api = await import("./api");
const { app, send } = await import("./state.svelte");
const { handoff, beginWrapUp, resetHandoff } = await import("./handoff.svelte");
const { codex } = await import("./codexState.svelte");

const sendCodex = vi.mocked(api.sendCodex);
const transcript = vi.mocked(api.transcript);
const pushNote = vi.mocked(api.pushNote);
const CHAT = "c0de0000-0000-4000-8000-00000001121c";
const LIMIT = 100_000;
const CONN = { engine: "codex", provider: "codex", model: "gpt-6-luna", contextLimit: LIMIT, thinking: "default", tools: true, price: null, mcp: [], reviewers: [], workspace: "/w", search: null, knowledge: null, agent: null, folders: [] } as never;
const TURN = (o: Record<string, unknown> = {}) =>
  ({ interrupted: false, stop_reason: "end_turn", usage: { input_tokens: 10, output_tokens: 5 }, model: "gpt-6-luna", context_limit: LIMIT, limit: null, is_error: false, notices: [], compacted: false, ...o }) as never;
const at = "2026-12-03T23:00:00Z";
/** The log after a turn: his message and a reply whose usage is `used` tokens of context. */
const LOG = (used: number, reply = "ok") =>
  [
    { event: "user_message", text: "hi", at },
    { event: "assistant_message", blocks: [{ type: "text", text: reply }], model: "gpt-6-luna", usage: { input_tokens: used, output_tokens: 0 }, stop_reason: "end_turn", at },
  ] as never;

beforeEach(() => {
  vi.clearAllMocks();
  sendCodex.mockReset();
  transcript.mockReset();
  resetHandoff();
  app.activeSessionId = CHAT;
  app.parked = null;
  app.draft.engine = "codex";
  app.busy = false;
  app.error = null;
  app.events = [];
  app.connection = CONN;
  app.toasts.length = 0;
});

describe("the hand-off reads a ChatGPT turn's end", () => {
  it("a turn past the mark (70% of the ChatGPT model's window) arms the notice", async () => {
    sendCodex.mockResolvedValueOnce(TURN());
    transcript.mockResolvedValue(LOG(80_000));
    await send("hi");
    expect(handoff.chat).toBe(CHAT);
    expect(handoff.limit).toBe(LIMIT);
    expect(handoff.used).toBe(80_000);
    expect(handoff.stage).toBe("due");
  });

  it("under the mark: no notice", async () => {
    sendCodex.mockResolvedValueOnce(TURN());
    transcript.mockResolvedValue(LOG(20_000));
    await send("hi");
    expect(handoff.stage).toBe("idle");
  });

  it("the wrap-up's reply: wrapped, with its start prompt kept for the next chat", async () => {
    sendCodex.mockResolvedValueOnce(TURN());
    transcript.mockResolvedValue(LOG(80_000));
    await send("hi");
    expect(handoff.stage).toBe("due");
    beginWrapUp(CHAT);
    expect(handoff.stage).toBe("wrapping");
    sendCodex.mockResolvedValueOnce(TURN());
    transcript.mockResolvedValue(LOG(82_000, "Done.\n\n<handoff>\nRead HANDOFF.md, then fix the parser.\n</handoff>"));
    await send("wrap up");
    expect(handoff.stage).toBe("wrapped");
    expect(handoff.startPrompt).toContain("fix the parser");
  });

  it("a wrap-up ChatGPT could not answer (signed out): back to the notice, nothing kept", async () => {
    sendCodex.mockResolvedValueOnce(TURN());
    transcript.mockResolvedValue(LOG(80_000));
    await send("hi");
    beginWrapUp(CHAT);
    sendCodex.mockResolvedValueOnce(TURN({ is_error: true, stop_reason: "error: signed out" }));
    transcript.mockResolvedValue(LOG(80_000, "Codex is signed out."));
    await send("wrap up");
    expect(handoff.stage).toBe("due");
    expect(handoff.startPrompt).toBeNull();
  });
});

describe("Home's feed and the phone hear a ChatGPT turn's own end", () => {
  it("the plan's limit is 'limit', a failure is 'failed', a plain end is 'done'", async () => {
    transcript.mockResolvedValue(LOG(10));
    sendCodex.mockResolvedValueOnce(TURN({ limit: { resets_at: 1_800_000_000 }, is_error: true, stop_reason: "limit" }));
    await send("a");
    sendCodex.mockResolvedValueOnce(TURN({ is_error: true, stop_reason: "error: the server exited" }));
    await send("b");
    sendCodex.mockResolvedValueOnce(TURN());
    await send("c");
    expect(pushNote.mock.calls.map((c) => c[0])).toEqual(["limit", "failed", "done"]);
  });
});

describe("the council on a ChatGPT chat", () => {
  it("send_codex gets the council, its seats ChatGPT models (a Claude alias sits on this chat's model)", async () => {
    codex.models = [
      { id: "gpt-6-luna", display_name: "GPT-6 Luna", default_effort: null, efforts: [], is_default: true },
      { id: "gpt-6", display_name: "GPT-6", default_effort: null, efforts: [], is_default: false },
    ] as never;
    app.draft.codexModel = "";
    sendCodex.mockResolvedValueOnce(TURN());
    transcript.mockResolvedValue(LOG(10));
    const S = (model: string) => ({ model, engine: "subscription" as const });
    await send("what now?", [], [], { seats: [S("opus"), S("gpt-6")], mode: "answer", areas: [] });
    const council = sendCodex.mock.calls[0][5];
    expect(council).toEqual({ seats: [S("gpt-6-luna"), S("gpt-6")], mode: "answer", areas: [] });
    // An ordinary send carries none.
    sendCodex.mockResolvedValueOnce(TURN());
    await send("thanks");
    expect(sendCodex.mock.calls[1][5]).toBeNull();
  });
});
