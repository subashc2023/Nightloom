import { beforeEach, describe, expect, it, vi } from "vitest";

// Item 1334: a send off screen (a limit resume, a continue-later, a scheduled or queued message) starts its chat's
// background record as the message alone and reads the chat's log under it. That read raced the turn it starts —
// refused once the turn runs — and its refusal was swallowed: the chat opened mid-turn showed the message alone.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(),
  transcript: vi.fn(),
  peekSession: vi.fn(),
  openSession: vi.fn(),
  listSessions: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
}));

const api = await import("./api");
const { app, runInChat, attach } = await import("./state.svelte");
const { underLog } = await import("./browse");

const A = "chat-1334";
const q = (text: string) => ({ id: 1, text, attachments: [] }) as never;
const born = { event: "session_created", id: A, at: "2026-12-02T16:29:37Z" };
const history = [
  born,
  { event: "user_message", text: "the plan", at: "2026-12-02T16:30:00Z" },
  { event: "turn_end", at: "2026-12-02T16:30:06Z" },
];
const RUNNING =
  "the chat is running a turn — the transcript is what is on screen, and it refreshes when the turn ends";

/** A turn that runs until `end()`. */
function running(): () => void {
  let end!: () => void;
  const done = new Promise(
    (r) =>
      (end = () =>
        r({ delivered: [], notices: [], is_error: false, refused: [] })),
  );
  vi.mocked(api.sendAgent).mockReturnValue(done as never);
  return end;
}
const flush = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  vi.clearAllMocks();
  for (const k of Object.keys(app.background)) delete app.background[k];
  app.connection = { engine: "claude-code", contextLimit: 200_000 } as never;
  app.activeSessionId = "elsewhere";
  app.project = null;
  app.busy = false;
  app.events = [];
});

describe("an off-screen send keeps its chat's history under it (item 1334)", () => {
  it("a read refused by its running turn falls back to the log on disk", async () => {
    const end = running();
    vi.mocked(api.transcript).mockRejectedValue(RUNNING);
    vi.mocked(api.peekSession).mockResolvedValue([
      ...history,
      { event: "user_message", text: "go on", at: "x" },
    ] as never);
    const sent = runInChat(A, q("go on"), undefined, { contextLimit: null });
    await flush();
    const b = app.background[A]!;
    expect(b.events.map((e) => (e as { event: string }).event)).toEqual([
      "session_created",
      "user_message",
      "turn_end",
      "user_message",
    ]);
    expect(b.logPending).toBe(false);
    end();
    await sent;
  });

  it("opened mid-turn with no log read yet: the open's read goes under the message", async () => {
    const end = running();
    vi.mocked(api.transcript).mockRejectedValue(RUNNING);
    vi.mocked(api.peekSession).mockRejectedValue("not found");
    vi.mocked(api.openSession).mockResolvedValue([
      ...history,
      { event: "user_message", text: "go on", at: "x" },
    ] as never);
    const sent = runInChat(A, q("go on"), undefined, { contextLimit: null });
    await flush();
    expect(app.background[A]!.events.length).toBe(1);
    await attach(A);
    expect(app.activeSessionId).toBe(A);
    expect(app.events[0]).toMatchObject({ event: "session_created" });
    expect(
      app.events.filter((e) => (e as { text?: string }).text === "go on")
        .length,
    ).toBe(1);
    end();
    await sent;
  });
});

describe("underLog (item 1334)", () => {
  it("adds only his messages the log has not written yet", () => {
    const mine = { event: "user_message", text: "go on", at: "x" };
    expect(underLog(history, [mine])).toEqual([...history, mine]);
    expect(underLog([...history, mine], [mine])).toEqual([...history, mine]);
  });
});
