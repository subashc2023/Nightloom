// Item 1330: a note picked from the Notes list (or the graph, or Recovered drafts) opens in a new tab; the tab in
// front keeps its chat; a tab already showing the note, in either pane, is brought forward instead.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { app, openSession, reflectTabs, showNote } from "./state.svelte";
import * as tabs from "./tabs";
import { openGraphTab, openNoteTab } from "./openNoteTab";

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  openSession: vi.fn(async () => [{ event: "session_created", at: "2026-01-01T00:00:00Z", kind: "build", mode: "normal" }]),
  listSessions: vi.fn(async () => []),
}));

const label = (c: tabs.TabContent) => (c.kind === "chat" ? (c.session ?? "new") : c.kind === "note" ? c.name : c.kind);
const all = () => app.tabs.panes.map((p) => p.tabs.map((t) => label(t.content)));
const front = () => label(tabs.activeTab(tabs.focusedPane(app.tabs)).content);

beforeEach(async () => {
  app.tabs = tabs.emptyWorkspace();
  app.openNext = "replace";
  app.activeSessionId = null;
  app.events = [];
  app.view = "chat";
  app.openNote = null;
  await openSession("a");
  reflectTabs();
});

describe("a note from the Notes list opens in a new tab", () => {
  it("the chat's tab stays; the note lands beside it", async () => {
    await openNoteTab("project", "plan.md");
    expect(all()).toEqual([["a", "plan.md"]]);
    expect(front()).toBe("plan.md");
    expect(app.openNext).toBe("replace");
  });

  it("a second note opens its own tab too; the first stays", async () => {
    await openNoteTab("project", "plan.md");
    await openNoteTab("knowledge", "me.md");
    expect(all()).toEqual([["a", "plan.md", "me.md"]]);
  });

  it("the note already in a tab is brought forward, not opened twice", async () => {
    await openNoteTab("project", "plan.md");
    await openSession("a");
    reflectTabs();
    expect(front()).toBe("a");
    await openNoteTab("project", "plan.md");
    expect(all()).toEqual([["a", "plan.md"]]);
    expect(front()).toBe("plan.md");
    expect(app.view).toBe("note");
  });

  it("the note in the other pane is focused there, not duplicated here", async () => {
    await openNoteTab("project", "plan.md");
    const noteTab = tabs.activeTab(tabs.focusedPane(app.tabs));
    tabs.openBeside(app.tabs, { kind: "chat", session: "a" }, "new");
    // Move the note out of the left pane so it lives only in the right one.
    const left = app.tabs.panes[0];
    left.tabs = left.tabs.filter((t) => t.id !== noteTab.id);
    left.active = left.tabs[0].id;
    app.tabs.panes[1].tabs.push(noteTab);
    app.tabs.focused = left.id;
    await openSession("a");
    await openNoteTab("project", "plan.md");
    expect(app.tabs.focused).toBe(app.tabs.panes[1].id);
    expect(tabs.allTabs(app.tabs).filter((t) => label(t.content) === "plan.md")).toHaveLength(1);
  });

  it("old behaviour for contrast: a bare showNote takes the chat's tab over", () => {
    showNote("project", "plan.md");
    expect(all()).toEqual([["plan.md"]]);
  });

  it("the graph opens in its own tab", () => {
    openGraphTab();
    expect(all()).toEqual([["a", "graph"]]);
    expect(app.openNext).toBe("replace");
  });
});

