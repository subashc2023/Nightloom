import { beforeEach, describe, expect, it, vi } from "vitest";

// Item 1177: a scheduled job on a ChatGPT or Gemini chat runs off screen in its own chat, on its own engine,
// whatever the rail is on — through the real `runJob` and `runCliInChat`, with only the backend mocked.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(),
  sendCodex: vi.fn(),
  sendGemini: vi.fn(),
  canSendInChat: vi.fn(async () => null),
  claimRemoteJob: vi.fn(async () => true),
  remoteClaim: vi.fn(async () => true),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  listNotes: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
  codexPlanUsage: vi.fn(async () => null),
  openSession: vi.fn(async () => {
    throw new Error("a job must not open a chat");
  }),
}));

const api = await import("./api");
const { app } = await import("./state.svelte");
const { runJob } = await import("./remoteHandlers");

const end = { interrupted: false, stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 }, is_error: false, notices: [] };

async function settle(): Promise<void> {
  for (let i = 0; i < 30; i++) await Promise.resolve();
}

beforeEach(() => {
  vi.clearAllMocks();
  for (const k of Object.keys(app.background)) delete app.background[k];
  // The rail is on Claude: a ChatGPT job still runs.
  app.connection = { engine: "claude-code", contextLimit: 200_000 } as never;
  app.activeSessionId = "on-screen";
  app.busy = false;
  app.toasts = [];
});

describe("a ChatGPT or Gemini job (item 1177)", () => {
  for (const engine of ["codex", "gemini"] as const) {
    it(`runs on ${engine} off screen in its own chat, the rail on Claude`, async () => {
      let finish: (v: unknown) => void = () => {};
      const send = vi.mocked(engine === "codex" ? api.sendCodex : api.sendGemini);
      send.mockImplementation(() => new Promise((r) => (finish = r)) as never);
      const sent = runJob({ chat: "job-chat", project: "p1", text: "check CI", engine });
      await settle();
      expect(send).toHaveBeenCalledTimes(1);
      const args = send.mock.calls[0] as unknown[];
      expect(args[0]).toBe("check CI");
      expect(args.at(-1)).toEqual({ chat: "job-chat", project: "p1", job: true });
      expect(vi.mocked(api.sendAgent)).not.toHaveBeenCalled();
      expect(app.background["job-chat"]).toBeTruthy();
      expect(app.activeSessionId).toBe("on-screen");
      finish(end);
      await expect(sent).resolves.toEqual({ status: "sent" });
      await settle();
      expect(app.background["job-chat"]).toBeUndefined();
    });
  }

  it("a refusal before anything was sent fails the run, so the job waits", async () => {
    vi.mocked(api.sendCodex).mockRejectedValue("that chat is not loaded now — its message stays queued there");
    await expect(runJob({ chat: "job-chat", project: null, text: "x", engine: "codex" })).rejects.toThrow(/not loaded/);
    expect(app.background["job-chat"]).toBeUndefined();
  });

  it("a Claude job still needs the Claude rail", async () => {
    app.connection = { engine: "codex", contextLimit: null } as never;
    await expect(runJob({ chat: "c", project: null, text: "x" })).rejects.toThrow(/Claude Code engine/);
  });
});
