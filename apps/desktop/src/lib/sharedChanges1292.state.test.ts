import { beforeEach, describe, expect, it, vi } from "vitest";

// Item 1292: another chat's change rides this chat's next message, named by
// its source chat, once; his × drops one change; the switch turns it off;
// a failed send gives it back.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
}));

const api = await import("./api");
const { app, runInChat } = await import("./state.svelte");
const { addSharedChange, dropPendingChange, pendingForChat, setHearsOthers, shared } = await import("./asideNotes.svelte");

const POC = "chat-poc";
const BLUE = "chat-blue";
const DONE = { delivered: [], notices: [], is_error: false, refused: [] };
const q = (text: string) => ({ id: 1, text, attachments: [] }) as never;
const was = { project: "p1" } as never;
const xlsx = { path: "budget.xlsx", added: null, removed: null, how: "shell" as const };
const md = { path: "plan.md", added: 2, removed: 0, how: "edited" as const };

beforeEach(() => {
  vi.clearAllMocks();
  shared.notes = [];
  shared.prefs = { off: [], since: {} };
  for (const k of Object.keys(app.background)) delete app.background[k];
  app.connection = { engine: "claude-code", contextLimit: 200_000 } as never;
  app.activeSessionId = "elsewhere";
  app.busy = false;
});

const sentText = () => vi.mocked(api.sendAgent).mock.calls.at(-1)![0] as string;

describe("other chats' changes ride the next message (item 1292)", () => {
  it("names the source chat, goes once, and never to the source itself", async () => {
    vi.mocked(api.sendAgent).mockResolvedValue(DONE as never);
    addSharedChange("p1", BLUE, "BlueDot", false, [xlsx]);
    await runInChat(POC, q("next"), was, { contextLimit: null });
    expect(sentText()).toContain('- chat "BlueDot" changed: `budget.xlsx`');
    await runInChat(POC, q("again"), was, { contextLimit: null });
    expect(sentText()).toBe("again");
    await runInChat(BLUE, q("mine"), was, { contextLimit: null });
    expect(sentText()).toBe("mine");
  });

  it("his × leaves one change out", async () => {
    vi.mocked(api.sendAgent).mockResolvedValue(DONE as never);
    addSharedChange("p1", BLUE, "BlueDot", true, [xlsx, md], "n1");
    dropPendingChange(POC, "shared", "n1", "budget.xlsx");
    expect(pendingForChat(POC, "p1").others[0]!.changes.map((c) => c.path)).toEqual(["plan.md"]);
    await runInChat(POC, q("next"), was, { contextLimit: null });
    expect(sentText()).toContain('an aside of chat "BlueDot" changed: `plan.md`');
    expect(sentText()).not.toContain("budget.xlsx");
  });

  it("the switch off: nothing rides", async () => {
    vi.mocked(api.sendAgent).mockResolvedValue(DONE as never);
    setHearsOthers(POC, false);
    addSharedChange("p1", BLUE, "BlueDot", false, [xlsx]);
    await runInChat(POC, q("next"), was, { contextLimit: null });
    expect(sentText()).toBe("next");
  });

  it("a failed send gives the change back for the next one", async () => {
    vi.mocked(api.sendAgent).mockRejectedValueOnce(new Error("boom")).mockResolvedValue(DONE as never);
    addSharedChange("p1", BLUE, "BlueDot", false, [xlsx]);
    await runInChat(POC, q("first"), was, { contextLimit: null });
    expect(pendingForChat(POC, "p1").others).toHaveLength(1);
  });
});
