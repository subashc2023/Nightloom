import { beforeEach, describe, expect, it, vi } from "vitest";

// Item 1181, window side: the council on a Gemini chat — `send_gemini` gets the council with its seats as Gemini
// models (a Claude alias from Settings sits on this chat's model); an ordinary send carries none; an aside's
// council keeps its own line. Mirrors `codexHandoff1121c.state.test.ts`'s council case. The backend is scripted.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  connectGemini: vi.fn(),
  sendGemini: vi.fn(),
  send: vi.fn(),
  sendAgent: vi.fn(),
  connectAgent: vi.fn(),
  geminiStatus: vi.fn(async () => ({ installed: true, binary: "/x/agy", version: "1", signed_in: true, install_hint: "" })),
  geminiModels: vi.fn(async () => []),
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
const { gemini } = await import("./geminiState.svelte");
const { GEMINI_ASIDE_COUNCIL, CODEX_ASIDE_COUNCIL } = await import("./engineCaps");

const sendGemini = vi.mocked(api.sendGemini);
const transcript = vi.mocked(api.transcript);
const CHAT = "9e000000-0000-4000-8000-000000001181";
const CONN = { engine: "gemini", provider: "gemini", model: "gemini-4-neon", contextLimit: 1_000_000, thinking: "default", tools: true, price: null, mcp: [], reviewers: [], workspace: "/w", search: null, knowledge: null, agent: null, folders: [] } as never;
const TURN = () =>
  ({ interrupted: false, stop_reason: "end_turn", usage: { input_tokens: 10, output_tokens: 5 }, model: "gemini-4-neon", context_limit: 1_000_000, limit: null, is_error: false, notices: [], reseeded: false }) as never;
const at = "2026-12-05T17:00:00Z";
const LOG = [
  { event: "user_message", text: "hi", at },
  { event: "assistant_message", blocks: [{ type: "text", text: "ok" }], model: "gemini-4-neon", usage: { input_tokens: 10, output_tokens: 0 }, stop_reason: "end_turn", at },
] as never;
const S = (model: string) => ({ model, engine: "subscription" as const });

beforeEach(() => {
  vi.clearAllMocks();
  sendGemini.mockReset();
  transcript.mockReset();
  transcript.mockResolvedValue(LOG);
  app.activeSessionId = CHAT;
  app.parked = null;
  app.draft.engine = "gemini";
  app.busy = false;
  app.error = null;
  app.events = [];
  app.connection = CONN;
  app.toasts.length = 0;
  gemini.models = [
    { id: "gemini-4-neon", display_name: "Gemini 4 Neon", efforts: [], is_default: true },
    { id: "gemini-4-carbon", display_name: "Gemini 4 Carbon", efforts: [], is_default: false },
  ];
});

describe("the council on a Gemini chat", () => {
  it("send_gemini gets the council, its seats Gemini models (a Claude alias sits on this chat's model)", async () => {
    app.draft.geminiModel = "";
    sendGemini.mockResolvedValueOnce(TURN());
    await send("what now?", [], [], { seats: [S("opus"), S("gemini-4-carbon")], mode: "answer", areas: [] });
    // (text, key, images, documents, files, job, council)
    expect(sendGemini.mock.calls[0][5]).toBeNull();
    expect(sendGemini.mock.calls[0][6]).toEqual({ seats: [S("gemini-4-neon"), S("gemini-4-carbon")], mode: "answer", areas: [] });
    // An ordinary send carries none.
    sendGemini.mockResolvedValueOnce(TURN());
    await send("thanks");
    expect(sendGemini.mock.calls[1][6]).toBeNull();
  });

  it("the chat's picked model is where an alias sits", async () => {
    app.draft.geminiModel = "gemini-4-carbon";
    sendGemini.mockResolvedValueOnce(TURN());
    await send("again?", [], [], { seats: [S("fable"), S("sonnet")], mode: "disproof", areas: [] });
    expect(sendGemini.mock.calls[0][6]).toEqual({ seats: [S("gemini-4-carbon"), S("gemini-4-carbon")], mode: "disproof", areas: [] });
    app.draft.geminiModel = "";
  });

  it("an aside's council on a Gemini chat says where to send it, as ChatGPT's does", () => {
    expect(GEMINI_ASIDE_COUNCIL).toMatch(/Gemini chats/);
    expect(GEMINI_ASIDE_COUNCIL).toMatch(/from the chat's own box/);
    expect(GEMINI_ASIDE_COUNCIL).not.toBe(CODEX_ASIDE_COUNCIL);
  });
});
