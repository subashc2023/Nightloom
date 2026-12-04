import { beforeEach, describe, expect, it, vi } from "vitest";

// Item 1117 (his report 2026-12-03): he sent a message, pressed Stop before
// any reply showed, edited it and sent again — and got a fork with "Make
// main". Now Send rewinds this chat to before the message (the CLI resumes
// from before it) and sends the edited words here; no fork call at all.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  editMessage: vi.fn(),
  rewind: vi.fn(),
  sendAgent: vi.fn(),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
}));

const api = await import("./api");
const { app, sendEdit } = await import("./state.svelte");
const { drafts, readDraft } = await import("./drafts.svelte");

const P = { id: "p-1", name: "One" };
const A = "chat-a";
const B = "chat-b";
const SENT = "2026-12-03T10:23:00.123456789Z";
const DONE = { delivered: [], notices: [], is_error: false, refused: [] };

async function settle(): Promise<void> {
  for (let i = 0; i < 40; i++) await Promise.resolve();
}
function users(): string[] {
  return app.events.filter((e) => e.event === "user_message").map((e) => (e as { text: string }).text);
}

let finish: (r: unknown) => void = () => {};
beforeEach(() => {
  vi.clearAllMocks();
  for (const k of Object.keys(drafts)) delete drafts[k];
  for (const k of Object.keys(app.background)) delete app.background[k];
  app.connection = { engine: "claude-code", contextLimit: 200_000 } as never;
  app.connecting = false;
  app.busy = false;
  app.live = null;
  app.parked = null;
  app.error = null;
  app.toasts = [];
  app.project = P as never;
  app.activeSessionId = A;
  app.promptPending = null;
  // An answered turn, then his message stopped during thinking.
  app.events = [
    { event: "session_created", id: A },
    { event: "user_message", text: "q", at: "2026-12-03T10:00:00Z" },
    { event: "assistant_message", blocks: [{ type: "text", text: "answer" }] },
    { event: "user_message", text: "p early", at: SENT },
    { event: "assistant_message", blocks: [{ type: "thinking", text: "…" }] },
  ] as never[];
  vi.mocked(api.rewind).mockImplementation(async () => [
    ...app.events,
    { event: "rewind", to: 3, at: "2026-12-03T10:24:00Z" },
  ] as never);
  vi.mocked(api.sendAgent).mockReset();
  vi.mocked(api.sendAgent).mockImplementation(() => new Promise((r) => (finish = r as never)) as never);
});

describe("1117 — Stop before any output, edit, Send: replaced in place", () => {
  it("rewinds this chat to before the message (aimed by its send time) and sends here — no fork", async () => {
    const done = sendEdit(3, "p, properly", [], []);
    await settle();
    expect(api.editMessage).not.toHaveBeenCalled();
    expect(api.rewind).toHaveBeenCalledWith(3, SENT);
    expect(app.activeSessionId).toBe(A);
    expect(vi.mocked(api.sendAgent).mock.calls[0]![0]).toBe("p, properly");
    // The abandoned message is superseded (not drawn); the edit is the live one.
    expect(users()).toEqual(["q", "p early", "p, properly"]);
    finish(DONE);
    expect(await done).toBe(true);
  });

  it("item 1150: Stop logged the service's stand-in (\"Stopped before any reply arrived.\") — still in place, no fork", async () => {
    app.events = [
      ...app.events.slice(0, 4),
      { event: "assistant_message", blocks: [{ type: "text", text: "Stopped before any reply arrived." }], stop_reason: "stopped", usage: { input_tokens: 0, output_tokens: 0 } },
    ] as never[];
    const done = sendEdit(3, "p, properly", [], []);
    await settle();
    expect(api.editMessage).not.toHaveBeenCalled();
    expect(api.rewind).toHaveBeenCalledWith(3, SENT);
    expect(app.activeSessionId).toBe(A);
    finish(DONE);
    expect(await done).toBe(true);
  });

  it("with a few words of reply it still forks (blocker 2446)", async () => {
    app.events = [...app.events, { event: "assistant_message", blocks: [{ type: "text", text: "The mid" }] }] as never[];
    vi.mocked(api.editMessage).mockResolvedValue({ events: app.events.slice(0, 3), session: "fork", forked: true } as never);
    const done = sendEdit(3, "p, properly", [], []);
    await settle();
    expect(api.rewind).not.toHaveBeenCalled();
    expect(api.editMessage).toHaveBeenCalled();
    expect(app.activeSessionId).toBe("fork");
    finish(DONE);
    await done;
  });

  it("the rewind refused: nothing sent, the edit is the caller's to restore", async () => {
    vi.mocked(api.rewind).mockRejectedValue(new Error("no such message"));
    expect(await sendEdit(3, "p, properly", [], [])).toBe(false);
    expect(api.sendAgent).not.toHaveBeenCalled();
    expect(app.toasts.map((t) => t.text).join(" ")).toContain("no such message");
  });

  it("another chat opened in the rewind's round trip: the words go to the edited chat off screen", async () => {
    app.connection = { engine: "api", contextLimit: 200_000 } as never;
    let release: () => void = () => {};
    vi.mocked(api.rewind).mockImplementation(() => new Promise((r) => (release = () => r([] as never))));
    const done = sendEdit(3, "p, properly", [], []);
    await settle();
    app.activeSessionId = B;
    app.events = [{ event: "session_created", id: B }] as never[];
    release();
    expect(await done).toBe(true);
    expect(readDraft(A).queue.map((q) => q.text)).toEqual(["p, properly"]);
    expect(app.toasts.map((t) => t.text).join(" ")).toContain("in the chat you edited");
    expect(api.sendAgent).not.toHaveBeenCalled();
  });
});
