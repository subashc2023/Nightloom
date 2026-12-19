// @vitest-environment happy-dom
/*
 * Item 1359 (his words, 2026-12-18): "I closed sorry the tab of an aside, and then it seems like it showed up at the
 * very bottom of the chat that it was created, even though it was created like super high up in that chat."
 *
 * A composer aside (no passage) had no place in the chat: its card was the column's last child, so closing its tab
 * (or a relaunch) drew it at the chat's foot. The REAL layer is mounted over a chat column of six turns; the aside
 * branched at turn 2; its tab closes; the card must hang under turn 2 — after a relaunch too, and for a thread
 * written before 1359 (its branch recovered from its own data).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
  Object.defineProperty(navigator, "platform", { value: "MacIntel", configurable: true });
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async () => {
    throw new Error("no backend");
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const tabs = await import("./tabs");
const { asideFromStored, storedAsideOf } = await import("./asides");
const { branchTurn, recoverBranch } = await import("./asideBranch");
const { CARD_GAP } = await import("./asideCard");
const AsideLayer = (await import("./AsideLayer.svelte")).default;

const CHAT = "chat-1359";
const T0 = Date.parse("2026-12-18T10:00:00Z");
const iso = (min: number) => new Date(T0 + min * 60_000).toISOString();
/** 0 created; 1/2 the first exchange (10:01, 10:02); 3/4 the second; 5/6 the third. */
const EVENTS = [
  { event: "session_created", id: CHAT, at: iso(0) },
  { event: "user_message", text: "one", at: iso(1) },
  { event: "assistant_message", model: "m", blocks: [{ type: "text", text: "r1" }], stop_reason: "end_turn", usage: {}, at: iso(2) },
  { event: "user_message", text: "two", at: iso(10) },
  { event: "assistant_message", model: "m", blocks: [{ type: "text", text: "r2" }], stop_reason: "end_turn", usage: {}, at: iso(11) },
  { event: "user_message", text: "three", at: iso(20) },
  { event: "assistant_message", model: "m", blocks: [{ type: "text", text: "r3" }], stop_reason: "end_turn", usage: {}, at: iso(21) },
];
/** Each turn's element is 100 px tall, turn k's foot at k × 100. */
const footOf = (turn: number) => turn * 100;

const swallow = (e: PromiseRejectionEvent) => e.preventDefault?.();
let mounted: Record<string, unknown>[] = [];
let viewport: HTMLElement;
let inner: HTMLElement;
const rect = (top: number, bottom: number) => ({ top, bottom, left: 0, right: 720, width: 720, height: bottom - top, x: 0, y: top, toJSON() {} }) as DOMRect;

beforeEach(() => {
  document.body.innerHTML = "";
  window.addEventListener("unhandledrejection", swallow as never);
  app.activeSessionId = CHAT;
  app.project = { id: "p", name: "P", root: "/w", exists: true } as never;
  app.events = EVENTS as never;
  app.busy = false;
  app.asidePanel = null;
  app.tabs = tabs.emptyWorkspace();
  viewport = document.createElement("div");
  inner = document.createElement("div");
  viewport.appendChild(inner);
  document.body.appendChild(viewport);
  viewport.getBoundingClientRect = () => rect(0, 800);
  inner.getBoundingClientRect = () => rect(0, 700);
  for (let k = 1; k <= 6; k++) {
    const el = document.createElement("div");
    el.dataset.turn = String(k);
    el.getBoundingClientRect = () => rect(footOf(k) - 100, footOf(k));
    inner.appendChild(el);
  }
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  app.asides = [];
  app.tabs = tabs.emptyWorkspace();
  window.removeEventListener("unhandledrejection", swallow as never);
});
async function settle(): Promise<void> {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
}
function thread(over: Record<string, unknown> = {}) {
  return {
    id: 41,
    uid: "a1359aaaa",
    quote: null,
    draft: false,
    anchor: null,
    moved: null,
    turns: [{ seq: 1, question: "side question", partial: "", answer: "side answer", error: null, cancelled: false, at: iso(3), ms: 20_000 }],
    ...over,
  };
}
function mountLayer(): void {
  mounted.push(mount(AsideLayer, { target: inner, props: { viewport, inner, proseBlocks: () => [], version: EVENTS.length } }));
}
const card = () => inner.querySelector(".aside-card") as HTMLElement | null;

describe("1359: a composer aside is drawn at its branch point, not the chat's foot", () => {
  it("branched at turn 2, its tab closed: the card hangs under turn 2", async () => {
    app.asides = [thread({ branch: 2 })] as never;
    const ws = tabs.emptyWorkspace();
    ws.panes[0]!.tabs = [tabs.makeTab({ kind: "chat", session: CHAT }), tabs.makeTab({ kind: "aside", session: CHAT, thread: 41 })];
    app.tabs = ws;
    mountLayer();
    await settle();
    expect(card()).toBeNull(); // in its tab, not drawn in the chat
    // Close the tab.
    const closed = tabs.emptyWorkspace();
    closed.panes[0]!.tabs = [tabs.makeTab({ kind: "chat", session: CHAT })];
    app.tabs = closed;
    await settle();
    const c = card()!;
    expect(c).not.toBeNull();
    expect(c.classList.contains("foot")).toBe(false);
    expect(c.style.position).toBe("absolute");
    expect(c.style.top).toBe(`${footOf(2) + CARD_GAP}px`);
  });

  it("after a relaunch (written and read back) it is still under turn 2", async () => {
    const back = asideFromStored(JSON.parse(JSON.stringify(storedAsideOf(thread({ branch: 2 }) as never))));
    expect(back?.branch).toBe(2);
    app.asides = [back!] as never;
    mountLayer();
    await settle();
    expect(card()!.style.top).toBe(`${footOf(2) + CARD_GAP}px`);
  });

  it("a thread written before 1359 (no branch) gets it back from its first question's time, and keeps it", async () => {
    const old = asideFromStored(JSON.parse(JSON.stringify(storedAsideOf(thread() as never))));
    expect(old?.branch ?? null).toBeNull();
    app.asides = [old!] as never;
    mountLayer();
    await settle();
    expect(app.asides[0]!.branch).toBe(2);
    expect(card()!.style.top).toBe(`${footOf(2) + CARD_GAP}px`);
  });

  it("a pinned thread from before 1359 gets it back from its main-chat mark; a dragged column place goes home", async () => {
    const pinned = thread({ cli: { sync: 2 }, turns: [{ seq: 1, question: "q", partial: "", answer: "a", error: null, cancelled: false }], moved: { from: "column", left: 40, top: 57053, width: 300 } });
    app.asides = [pinned] as never;
    mountLayer();
    await settle();
    expect(app.asides[0]!.branch).toBe(4);
    expect(app.asides[0]!.moved ?? null).toBeNull();
    expect(card()!.style.top).toBe(`${footOf(4) + CARD_GAP}px`);
  });

  it("branched at the newest turn: it keeps its home above the composer (the same place)", async () => {
    app.asides = [thread({ branch: 6 })] as never;
    mountLayer();
    await settle();
    expect(card()!.classList.contains("foot")).toBe(true);
  });

  it("a passage aside is untouched: no branch is given to it", async () => {
    const anchor = { turn: 3, block: 0, start: 0, end: 3, side: "below" as const };
    app.asides = [thread({ anchor, quote: { text: "two", turn: 3 } })] as never;
    mountLayer();
    await settle();
    expect(app.asides[0]!.branch ?? null).toBeNull();
  });
});

describe("1359: where a composer aside branches (pure)", () => {
  it("at the last finished reply; a running turn is left out", () => {
    expect(branchTurn(EVENTS as never, false)).toBe(6);
    expect(branchTurn(EVENTS as never, true)).toBe(4);
    expect(branchTurn(EVENTS.slice(0, 2) as never, true)).toBe(1);
    expect(branchTurn(EVENTS.slice(0, 1) as never, false)).toBeNull();
  });
  it("recovers from the first added updates block when he added some (sync moved on)", () => {
    const a = { anchor: null, quote: null, cli: { sync: 3 }, turns: [{}, { updates: "Meanwhile in the main chat — replies 2–3:\n…" }] };
    expect(recoverBranch(a, EVENTS as never)).toBe(2);
  });
});
