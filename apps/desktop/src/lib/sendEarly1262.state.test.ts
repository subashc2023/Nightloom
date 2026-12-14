import { beforeEach, describe, expect, it, vi } from "vitest";

// Item 1262 (2026-12-14): a send into a cold chat reconnected for 10 s before his message was drawn — the box
// had cleared and nothing showed. The bubble is now drawn before the reconnect; replaced by the sent message
// after it (never twice), and taken off when the turn never starts here.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
  notify: vi.fn(async () => null),
  idleSeconds: vi.fn(async () => 0),
}));

let reconnect: { resolve: () => void; reject: (e: unknown) => void } | null = null;
vi.mock("./state/layers.svelte", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./state/layers.svelte")>()),
  layersBeforeTurn: vi.fn(
    () =>
      new Promise<void>((resolve, reject) => {
        reconnect = { resolve, reject };
      }),
  ),
}));

const api = await import("./api");
const { app, send } = await import("./state.svelte");

const sends = vi.mocked(api.sendAgent);
const mine = () => app.events.filter((e) => e.event === "user_message").map((e) => (e as { text: string }).text);

async function settle(): Promise<void> {
  for (let i = 0; i < 20; i++) await Promise.resolve();
}

beforeEach(() => {
  vi.clearAllMocks();
  reconnect = null;
  app.connection = { engine: "claude-code", contextLimit: 200_000 } as never;
  app.connecting = false;
  app.busy = false;
  app.error = null;
  app.parked = null;
  app.activeSessionId = "c1";
  app.events = [];
});

describe("1262: his message shows while the chat reconnects", () => {
  it("is drawn before the reconnect ends, and once after it", async () => {
    sends.mockImplementation(() => new Promise(() => {}));
    void send("hello there");
    await settle();
    expect(reconnect).not.toBeNull();
    expect(sends).not.toHaveBeenCalled();
    expect(mine()).toEqual(["hello there"]);
    reconnect!.resolve();
    await settle();
    expect(sends).toHaveBeenCalledTimes(1);
    expect(mine()).toEqual(["hello there"]);
  });

  it("is taken off when the turn never starts, and send fails as before (the box takes his words back)", async () => {
    const p = send("lost words?");
    await settle();
    expect(mine()).toEqual(["lost words?"]);
    reconnect!.reject(new Error("connect failed"));
    await expect(p).rejects.toThrow("connect failed");
    expect(mine()).toEqual([]);
    expect(sends).not.toHaveBeenCalled();
  });
});
