import { beforeEach, describe, expect, it, vi } from "vitest";

// Item 1120, usage pass groups A–C, window side: the `codex` engine through
// the real state modules, the backend scripted (the contract's commands).
// Connect, the send path and its Stop key, attachments refused with the
// text kept, the plan-limit line, notices, the keys, and the phone.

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
  idleSeconds: vi.fn(async () => 0),
  powerHold: vi.fn(async () => null),
  promptPending: vi.fn(async () => null),
  claudeAuthStatus: vi.fn(async () => null),
  compactClaude: vi.fn(async () => ({ turn: "turn-3" })),
  forkSession: vi.fn(),
}));

const api = await import("./api");
const { app, send, applyDraft, switchModel, switchModelAt, noteCodexEnd } = await import("./state.svelte");
const { applyCodexDraft, chatChoice } = await import("./state/connection.svelte");
const { codex, codexLimitOf, setCodexLimit } = await import("./codexState.svelte");
const { checkRail, runSend, runAct, railOf, chatOnCodex } = await import("./remoteHandlers");
const { connectErrorAction } = await import("./pickerGroups");
const { handOffBlock } = await import("./manualHandoff.svelte");

const connect = vi.mocked(api.connectCodex);
const sendCodex = vi.mocked(api.sendCodex);
const CHAT = "c0de0000-0000-4000-8000-000000001120";
const OK = { provider: "codex", model: "gpt-5.5-codex", engine: "codex", agent: null, context_limit: 272_000, price: null, mcp: [], reviewers: [], workspace: "/w", project: null } as never;
const USAGE = { input_tokens: 10, output_tokens: 5 };
const TURN = (o: Record<string, unknown> = {}) => ({ interrupted: false, stop_reason: "end_turn", usage: USAGE, model: "gpt-5.5-codex", context_limit: 272_000, limit: null, is_error: false, notices: [], ...o }) as never;
const CONN = { engine: "codex", provider: "codex", model: "gpt-5.5-codex", contextLimit: 272_000, thinking: "default", tools: true, price: null, mcp: [], reviewers: [], workspace: "/w", search: null, knowledge: null, agent: null, folders: [] } as never;
const MODELS = [
  { id: "gpt-5.5-codex", display_name: "GPT-5.5 Codex", default_effort: "medium", efforts: ["low", "medium", "high"], is_default: true },
  { id: "gpt-5.5", display_name: "GPT-5.5", default_effort: null, efforts: ["low", "high"], is_default: false },
];
const toastTexts = () => app.toasts.map((t) => t.text);

beforeEach(() => {
  vi.clearAllMocks();
  connect.mockReset();
  sendCodex.mockReset();
  app.activeSessionId = CHAT;
  app.draft.engine = "codex";
  app.draft.codexModel = "";
  app.draft.codexEffort = "";
  app.connecting = false;
  app.applyPending = false;
  app.busy = false;
  app.connectError = null;
  app.error = null;
  app.events = [];
  app.connection = null;
  app.toasts.length = 0;
  codex.models = MODELS;
  for (const k of Object.keys(codex.limit)) delete codex.limit[k];
  for (const k of Object.keys(chatChoice.choices.chats)) delete chatChoice.choices.chats[k];
});

describe("connect", () => {
  it("connect args: the model, effort, folder and approval switch go to connect_codex; the answer is the connection", async () => {
    app.draft.codexModel = "gpt-5.5";
    app.draft.codexEffort = "high";
    app.draft.workspace = "/w";
    app.draft.approval = true;
    connect.mockResolvedValueOnce(OK);
    await applyDraft();
    expect(connect).toHaveBeenCalledWith({ model: "gpt-5.5", workspace: "/w", approval: true, effort: "high" });
    expect(api.connectAgent).not.toHaveBeenCalled();
    expect(app.connection).toMatchObject({ engine: "codex", provider: "codex", model: "gpt-5.5-codex", contextLimit: 272_000, agent: null });
    expect(app.connectError).toBeNull();
  });
  it("connect error routes to Accounts: the backend's sentence shows, and the card's button opens Settings → Accounts", async () => {
    connect.mockRejectedValueOnce("ChatGPT is signed out. Sign in from Settings → Accounts");
    await applyCodexDraft();
    expect(app.connection).toBeNull();
    expect(app.connectError).toBe("ChatGPT is signed out. Sign in from Settings → Accounts");
    expect(connectErrorAction(app.draft.engine, app.connectError)).toEqual({ label: "Open Accounts", settings: "accounts" });
    const { openAccounts } = await import("./crossSwitch.svelte");
    openAccounts();
    expect([app.settingsOpenOn, app.showSettings]).toEqual(["accounts", true]);
    app.showSettings = false;
  });
  it("a failed reconnect keeps a working ChatGPT connection (as Claude Code's, item 941)", async () => {
    app.connection = CONN;
    connect.mockRejectedValueOnce("Connecting to Codex gave up");
    await applyCodexDraft();
    expect(app.connection).toBe(CONN);
    expect(app.connectError).toContain("gave up");
  });
});

describe("send path", () => {
  it("send path passes a stop key: one send_codex with the text, never the provider's or Claude Code's send", async () => {
    app.connection = CONN;
    sendCodex.mockResolvedValueOnce(TURN());
    await send("hello");
    expect(sendCodex).toHaveBeenCalledTimes(1);
    const [text, key] = sendCodex.mock.calls[0];
    expect(text).toBe("hello");
    expect(typeof key).toBe("string");
    expect((key as string).length).toBeGreaterThan(0);
    expect(api.send).not.toHaveBeenCalled();
    expect(api.sendAgent).not.toHaveBeenCalled();
    expect(app.busy).toBe(false);
    expect(app.error).toBeNull();
  });
  it("attachments (1121): images, documents and files go to send_codex with the text", async () => {
    app.connection = CONN;
    sendCodex.mockResolvedValueOnce(TURN());
    const img = { media_type: "image/png", data: "AAAA" } as never;
    const doc = { media_type: "application/pdf", name: "a.pdf", data: "BBBB" } as never;
    const file = { name: "data.bin", data: "CCCC" } as never;
    await send("look at this", [img], [doc], null, [file]);
    expect(sendCodex).toHaveBeenCalledTimes(1);
    const [text, , images, documents, files] = sendCodex.mock.calls[0];
    expect([text, images, documents, files]).toEqual(["look at this", [img], [doc], [file]]);
    expect(app.error).toBeNull();
  });
  it("limit line: a turn the plan limit stopped leaves one line on its chat, cleared by the next message", async () => {
    app.connection = CONN;
    const at = new Date(2026, 11, 3, 16, 10).getTime() / 1000;
    sendCodex.mockResolvedValueOnce(TURN({ limit: { resets_at: at }, stop_reason: "limit" }));
    await send("go");
    expect(codexLimitOf(CHAT)).toMatch(/^ChatGPT plan limit reached\. Resets 4:10 PM/);
    expect(app.error).toBeNull();
    sendCodex.mockResolvedValueOnce(TURN());
    await send("again");
    expect(codexLimitOf(CHAT)).toBeNull();
  });
  it("limit line with no reset time; and it is per chat", () => {
    noteCodexEnd({ detached: true }, "other-chat", TURN({ limit: { resets_at: null } }));
    expect(codexLimitOf("other-chat")).toBe("ChatGPT plan limit reached.");
    expect(codexLimitOf(CHAT)).toBeNull();
    setCodexLimit("other-chat", null);
  });
  it("notices: each is a toast; the turn's window and model go on the connection", () => {
    app.connection = { ...(CONN as object), contextLimit: null, model: "" } as never;
    noteCodexEnd({ detached: false }, CHAT, TURN({ notices: ["Codex updated its model list"], context_limit: 400_000, model: "gpt-5.5" }));
    expect(toastTexts()).toContain("Codex updated its model list");
    expect(app.connection).toMatchObject({ contextLimit: 400_000, model: "gpt-5.5" });
  });
  it("a turn that fails shows the backend's error, as a provider turn's", async () => {
    app.connection = CONN;
    sendCodex.mockRejectedValueOnce("codex app-server exited");
    await send("go");
    expect(app.error).toBe("codex app-server exited");
    expect(app.busy).toBe(false);
  });
});

describe("the keys on a ChatGPT chat", () => {
  it("letter keys on codex: a toast, and the chat is not moved", async () => {
    await switchModel("opus");
    expect(app.draft.engine).toBe("codex");
    expect(toastTexts()).toContain("The letters pick Claude models. Use the model button to move this chat to Claude.");
    expect(connect).not.toHaveBeenCalled();
  });
  it("digit keys on codex: the n-th ChatGPT model, and a level the new model lacks goes back to default", async () => {
    app.draft.codexEffort = "medium";
    connect.mockResolvedValue(OK);
    await switchModelAt(2);
    expect(app.draft.codexModel).toBe("gpt-5.5");
    expect(app.draft.codexEffort).toBe("");
    expect(connect).toHaveBeenCalledWith(expect.objectContaining({ model: "gpt-5.5" }));
    await switchModelAt(7);
    expect(toastTexts()).toContain("ChatGPT's list has no model 7");
  });
});

describe("the hand-off on a ChatGPT chat (1121 wave 2 (c))", () => {
  it("~~greyed~~ — the control is open when idle, and says a reply is running when busy", () => {
    app.connection = CONN;
    app.busy = false;
    expect(handOffBlock()).toBeNull();
    app.busy = true;
    expect(handOffBlock()).toBe("A reply is running. Hand off when it ends.");
    app.busy = false;
  });
});

describe("the phone", () => {
  // ~~"phone send refused, in one line, before anything opens"~~ — item 1121 wave 2 (d): it goes, as a Claude chat's does.
  it("1121d: a phone send into a ChatGPT chat goes through send_codex, never Claude Code's or the provider's send", async () => {
    app.connection = CONN;
    sendCodex.mockResolvedValueOnce(TURN());
    await expect(runSend({ id: 1, chat: CHAT, text: "from the phone" })).resolves.toBe("sent");
    await vi.waitFor(() => expect(sendCodex).toHaveBeenCalledTimes(1));
    expect(sendCodex.mock.calls[0][0]).toBe("from the phone");
    expect(api.sendAgent).not.toHaveBeenCalled();
    expect(api.send).not.toHaveBeenCalled();
    // By the chat's own recorded choice, whatever is on screen.
    app.connection = null;
    app.draft.engine = "claude-code";
    chatChoice.choices.chats["gpt-chat"] = { engine: "codex", provider: "", model: "", agentModel: "", codexModel: "" };
    expect(chatOnCodex("gpt-chat")).toBe(true);
    expect(chatOnCodex("some-claude-chat")).toBe(false);
  });
  it("1121d: a phone council on a ChatGPT chat goes with send_codex (piece (c)'s seats), not refused", async () => {
    app.connection = CONN;
    sendCodex.mockResolvedValueOnce(TURN());
    const council = { seats: ["gpt-5.5", "gpt-5.5-codex"], mode: "answer" } as never;
    await expect(runSend({ id: 2, chat: CHAT, text: "weigh in", council })).resolves.toBe("sent");
    await vi.waitFor(() => expect(sendCodex).toHaveBeenCalledTimes(1));
    expect(sendCodex.mock.calls[0][5]).toBeTruthy();
  });
  it("1121d: a phone send while a ChatGPT reply runs is queued on the Mac (it goes when the reply ends), never dropped", async () => {
    app.connection = CONN;
    app.busy = true;
    await expect(runSend({ id: 3, chat: CHAT, text: "and this" })).resolves.toBe("queued");
    expect(sendCodex).not.toHaveBeenCalled();
    app.busy = false;
  });
  it("1121d: the phone's send waits for the chat's own engine — a ChatGPT chat opened while Claude Code is connected connects ChatGPT first", async () => {
    const CC = { ...(CONN as object), engine: "claude-code", provider: "claude-code" } as never;
    app.connection = CC;
    app.draft.engine = "claude-code";
    chatChoice.choices.chats[CHAT] = { engine: "codex", provider: "codex", model: "", agentModel: "", codexModel: "" };
    const ready = chatChoice.ready;
    chatChoice.ready = true;
    chatChoice.shownFor = "a-claude-chat";
    connect.mockResolvedValue(OK);
    sendCodex.mockResolvedValueOnce(TURN());
    try {
      await expect(runSend({ id: 4, chat: CHAT, text: "to ChatGPT" })).resolves.toBe("sent");
      expect(app.draft.engine).toBe("codex");
      expect((app.connection as { engine?: string } | null)?.engine).toBe("codex");
      await vi.waitFor(() => expect(sendCodex).toHaveBeenCalledTimes(1));
      expect(api.sendAgent).not.toHaveBeenCalled();
    } finally {
      chatChoice.ready = ready;
      connect.mockReset();
    }
  });
  it("phone rail refuses codex: no engine or model change from the phone; the rail names the engine and its model", () => {
    app.draft.codexModel = "gpt-5.5";
    expect(railOf()).toMatchObject({ engine: "codex", model: "gpt-5.5" });
    expect(() => checkRail({ model: "x" })).toThrow("ChatGPT chats are set on the Mac");
    app.draft.engine = "claude-code";
    expect(() => checkRail({ engine: "codex" } as never)).toThrow("ChatGPT chats are set on the Mac");
  });
  // ~~"a log-rewriting action from the phone is refused (1121: the Mac runs them; the phone's half is wave 2)"~~
  it("1121d: the phone's actions run as the Mac's do; what the Mac refuses on ChatGPT says the Mac's line", async () => {
    app.connection = CONN;
    app.events = [{ event: "user_message", text: "hi" }, { event: "agent_session", agent: "codex", session: "thread-1" }] as never;
    // Compact: the Mac's own command (Codex compacts on OpenAI's server), not the API engine's.
    await expect(runAct(CHAT, null, { op: "compact" } as never)).resolves.toMatchObject({ chat: CHAT });
    expect(api.compactClaude).toHaveBeenCalledWith(CHAT, null, "click", "phone");
    // Fork from here: a new chat (wave 1 forks the thread at its first send).
    vi.mocked(api.forkSession).mockResolvedValueOnce({ events: [], session: "fork-1" } as never);
    await expect(runAct(CHAT, null, { op: "fork", upto: 0 } as never)).resolves.toMatchObject({ chat: "fork-1" });
    app.activeSessionId = CHAT;
    // Still refused, each with its own reason.
    await expect(runAct(CHAT, null, { op: "remove", index: 1 } as never)).rejects.toThrow("Codex's history can only be cut from its end");
    await expect(runAct(CHAT, null, { op: "edit", index: 0, text: "x", mode: "save" } as never)).rejects.toThrow("cannot be reworded");
    // ~~"Helpers fork for subagents"~~ — item 1183 reworded the Mac's line (engineCaps CODEX_FORK); item 1223.
    await expect(runAct(CHAT, null, { op: "checkpoint", index: 0 } as never)).rejects.toThrow("a fork point is Claude's");
    expect(toastTexts().some((t) => t.includes("runs on the Mac only"))).toBe(false);
  });
});
