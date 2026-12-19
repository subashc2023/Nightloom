// @vitest-environment happy-dom
/*
 * Item 1356 (his words: "if I'm on a certain scrollable section of [Whole] Chat, and then I go into model view and
 * then [Whole] chat back, it should be putting me back into the same section of the scroll … what if messages are
 * sent since, and then how to still find the right spot"). The REAL Transcript on a compacted chat (24 turns before
 * the compaction, 6 after), switched Whole chat → Model's view → Whole chat by the view the switch sets (`setView`).
 * happy-dom lays nothing out, so the geometry is modelled from the DOM: each top-level `[data-turn]` 200 px tall, in
 * order, under a 100 px head; the view 600 px.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { setView } = await import("./fullHistory.svelte");
const { clearViewPlaces } = await import("./viewPlace");
const Transcript = (await import("./Transcript.svelte")).default;

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1356";
const VIEW = 600;
const HEAD = 100;
const TURN = 200;
const AT = "2026-12-18T20:00:00Z";
const pair = (i: number) => [
  { event: "user_message", text: `question ${i}`, at: AT },
  { event: "assistant_message", blocks: [{ type: "text", text: `answer ${i}` }], model: "claude-opus-5-5", at: AT },
];
function chatEvents() {
  const evs: unknown[] = [];
  for (let i = 0; i < 12; i++) evs.push(...pair(i));
  evs.push({ event: "hand_off", reason: "compact", brief: "## 1. Goal\n- the run", context: 200_000, at: AT, compact: { from_session: "s1", record: "r", turn: "t", trigger: "click" } });
  for (let i = 12; i < 15; i++) evs.push(...pair(i));
  return evs as never[];
}

/** The modelled scroller: heights from the DOM, rects from scrollTop. */
function model(vp: HTMLElement) {
  const turns = () => [...vp.querySelectorAll<HTMLElement>("[data-turn]")].filter((el) => !el.parentElement?.closest("[data-turn]"));
  const content = () => HEAD + TURN * turns().length + 100;
  let top = 0;
  const max = () => Math.max(0, content() - VIEW);
  Object.defineProperty(vp, "clientHeight", { configurable: true, get: () => VIEW });
  Object.defineProperty(vp, "scrollHeight", { configurable: true, get: content });
  Object.defineProperty(vp, "scrollTop", {
    configurable: true,
    get: () => Math.min(top, max()),
    set: (v: number) => {
      const was = Math.min(top, max());
      top = Math.max(0, Math.min(v, max()));
      if (top !== was) setTimeout(() => vp.dispatchEvent(new Event("scroll")), 0);
    },
  });
  vp.getBoundingClientRect = () => ({ left: 0, top: 0, right: 800, bottom: VIEW, width: 800, height: VIEW, x: 0, y: 0, toJSON() {} }) as DOMRect;
  // Every top-level turn's rect from its order, whenever read (turns redrawn by a switch included).
  const orig = HTMLElement.prototype.getBoundingClientRect;
  HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
    if (this.hasAttribute("data-turn") && vp.contains(this)) {
      const i = turns().indexOf(this);
      if (i >= 0) {
        const t = HEAD + i * TURN - Math.min(top, max());
        return { left: 0, top: t, right: 800, bottom: t + TURN, width: 800, height: TURN, x: 0, y: t, toJSON() {} } as DOMRect;
      }
    }
    return orig.call(this);
  };
  restore = () => (HTMLElement.prototype.getBoundingClientRect = orig);
  const place = () => turns();
  /** The turn at the view's top and its offset, read off the model. */
  const reading = () => {
    const list = place();
    const s = Math.min(top, max());
    const i = list.findIndex((_, j) => HEAD + j * TURN + TURN - s > 1);
    return { turn: Number(list[i]?.getAttribute("data-turn")), offset: HEAD + i * TURN - s };
  };
  return { turns: place, reading, top: () => Math.min(top, max()), max };
}

let mounted: ReturnType<typeof mount>[] = [];
let restore: () => void = () => {};
async function settle(n = 4): Promise<void> {
  for (let i = 0; i < n; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 20));
  }
  flushSync();
}
async function draw() {
  const host = document.createElement("div");
  document.body.appendChild(host);
  mounted.push(mount(Transcript, { target: host, props: {} }));
  await settle();
  const vp = host.querySelector<HTMLElement>(".transcript")!;
  const m = model(vp);
  // Draw the whole chat: at the top until the window stops growing.
  for (let i = 0, n = -1; i < 20 && m.turns().length !== n; i++) {
    n = m.turns().length;
    vp.dispatchEvent(new WheelEvent("wheel", { deltaY: -40 }));
    vp.scrollTop = 50;
    await settle(1);
    vp.scrollTop = 0;
    await settle(2);
  }
  m.turns();
  return { vp, m };
}
/** His scroll to `px`, as the app reads it (an upward wheel tick unpins first). */
async function scrollTo(vp: HTMLElement, m: ReturnType<typeof model>, px: number) {
  vp.dispatchEvent(new WheelEvent("wheel", { deltaY: -40 }));
  vp.scrollTop = px;
  await settle(2);
  m.turns();
}
async function view(v: "model" | "whole", m: ReturnType<typeof model>) {
  setView(CHAT, v);
  await settle(6);
  m.turns();
}

beforeEach(() => {
  localStorage.clear();
  clearViewPlaces();
  document.body.innerHTML = "";
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = chatEvents();
  app.live = null as never;
  app.busy = false;
  setView(CHAT, "whole");
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  restore();
  setView(CHAT, "whole");
  app.connection = null;
});

describe("1356: Whole chat → Model's view → Whole chat keeps his place", () => {
  it("mid-scroll (a turn before the compaction): the same turn at the same offset, ±4 px; Model's view opens at its top", async () => {
    const { vp, m } = await draw();
    expect(m.turns().length, "the whole chat drawn").toBeGreaterThanOrEqual(30);
    await scrollTo(vp, m, HEAD + 9 * TURN + 37);
    const before = m.reading();
    await view("model", m);
    expect(m.top(), "Model's view at the Summary (its top)").toBe(0);
    await view("whole", m);
    const after = m.reading();
    expect(after.turn).toBe(before.turn);
    expect(Math.abs(after.offset - before.offset)).toBeLessThanOrEqual(4);
  });

  it("three messages sent while in Model's view: still the same turn at the same offset", async () => {
    const { vp, m } = await draw();
    await scrollTo(vp, m, HEAD + 11 * TURN + 90);
    const before = m.reading();
    await view("model", m);
    app.events = [...app.events, ...(pair(15) as never[]), { event: "user_message", text: "and another", at: AT } as never];
    await settle(4);
    await view("whole", m);
    const after = m.reading();
    expect(after.turn).toBe(before.turn);
    expect(Math.abs(after.offset - before.offset)).toBeLessThanOrEqual(4);
  });

  it("at the end: back at the end, new messages included", async () => {
    const { vp, m } = await draw();
    vp.scrollTop = 1e9;
    await settle(3);
    await view("model", m);
    app.events = [...app.events, ...(pair(16) as never[]), { event: "user_message", text: "one more", at: AT } as never];
    await settle(4);
    await view("whole", m);
    expect(m.max() - m.top()).toBeLessThan(8);
  });

  it("each view keeps its own place: Model's view's own scroll comes back too", async () => {
    const { vp, m } = await draw();
    await scrollTo(vp, m, HEAD + 5 * TURN + 20);
    const whole = m.reading();
    await view("model", m);
    await scrollTo(vp, m, HEAD + 1 * TURN + 50);
    const modelPlace = m.reading();
    await view("whole", m);
    expect(m.reading().turn).toBe(whole.turn);
    await view("model", m);
    const again = m.reading();
    expect(again.turn).toBe(modelPlace.turn);
    expect(Math.abs(again.offset - modelPlace.offset)).toBeLessThanOrEqual(4);
  });
});
