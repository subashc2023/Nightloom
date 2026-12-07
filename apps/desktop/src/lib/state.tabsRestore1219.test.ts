import { describe, expect, it, vi } from "vitest";
import { app, asideStash, flushTabs, restoreTabs, type Aside } from "./state.svelte";
import * as tabs from "./tabs";
import { chatAsidesDoc } from "./asideServer";

/**
 * Item 1219 (his report, 2026-12-06): after a quit and relaunch, the asides he had open as tabs came back as cards
 * on the chat. The localStorage store drops whole chats past its cap, so the chat had no threads at restore and its
 * aside tab was dropped; the threads then came from disk as cards. The restore reads them from disk first.
 */
const disk = new Map<string, unknown>();
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  openSession: vi.fn(async () => []),
  newSession: vi.fn(async () => ({ mode: "normal", kind: "build" })),
  listSessions: vi.fn(async () => []),
  transcript: vi.fn(async () => []),
  loadChatAsides: vi.fn(async (chat: string) => disk.get(chat) ?? { v: 1, open: [], past: [] }),
}));

function thread(id: number, q: string): Aside {
  return {
    id,
    quote: null,
    draft: false,
    anchor: null,
    turns: [{ seq: -id, question: q, partial: "ok", answer: "ok", error: null, cancelled: false, cacheRead: 0 }],
  } as Aside;
}

describe("1219: an aside tab survives a relaunch when the window's store lost its chat", () => {
  it("comes back as a tab, in front, read from disk", async () => {
    localStorage.clear();
    app.sessions = [{ id: "poc7" }, { id: "other" }] as typeof app.sessions;
    app.activeSessionId = null;
    asideStash.set("poc7", [thread(101, "first"), thread(102, "labeling")]);
    await restoreTabs({ show: false });
    const pane = tabs.makePane([
      tabs.makeTab({ kind: "chat", session: "other" }),
      tabs.makeTab({ kind: "aside", session: "poc7", thread: 102 }),
    ]);
    pane.active = pane.tabs[1].id;
    app.tabs = { panes: [pane], focused: pane.id };
    flushTabs();
    // On disk beside the chat, as the store writes it.
    disk.set("poc7", JSON.parse(JSON.stringify(chatAsidesDoc(asideStash.get("poc7")!, []))));

    // The relaunch: the localStorage store had dropped the chat (its cap).
    asideStash.delete("poc7");
    app.tabs = tabs.emptyWorkspace();
    await restoreTabs();

    const front = tabs.activeTab(tabs.focusedPane(app.tabs)).content;
    expect(front.kind).toBe("aside");
    const t = asideStash.get("poc7")?.find((a) => a.id === (front as { thread?: number }).thread);
    expect(t?.turns[0]?.question).toBe("labeling");
  });
});
