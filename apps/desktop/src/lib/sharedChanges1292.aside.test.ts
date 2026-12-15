import { beforeEach, describe, expect, it, vi } from "vitest";

// Item 1292, asides as receivers: another chat's change rides an aside's
// question at its end (on the wire only — the card shows his words), once;
// the phone's strip reads the same rows from the window.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  askAside: vi.fn(async () => ({ answer: "because", cost: 0, cache_read: 10, is_error: false, notices: [] })),
  cancelAside: vi.fn(async () => null),
}));

const api = await import("./api");
const { app, askAside, followUpAside } = await import("./state.svelte");
const { addSharedChange, shared } = await import("./asideNotes.svelte");
const { phonePending, phoneDrop } = await import("./remoteHandlers");

const xlsx = { path: "budget.xlsx", added: null, removed: null, how: "shell" as const };
const md = { path: "plan.md", added: 2, removed: 0, how: "edited" as const };
const wire = () => vi.mocked(api.askAside).mock.calls.at(-1)![0] as string;

beforeEach(() => {
  vi.clearAllMocks();
  shared.notes = [];
  shared.prefs = { off: [], since: {} };
  app.activeSessionId = "chat-poc";
  app.project = { id: "p1", name: "P" } as never;
  app.asides = [];
  app.aside = null;
  app.events = [];
  app.connection = {
    provider: "claude-code",
    model: "default",
    thinking: "off",
    tools: false,
    contextLimit: null,
    price: null,
    mcp: [],
    reviewers: [],
    workspace: "/tmp",
    search: null,
    knowledge: null,
    engine: "claude-code",
    agent: null,
  } as never;
});

describe("asides hear other chats' changes (item 1292)", () => {
  it("first question: what the chat had not heard; follow-up: only what came after; each once", async () => {
    addSharedChange("p1", "chat-blue", "BlueDot", false, [xlsx], "n1", Date.now() - 10_000);
    await askAside("why?");
    expect(wire()).toMatch(/^why\?\n\n<nightloom-aside-changes>[\s\S]*chat "BlueDot" changed: `budget\.xlsx`/);
    expect(app.asides[0]!.turns[0]!.question).toBe("why?");
    const a = app.asides[0]!;
    expect(phonePending("chat-poc", { aside: "next" }, "p1").rows).toEqual([]);
    addSharedChange("p1", "chat-blue", "BlueDot", true, [md], "n2");
    expect(phonePending("chat-poc", { aside: "next" }, "p1").rows.map((r) => r.path)).toEqual(["plan.md"]);
    await followUpAside("and?", a);
    expect(wire()).toContain('an aside of chat "BlueDot" changed: `plan.md`');
    expect(wire()).not.toContain("budget.xlsx");
    await followUpAside("more?", a);
    expect(wire()).not.toContain("nightloom-aside-changes");
  });

  it("the chat's switch covers its asides", async () => {
    shared.prefs = { off: ["chat-poc"], since: {} };
    addSharedChange("p1", "chat-blue", "BlueDot", false, [xlsx]);
    await askAside("why?");
    expect(wire()).not.toContain("nightloom-aside-changes");
  });

  it("the phone reads the chat's own rows from the window", () => {
    addSharedChange("p1", "chat-blue", "BlueDot", false, [xlsx, md], "n1");
    const got = phonePending("chat-poc", { project: "p9" }, "p1");
    expect(got.sharing).toBe(true);
    expect(got.rows.map((r) => [r.from, r.path, r.recipient])).toEqual([
      ['chat "BlueDot"', "budget.xlsx", "chat-poc"],
      ['chat "BlueDot"', "plan.md", "chat-poc"],
    ]);
  });

  it("review fix: the phone's rows use the chat's own project, never the request's", () => {
    addSharedChange("p1", "chat-blue", "BlueDot", false, [xlsx], "n1");
    addSharedChange("p2", "chat-red", "Red", false, [md], "n2");
    expect(phonePending("chat-poc", { project: "p2" }, "p1").rows.map((r) => r.path)).toEqual(["budget.xlsx"]);
    expect(phonePending("chat-poc", { project: "p1" }, null).rows).toEqual([]);
  });

  it("review fix: the phone's × drops only for the URL's chat or its own asides", async () => {
    addSharedChange("p1", "chat-blue", "BlueDot", false, [xlsx, md], "n1");
    expect(() => phoneDrop("chat-poc", { recipient: "chat-other", kind: "shared", note: "n1", path: "plan.md" })).toThrow();
    expect(() => phoneDrop("chat-poc", { recipient: "aside:nope", kind: "shared", note: "n1", path: "plan.md" })).toThrow();
    expect(shared.notes[0]!.dropped).toEqual({});
    phoneDrop("chat-poc", { recipient: "chat-poc", kind: "shared", note: "n1", path: "plan.md" });
    expect(shared.notes[0]!.dropped).toEqual({ "chat-poc": ["plan.md"] });
    await askAside("why?");
    const uid = app.asides[0]!.uid!;
    phoneDrop("chat-poc", { recipient: `aside:${uid}`, kind: "shared", note: "n1", path: "budget.xlsx" });
    expect(shared.notes[0]!.dropped[`aside:${uid}`]).toEqual(["budget.xlsx"]);
  });
});
