import { describe, expect, it, vi } from "vitest";
import { app, asideStash, flushTabs, restoreTabs, type Aside } from "./state.svelte";
import * as tabs from "./tabs";
import { chatAsidesDoc, threadsOf, parseDoc } from "./asideServer";
import { loadAsides, serializeAsides } from "./asides";
import { loadAsidesFromDisk, setPastHooks } from "./asideServer.svelte";
import type { PastMap } from "./asideHistory";

/**
 * Item 1219, second pass (2026-12-06): an aside's place survives a relaunch — the side panel's aside, the card's size
 * and minimized line — and a chat with past asides in the window still reads its open threads from disk.
 */
const disk = new Map<string, unknown>();
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  openSession: vi.fn(async () => []),
  newSession: vi.fn(async () => ({ mode: "normal", kind: "build" })),
  listSessions: vi.fn(async () => []),
  transcript: vi.fn(async () => []),
  loadChatAsides: vi.fn(async (chat: string) => disk.get(chat) ?? { v: 1, open: [], past: [] }),
  saveChatAsides: vi.fn(async () => {}),
}));

function thread(id: number, q: string, uid = `u${id}`): Aside {
  return {
    id,
    uid,
    quote: null,
    draft: false,
    anchor: null,
    turns: [{ seq: -id, question: q, partial: "ok", answer: "ok", error: null, cancelled: false, cacheRead: 0 }],
  } as Aside;
}

describe("1219: an aside's place across a relaunch", () => {
  it("the side panel comes back on its aside (thread renumbered)", async () => {
    localStorage.clear();
    app.sessions = [{ id: "poc7" }] as typeof app.sessions;
    app.activeSessionId = null;
    app.asidePanel = null;
    asideStash.set("poc7", [thread(101, "first"), thread(102, "labeling")]);
    await restoreTabs({ show: false });
    app.asidePanel = "poc7";
    app.asidePanelThread = 102;
    flushTabs();

    // The relaunch: threads numbered afresh, the panel closed with the window.
    asideStash.set("poc7", [thread(201, "first"), thread(202, "labeling")]);
    app.asidePanel = null;
    app.asidePanelThread = null;
    app.tabs = tabs.emptyWorkspace();
    await restoreTabs({ show: false });
    expect(app.asidePanel).toBe("poc7");
    expect(app.asidePanelThread).toBe(202);
  });

  it("a card's size and minimized line are kept, in the window store and on disk (already, items 1055 and 735)", () => {
    const a = { ...thread(301, "sized"), size: { width: 520, height: 340 }, minimized: true } as Aside;
    const back = loadAsides({ getItem: () => serializeAsides(new Map([["c", [a]]])) }).get("c")![0]!;
    expect(back.size).toEqual({ width: 520, height: 340 });
    expect(back.minimized).toBe(true);
    const fromDisk = threadsOf(parseDoc(JSON.parse(JSON.stringify(chatAsidesDoc([a], []))))!).open[0]!;
    expect(fromDisk.size).toEqual({ width: 520, height: 340 });
    expect(fromDisk.minimized).toBe(true);
  });

  it("a chat with past asides in the window still reads its open threads from disk", async () => {
    app.sessions = [{ id: "pastchat" }] as typeof app.sessions;
    app.activeSessionId = null;
    asideStash.delete("pastchat");
    const closed = thread(401, "closed one", "u-closed");
    const past: PastMap = { pastchat: [{ key: "k1", closedAt: 1, thread: JSON.parse(JSON.stringify(chatAsidesDoc([closed], []).open[0])) }] };
    setPastHooks(() => past, () => {});
    disk.set("pastchat", JSON.parse(JSON.stringify(chatAsidesDoc([thread(402, "still open", "u-open"), closed], past.pastchat!))));
    await loadAsidesFromDisk("pastchat");
    const open = asideStash.get("pastchat") ?? [];
    // The open one is back; the one closed in this window stays closed.
    expect(open.map((a) => a.turns[0]?.question)).toEqual(["still open"]);
  });
});
