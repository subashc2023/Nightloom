import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  activateTab,
  app,
  applyTurnEvent,
  loadPaneLog,
  paneChat,
  send,
  asideInTab,
  closeNote,
  closeTab,
  dropContent,
  focusPane,
  newTab,
  openContent,
  openSession,
  reflectTabs,
  remoteSend,
  showGraph,
  showNightshift,
  showNote,
  splitTab,
  stepTab,
} from "./state.svelte";
import * as tabs from "./tabs";
import * as api from "./api";
import { drafts, readDraft } from "./drafts.svelte";

/**
 * The glue between the tab model and the one open chat (nightshift backlog
 * 099): reflection lands what the centre shows in a tab, activation opens
 * a tab's content. The backend is two commands: open a chat (its events),
 * and New chat.
 */
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  openSession: vi.fn(async (id: string) => [
    {
      event: "session_created",
      at: "2026-01-01T00:00:00Z",
      kind: "build",
      mode: "normal",
    },
    {
      event: "user_message",
      at: "2026-01-01T00:00:00Z",
      text: `hello from ${id}`,
    },
  ]),
  newSession: vi.fn(async () => ({ mode: "normal", kind: "build" })),
  peekSession: vi.fn(async (id: string) => [
    { event: "user_message", at: "2026-01-01T00:00:00Z", text: `peeked ${id}` },
  ]),
  listSessions: vi.fn(async () => []),
  transcript: vi.fn(async () => []),
}));

function label(c: tabs.TabContent): string {
  switch (c.kind) {
    case "chat":
      return c.session ?? "new";
    case "note":
      return c.name;
    case "project":
      return `project:${c.id}`;
    case "aside":
      return `aside:${c.session}`;
    default:
      return c.kind;
  }
}
const chats = (ws: tabs.Workspace) =>
  ws.panes.map((p) => p.tabs.map((t) => label(t.content)));
const front = () => label(tabs.activeTab(tabs.focusedPane(app.tabs)).content);

beforeEach(() => {
  app.tabs = tabs.emptyWorkspace();
  app.openNext = "replace";
  app.activeSessionId = null;
  app.events = [];
  app.view = "chat";
  app.openNote = null;
  app.busy = false;
  app.toasts = [];
});

describe("reflection", () => {
  it("a chat opened plainly replaces the active tab", async () => {
    await openSession("a");
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["a"]]);
    await openSession("b");
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["b"]]);
  });

  it("⌘-click opens a new tab beside the active one, once", async () => {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    await openSession("b");
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["a", "b"]]);
    expect(app.openNext).toBe("replace");
    await openSession("c");
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["a", "c"]]);
  });

  it("a note shown lands as a note tab; the chat stays open underneath", async () => {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    showNote("project", "plan.md");
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["a", "plan.md"]]);
    expect(app.activeSessionId).toBe("a");
    expect(app.view).toBe("note");
  });

  // Review E, 2026-09-17: the reflection runs only on a change, so an open
  // that changes nothing must hand the modifier back itself, or the next
  // plain click opens a tab it was not asked for.
  it("⌘-click on the chat in front, or a failed open, hands the modifier back", async () => {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    await openSession("a");
    expect(app.openNext).toBe("replace");
    await openSession("b");
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["b"]]);

    app.openNext = "new";
    vi.mocked(api.openSession).mockRejectedValueOnce(new Error("no such chat"));
    await openSession("c");
    expect(app.error).toContain("no such chat");
    expect(app.openNext).toBe("replace");
    app.error = null;
    await openSession("d");
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["d"]]);
  });

  // ~~the graph and Nightshift are not tabs and change nothing~~ —
  // backlog 140 (2026-09-17): tabs sit above everything.
  it("the graph, Nightshift and the New project form are tabs; a plain click replaces", async () => {
    await openSession("a");
    reflectTabs();
    showGraph();
    expect(chats(app.tabs)).toEqual([["graph"]]);
    app.openNext = "new";
    showNightshift();
    expect(chats(app.tabs)).toEqual([["graph", "nightshift"]]);
    expect(front()).toBe("nightshift");
    // The chat row again: replaces the Nightshift tab, the graph stays.
    await openSession("a");
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["graph", "a"]]);
  });

  it("one Nightshift tab at most: a second click focuses it, in the other pane too", async () => {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    showNightshift();
    app.openNext = "new";
    await openSession("b");
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["a", "nightshift", "b"]]);
    await splitTab(app.tabs.panes[0].tabs[2].id, "right");
    expect(chats(app.tabs)).toEqual([["a", "nightshift"], ["b"]]);
    expect(app.tabs.focused).toBe(app.tabs.panes[1].id);
    // From the right pane, the sidebar's Nightshift: the left pane's tab.
    showNightshift();
    expect(chats(app.tabs)).toEqual([["a", "nightshift"], ["b"]]);
    expect(app.tabs.focused).toBe(app.tabs.panes[0].id);
    expect(front()).toBe("nightshift");
    // And again, with the view already Nightshift but the right pane
    // focused (a mousedown there): the click still lands — dead before.
    focusPane(app.tabs.panes[1].id);
    expect(app.view).toBe("chat");
    app.view = "nightshift";
    showNightshift();
    expect(app.tabs.focused).toBe(app.tabs.panes[0].id);
    expect(chats(app.tabs)).toEqual([["a", "nightshift"], ["b"]]);
  });
});

describe("activation", () => {
  it("opens the tab's chat, and another chat while a turn runs as a view with the running chat parked", async () => {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    await openSession("b");
    reflectTabs();
    const [ta] = app.tabs.panes[0].tabs;
    await activateTab(ta.id);
    expect(app.activeSessionId).toBe("a");
    expect(app.tabs.panes[0].active).toBe(ta.id);
    const tb = app.tabs.panes[0].tabs[1];
    // ~~refused with the toast~~ — since backlog 159 the chat opens as a
    // view read from disk and the running chat ("a") is parked.
    app.busy = true;
    await activateTab(tb.id);
    expect(app.activeSessionId).toBe("b");
    expect(app.parked?.session).toBe("a");
    expect(app.tabs.panes[0].active).toBe(tb.id);
    // New chat during the pending chat's own first turn is the one refusal.
    app.parked = null;
    app.activeSessionId = null;
    await newTab();
    expect(app.toasts.at(-1)?.text).toMatch(/first turn/);
    app.busy = false;
  });

  it("steps across the strip, wrapping", async () => {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    await openSession("b");
    reflectTabs();
    await stepTab(1);
    expect(app.activeSessionId).toBe("a");
    await stepTab(1);
    expect(app.activeSessionId).toBe("b");
    await stepTab(-1);
    expect(app.activeSessionId).toBe("a");
  });
});

describe("closing", () => {
  it("⌘W lands the neighbour and opens it; the last tab becomes New chat", async () => {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    await openSession("b");
    reflectTabs();
    await closeTab();
    expect(chats(app.tabs)).toEqual([["a"]]);
    expect(app.activeSessionId).toBe("a");
    await closeTab();
    expect(chats(app.tabs)).toEqual([["new"]]);
    expect(app.activeSessionId).toBeNull();
    expect(app.tabs.panes).toHaveLength(1);
  });

  it("the live tab under a running turn stays; a background tab closes", async () => {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    await openSession("b");
    reflectTabs();
    app.busy = true;
    await closeTab();
    expect(chats(app.tabs)).toEqual([["a", "b"]]);
    await closeTab(app.tabs.panes[0].tabs[0].id);
    expect(chats(app.tabs)).toEqual([["b"]]);
  });

  // Item 686 (his "the text box where I'm supposed to type was gone"):
  // tabs closed fast, each close opening the neighbour. The neighbour's
  // open reads its log from disk (slow; iCloud) while New chat touches no
  // disk, so the last tab's New chat answered first and the neighbour's
  // late answer made the closed chat the open one under the New chat tab —
  // no tab was the live one, and the pane drew the "Not the open chat"
  // card, which has no box.
  it("tabs closed fast: a closed neighbour's slow open never lands under the last tab's New chat", async () => {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    await openSession("b");
    reflectTabs();
    let release: () => void = () => {};
    const slow = new Promise<void>((r) => (release = r));
    const open = vi.mocked(api.openSession);
    const made = vi.mocked(api.newSession);
    const order: string[] = [];
    open.mockImplementationOnce(async (id: string) => {
      await slow;
      order.push(`open ${id}`);
      return [{ event: "user_message", at: "2026-01-01T00:00:00Z", text: `hello from ${id}` }];
    });
    made.mockImplementationOnce(async () => {
      order.push("new");
      return { mode: "normal", kind: "build" };
    });
    const first = closeTab(); // b goes; a comes forward and starts opening
    const second = closeTab(); // a goes before its open answers
    await new Promise((r) => setTimeout(r, 0));
    release();
    await first;
    await second;
    await new Promise((r) => setTimeout(r, 0));
    expect(chats(app.tabs)).toEqual([["new"]]);
    expect(app.activeSessionId).toBeNull();
    // The pane draws the Welcome page (and its box) only for the live tab.
    const front = tabs.activeTab(tabs.focusedPane(app.tabs));
    expect(tabs.liveTab(app.tabs, app.activeSessionId)?.id).toBe(front.id);
    // And the backend's open chat is New chat too: its call came last.
    expect(order.at(-1)).toBe("new");
  });

  // Backlog 140: the × he found dead was the sole New chat tab's — the
  // model swapped it for an identical one and nothing showed.
  it("× on the sole New chat tab says so; on a sole chat it leaves the new-chat page", async () => {
    await closeTab();
    expect(chats(app.tabs)).toEqual([["new"]]);
    expect(app.toasts.at(-1)?.text).toMatch(/last tab/);
    app.toasts = [];
    await openSession("a");
    reflectTabs();
    await closeTab();
    expect(chats(app.tabs)).toEqual([["new"]]);
    expect(app.activeSessionId).toBeNull();
    expect(app.view).toBe("chat");
    expect(app.toasts).toHaveLength(0);
  });

  it("the note view's ← Chat closes the note tab and lands the chat", async () => {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    showNote("project", "plan.md");
    reflectTabs();
    closeNote();
    expect(chats(app.tabs)).toEqual([["a"]]);
    expect(app.view).toBe("chat");
    expect(app.openNote).toBeNull();
  });
});

// The phone's message (backlog 091) under blocker 182's one-live-chat rule
// (review E, 2026-09-17): a chat the desktop cannot open right now — a turn
// runs in another — holds the words under its own key, never the open chat's.
describe("remote-send", () => {
  it("refuses a message for a chat it cannot open, and never queues it under the open chat", async () => {
    // ~~held under that chat's key~~ — since backlog 132 the phone is told
    // (a 409) and keeps the text itself; nothing lands in y, nothing waits
    // in x's queue unseen.
    for (const k of Object.keys(drafts)) delete drafts[k];
    await openSession("y");
    reflectTabs();
    app.busy = true;
    await expect(remoteSend("x", "for x")).rejects.toThrow(/busy in another chat/);
    expect(app.activeSessionId).toBe("y");
    expect(readDraft("x").queue).toEqual([]);
    expect(readDraft("y").queue).toEqual([]);
    // For the open chat itself, a running turn queues as the composer
    // would, and says so.
    await expect(remoteSend("y", "for y")).resolves.toBe("queued");
    expect(readDraft("y").queue.map((q) => q.text)).toEqual(["for y"]);
    // ~~A photo is held on the phone, not queued: the Mac's queue holds
    // attachments, not the phone's images (item 246, 1B's patch note 1).~~
    // Since backlog 339 (2026-10-11) a photo queues too, as a chip with
    // its bytes, and goes into the running turn like a typed one.
    await expect(remoteSend("y", "look", [{ media_type: "image/png", data: "AA" }])).resolves.toBe("queued");
    expect(readDraft("y").queue.map((q) => [q.text, q.attachments.map((a) => a.kind)])).toEqual([
      ["for y", []],
      ["look", ["image"]],
    ]);
    // A council still waits on the phone.
    await expect(
      remoteSend("y", "ask all", [], [], { members: [] } as unknown as Parameters<typeof remoteSend>[4]),
    ).rejects.toThrow(/held on the phone/);
    app.busy = false;
    // Idle, a chat that will not open is refused with the reason.
    vi.mocked(api.openSession).mockRejectedValueOnce("no such chat");
    await expect(remoteSend("zz", "for zz")).rejects.toThrow(/could not open that chat/);
    expect(readDraft("zz").queue).toEqual([]);
  });
});

// Voice mode (item 246 wave 3, 3C): a message said aloud on the phone
// reaches the backend marked `spoken`, which answers it "for the ear".
describe("remote-send, spoken", () => {
  it("passes spoken to the agent engine's send, and a typed send does not", async () => {
    await openSession("v");
    reflectTabs();
    app.busy = false;
    const was = app.connection;
    app.connection = { engine: "claude-code" } as typeof app.connection;
    const spy = vi.spyOn(api, "sendAgent").mockRejectedValue("stop here");
    try {
      await expect(remoteSend("v", "said aloud", [], [], null, true)).resolves.toBe("sent");
      await vi.waitFor(() => expect(spy).toHaveBeenCalledTimes(1));
      expect(spy.mock.calls[0][0]).toBe("said aloud");
      expect(spy.mock.calls[0][5]).toBe(true);
      await vi.waitFor(() => expect(app.busy).toBe(false));
      await expect(remoteSend("v", "typed")).resolves.toBe("sent");
      await vi.waitFor(() => expect(spy).toHaveBeenCalledTimes(2));
      expect(spy.mock.calls[1][5]).toBeUndefined();
    } finally {
      spy.mockRestore();
      app.connection = was;
      app.busy = false;
    }
  });
});

describe("⌘T", () => {
  it("opens a new-chat tab beside the active one, and only one", async () => {
    await openSession("a");
    reflectTabs();
    await newTab();
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["a", "new"]]);
    expect(app.activeSessionId).toBeNull();
    await newTab();
    reflectTabs();
    expect(chats(app.tabs)).toEqual([["a", "new"]]);
  });
});

// The + chooser (backlog 140 pass 1) and the drops from outside (pass 2).
describe("openContent and dropContent", () => {
  it("the chooser opens a new tab of what he picks; a project is a card, an aside a view", async () => {
    await openSession("a");
    reflectTabs();
    await openContent({ kind: "graph" });
    expect(chats(app.tabs)).toEqual([["a", "graph"]]);
    expect(app.view).toBe("graph");
    await openContent({ kind: "note", scope: "project", name: "plan.md" });
    expect(chats(app.tabs)).toEqual([["a", "graph", "plan.md"]]);
    expect(app.openNext).toBe("replace");
    await openContent({ kind: "project", id: "p1" });
    expect(chats(app.tabs)).toEqual([["a", "graph", "plan.md", "project:p1"]]);
    // A card changes nothing global: the note is still the open one.
    expect(app.view).toBe("note");
    await openContent({ kind: "aside", session: "a" });
    expect(front()).toBe("aside:a");
    expect(asideInTab("a")).toBe(true);
    expect(asideInTab("b")).toBe(false);
    // New chat from the chooser: a new-chat tab, and one only.
    await openContent({ kind: "chat", session: null });
    expect(chats(app.tabs)).toEqual([
      ["a", "graph", "plan.md", "project:p1", "aside:a", "new"],
    ]);
    expect(app.activeSessionId).toBeNull();
    await openContent({ kind: "chat", session: null });
    expect(chats(app.tabs)[0]).toHaveLength(6);
    expect(app.openNext).toBe("replace");
  });

  it("a drop on a strip is a new tab at the index; on a half, a second pane", async () => {
    await openSession("a");
    reflectTabs();
    const pane = app.tabs.panes[0].id;
    await dropContent({ kind: "chat", session: "b" }, { pane, index: 0 });
    expect(chats(app.tabs)).toEqual([["b", "a"]]);
    expect(app.activeSessionId).toBe("b");
    await dropContent(
      { kind: "note", scope: "project", name: "x.md" },
      { pane, side: "right" },
    );
    expect(chats(app.tabs)).toEqual([["b", "a"], ["x.md"]]);
    expect(app.view).toBe("note");
    expect(app.tabs.focused).toBe(app.tabs.panes[1].id);
    // Two panes: a drop on the left pane's half lands there.
    await dropContent({ kind: "nightshift" }, { pane, side: "left" });
    expect(chats(app.tabs)).toEqual([["b", "a", "nightshift"], ["x.md"]]);
    // A singleton dropped again, on the other pane: no second tab.
    await dropContent(
      { kind: "nightshift" },
      { pane: app.tabs.panes[1].id, index: 0 },
    );
    expect(chats(app.tabs)).toEqual([["b", "a", "nightshift"], ["x.md"]]);
    // ~~Another chat under a running turn is refused with the toast.~~
    // Since backlog 159 (2026-09-18) it opens as a view of its log read
    // from disk, the running chat parked with its stream; the tab lands.
    app.busy = true;
    app.live = { segments: [] };
    const running = app.activeSessionId;
    await dropContent({ kind: "chat", session: "c" }, { pane, index: 0 });
    expect(chats(app.tabs)).toEqual([["c", "b", "a", "nightshift"], ["x.md"]]);
    expect(app.activeSessionId).toBe("c");
    // ~~read from disk (`peekSession`)~~ — since pass 2 step A1
    // (2026-09-24) opened on the backend too (`openSession` is a focus that
    // answers during the turn), so the chat on screen is the open chat.
    expect(app.events.map((e) => (e.event === "user_message" ? e.text : e.event))).toEqual([
      "session_created",
      "hello from c",
    ]);
    expect(vi.mocked(api.openSession)).toHaveBeenLastCalledWith("c");
    expect(app.parked?.session).toBe(running);
    expect(app.parked?.live).toEqual({ segments: [] });
    expect(app.live).toBeNull();
    // Back to the running chat: its stream comes back and its parked log
    // stays the view; the backend's focus follows it (A1), nothing peeked.
    const peeks = vi.mocked(api.peekSession).mock.calls.length;
    const parkedEvents = app.parked?.events;
    await openContent({ kind: "chat", session: running }, "replace");
    expect(app.parked).toBeNull();
    expect(app.activeSessionId).toBe(running);
    expect(app.live).toEqual({ segments: [] });
    expect(app.events).toBe(parkedEvents);
    expect(vi.mocked(api.openSession)).toHaveBeenLastCalledWith(running);
    expect(vi.mocked(api.peekSession).mock.calls.length).toBe(peeks);
    app.busy = false;
    app.live = null;
  });
});

/**
 * Both panes live (nightshift backlog 159, piece 5, 2026-09-30): with two
 * panes, each pane's chat shows its own live stream when its turn runs,
 * wherever that stream is kept; focus decides only where the composer
 * types. Two Claude Code turns are started through `send` (the agent call
 * stubbed to run until the test ends it) and their events are stubbed.
 */
describe("both panes live (backlog 159, piece 5)", () => {
  const texts = (id: string): string =>
    (paneChat(id)?.live?.segments ?? [])
      .map((s) => ((s as { kind: string; text?: string }).kind === "text" ? (s as { text: string }).text : ""))
      .join("");
  const delta = (text: string, chat: string) => ({ type: "text_delta", text, chat }) as Parameters<typeof applyTurnEvent>[0];
  /** The chat each pane shows, left to right. */
  const paneChats = () =>
    app.tabs.panes.map((p) => {
      const c = tabs.activeTab(p).content;
      return c.kind === "chat" ? c.session : null;
    });

  let was: typeof app.connection;
  let ends: Array<(why: string) => void>;
  beforeEach(() => {
    was = app.connection;
    app.connection = { engine: "claude-code" } as typeof app.connection;
    app.parked = null;
    app.background = {};
    app.paneLogs = {};
    app.pendingApprovals = [];
    app.live = null;
    ends = [];
    vi.spyOn(api, "sendAgent").mockImplementation(
      () => new Promise((_, reject) => ends.push((why) => reject(why))),
    );
  });
  afterEach(() => {
    for (const end of ends) end("test over");
    vi.mocked(api.sendAgent).mockRestore();
    app.connection = was;
    app.busy = false;
    app.background = {};
  });

  /** Chat a in the left pane, chat b in the right one, b focused. */
  async function twoPanes(): Promise<void> {
    await openSession("a");
    reflectTabs();
    app.openNext = "new";
    await openSession("b");
    reflectTabs();
    await splitTab(app.tabs.panes[0].tabs[1].id, "right");
    expect(paneChats()).toEqual(["a", "b"]);
    expect(app.activeSessionId).toBe("b");
  }

  it("draws two chats streaming at once, each in its own pane", async () => {
    await twoPanes();
    // The left pane shows a, not the open chat: its log, read for the pane.
    expect(paneChat("a")?.where).toBe("idle");
    // A turn in a: a click in the left pane opens it there.
    focusPane(app.tabs.panes[0].id);
    await vi.waitFor(() => expect(app.activeSessionId).toBe("a"));
    void send("count in a");
    await vi.waitFor(() => expect(ends).toHaveLength(1));
    expect(app.busy).toBe(true);
    // Back to the right pane: a's turn goes off screen and keeps running;
    // b's turn starts on screen.
    focusPane(app.tabs.panes[1].id);
    await vi.waitFor(() => expect(app.activeSessionId).toBe("b"));
    expect(app.background.a).toBeDefined();
    void send("count in b");
    await vi.waitFor(() => expect(ends).toHaveLength(2));
    // Interleaved events, each named by its chat.
    applyTurnEvent(delta("one ", "a"));
    applyTurnEvent(delta("uno ", "b"));
    applyTurnEvent(delta("two", "a"));
    applyTurnEvent(delta("dos", "b"));
    const [left, right] = paneChats();
    expect(texts(left as string)).toBe("one two");
    expect(texts(right as string)).toBe("uno dos");
    expect(paneChat("a")).toMatchObject({ where: "background", running: true });
    expect(paneChat("b")).toMatchObject({ where: "screen", running: true });
    // The tabs keep their places: focus moved, nothing else did.
    expect(paneChats()).toEqual(["a", "b"]);
  });

  it("sends a pane's running chat off screen when the pane switches to a third chat, as today", async () => {
    await twoPanes();
    void send("count in b");
    await vi.waitFor(() => expect(ends).toHaveLength(1));
    applyTurnEvent(delta("uno ", "b"));
    // The right pane opens c mid-turn: b's turn goes to the background.
    await openSession("c");
    reflectTabs();
    expect(paneChats()).toEqual(["a", "c"]);
    expect(app.activeSessionId).toBe("c");
    expect(app.busy).toBe(false);
    expect(app.background.b).toBeDefined();
    // Its stream keeps landing in its own record, not on screen.
    applyTurnEvent(delta("dos", "b"));
    expect(texts("b")).toBe("uno dos");
    expect(app.live).toBeNull();
    // And back: b comes on screen with the reply where it got to.
    await openSession("b");
    reflectTabs();
    expect(app.busy).toBe(true);
    expect(texts("b")).toBe("uno dos");
    expect(paneChat("b")?.where).toBe("screen");
  });

  it("queues in the focused pane's composer while its chat runs, and sends at once in an idle one", async () => {
    await twoPanes();
    void send("count in b");
    await vi.waitFor(() => expect(ends).toHaveLength(1));
    // Focused on the running chat: the composer's queue rule (`app.busy`)
    // holds, and a send does not start a second turn.
    expect(app.busy).toBe(true);
    await send("more");
    expect(api.sendAgent).toHaveBeenCalledTimes(1);
    // The other pane focused: its chat is idle, so its composer sends at
    // once (A2), while b keeps running off screen in the right pane.
    focusPane(app.tabs.panes[0].id);
    await vi.waitFor(() => expect(app.activeSessionId).toBe("a"));
    expect(app.busy).toBe(false);
    expect(paneChat("b")?.running).toBe(true);
    void send("now in a");
    await vi.waitFor(() => expect(api.sendAgent).toHaveBeenCalledTimes(2));
  });

  it("reads an idle pane's log once, and keeps what it drew when the re-read is empty", async () => {
    await twoPanes();
    app.paneLogs = {};
    expect(paneChat("a")).toBeNull();
    // Set after the panes open (item 1283): an open or tab switch may re-read a chat whose last turn's record is
    // pending (`rereadIfPending`, the 1282 loop) — an earlier test's chat "a" is — and that read took the one value.
    vi.mocked(api.transcript).mockResolvedValueOnce([{ event: "user_message", at: "2026-01-01T00:00:00Z", text: "from disk" }]);
    await loadPaneLog("a");
    expect(paneChat("a")?.events.map((e) => (e as { text?: string }).text)).toEqual(["from disk"]);
    // An ephemeral chat let go reads back empty: the pane keeps its log.
    await loadPaneLog("a");
    expect(paneChat("a")?.events).toHaveLength(1);
  });
});
