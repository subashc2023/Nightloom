// @vitest-environment happy-dom
/*
 * Item 1337 (his pick, "lit ground", blocker 2736): a page inside a reply drawn as part of the reply. His complaint
 * about the design round's harness (2026-12-17: "glitchy", "spasms out") is the checklist here: the hover is the
 * card's wherever the pointer comes in (never its position), the button row never changes the layout, the transcript's
 * place holds when the page grows or is hidden, Expand keeps the place, and Hide stays hidden across leaving and
 * coming back.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { flushSync, mount, tick, unmount } from "svelte";
import ReplyPage from "./ReplyPage.svelte";
import { resetViewState, viewSet } from "./viewState";
import { hoverWatch, inside, keepBelow } from "./replyPageInline";
import HtmlPage from "./HtmlPage.svelte";
import { BRIDGE_TAG, FIT_TRACK, fitHeight, trackFit } from "./htmlPage";

const src = readFileSync(`${process.cwd()}/src/lib/ReplyPage.svelte`, "utf8");
const diagramCss = readFileSync(`${process.cwd()}/src/lib/diagramBlock.css`, "utf8");
const HTML = "<!doctype html><title>Chart</title><p>hello</p>";
let roots: ReturnType<typeof mount>[] = [];

beforeEach(() => {
  localStorage.clear();
  resetViewState();
});
afterEach(() => {
  for (const r of roots) unmount(r);
  roots = [];
  document.body.innerHTML = "";
});

/** A scroll view (the transcript) holding a page card, its content tall enough to scroll. */
function put(pageKey = "k1337"): { view: HTMLElement; card: () => HTMLElement } {
  const view = document.createElement("div");
  view.style.overflowY = "auto";
  view.style.height = "400px";
  const host = document.createElement("div");
  view.appendChild(host);
  document.body.appendChild(view);
  roots.push(mount(ReplyPage, { target: host, props: { html: HTML, title: "Chart", pageKey } }));
  flushSync();
  return { view, card: () => view.querySelector<HTMLElement>("[data-reply-page]")! };
}

function rect(top: number, height: number) {
  return { top, bottom: top + height, left: 0, right: 600, width: 600, height, x: 0, y: top, toJSON: () => ({}) } as DOMRect;
}

function pointer(type: string, init: { x?: number; y?: number; kind?: string; related?: EventTarget | null } = {}) {
  const e = new MouseEvent(type, { bubbles: type !== "pointerenter" && type !== "pointerleave", clientX: init.x ?? 0, clientY: init.y ?? 0, relatedTarget: init.related ?? null });
  Object.defineProperty(e, "pointerType", { value: init.kind ?? "mouse" });
  return e;
}

describe("1337: at rest the page is part of the reply", () => {
  it("draws no frame and no head bar; the buttons sit under the page, in the reply footer's style", () => {
    const { card } = put();
    const c = card();
    expect(c.querySelector(".rp-head")).toBeNull();
    const acts = c.querySelector(".rp-acts")!;
    expect(acts).not.toBeNull();
    const words = Array.from(acts.querySelectorAll("button")).map((b) => b.textContent!.trim());
    expect(words).toEqual(["Source", "Copy", "Reload", "Expand", "Hide"]);
    for (const b of Array.from(acts.querySelectorAll("button"))) expect(b.className).toMatch(/ns-btn ghost small/);
    // The rows come after the page, not before it.
    expect(c.firstElementChild!.className).toMatch(/rp-body/);
  });
  it("is drawn at its full height up to five window heights (a sane ceiling), scrolling inside past it", () => {
    expect(src).toMatch(/fit cap=\{ceil\}/);
    expect(src).toMatch(/const CEIL_SCREENS = 5;/);
  });
});

describe("1337: the hover is the card's, wherever the pointer comes in", () => {
  it("lights on entering from any edge, the same class each time", () => {
    const { card } = put();
    const c = card();
    c.getBoundingClientRect = () => rect(100, 300);
    for (const y of [101, 250, 399]) {
      c.dispatchEvent(pointer("pointerenter", { y }));
      flushSync();
      expect(c.classList.contains("hot"), `entered at y=${y}`).toBe(true);
      // Out by the side: the reply sees the pointer over something else.
      document.body.dispatchEvent(pointer("pointerover", { y: 50 }));
      flushSync();
      expect(c.classList.contains("hot")).toBe(false);
    }
  });
  it("stays lit while the pointer is over the page's own frame (a leave whose point is still on the card)", () => {
    const { card } = put();
    const c = card();
    c.getBoundingClientRect = () => rect(100, 300);
    c.dispatchEvent(pointer("pointerenter", { y: 102 }));
    c.dispatchEvent(pointer("pointerleave", { x: 300, y: 104 }));
    window.dispatchEvent(pointer("pointerout", { x: 300, y: 104 }));
    flushSync();
    expect(c.classList.contains("hot")).toBe(true);
    // Leaving for real: the point is outside.
    c.dispatchEvent(pointer("pointerleave", { x: 300, y: 420 }));
    flushSync();
    expect(c.classList.contains("hot")).toBe(false);
  });
  it("moving inside the card (to the button row) keeps it lit; touch never lights it", () => {
    const { card } = put();
    const c = card();
    c.getBoundingClientRect = () => rect(100, 300);
    c.dispatchEvent(pointer("pointerenter", { kind: "touch" }));
    flushSync();
    expect(c.classList.contains("hot")).toBe(false);
    c.dispatchEvent(pointer("pointerenter", { y: 300 }));
    c.querySelector(".rp-acts button")!.dispatchEvent(pointer("pointerover", { y: 390 }));
    flushSync();
    expect(c.classList.contains("hot")).toBe(true);
  });
  it("hoverWatch stops cleanly (no listener left on the window)", () => {
    const el = document.createElement("div");
    document.body.appendChild(el);
    let on = false;
    const w = hoverWatch(el, (v) => (on = v));
    el.dispatchEvent(pointer("pointerenter"));
    expect(on).toBe(true);
    w.stop();
    document.body.dispatchEvent(pointer("pointerover"));
    expect(on).toBe(true); // nothing listens any more
    expect(inside(rect(0, 10), 5, 10)).toBe(true);
    expect(inside(rect(0, 10), 5, 11)).toBe(false);
  });
  it("the effect is drawn from the card's class and centred, never from the pointer's place", () => {
    expect(src).toMatch(/\.rp\.hot \.rp-ground \{/);
    expect(src).toMatch(/\.rp\.hot \.rp-acts,/);
    expect(src).not.toMatch(/\.rp:hover/);
    expect(src).not.toMatch(/clientX|clientY/);
    expect(src).toMatch(/mask-position: center;/);
  });
});

describe("1337: nothing moves", () => {
  it("the button row keeps its height hidden or shown (only opacity and a 2 px transform change)", () => {
    const rule = /\.rp-acts \{([^}]*)\}/.exec(src)![1];
    expect(rule).toMatch(/min-height: 26px;/);
    expect(rule).toMatch(/opacity: 0;/);
    expect(rule).not.toMatch(/display: none|height: 0/);
    const shown = /\.rp\.hot \.rp-acts,\s*\.rp-acts:focus-within \{([^}]*)\}/.exec(src)![1];
    expect(shown.replace(/\s+/g, " ").trim()).toBe("opacity: 1; transform: none;");
  });
  it("a page drawn again takes the height it last drew at (asleep or loading)", () => {
    viewSet("page.h:kh", 777, 0, { session: true });
    const { card } = put("kh");
    const frame = card().querySelector("iframe, .wait, .rp-asleep") as HTMLElement;
    expect(frame.style.height).toBe("777px");
  });
  it("the page's own area is left out of scroll anchoring, so the browser anchors on what follows it", () => {
    expect(/\.rp-body \{([^}]*)\}/.exec(src)![1]).toMatch(/overflow-anchor: none;/);
  });
  it("growth above the view scrolls by the same amount; a page that starts in view grows downward", () => {
    expect(keepBelow(-200, 0, 300)).toBe(300);
    expect(keepBelow(-200, 0, -150)).toBe(-150);
    expect(keepBelow(10, 0, 300)).toBe(0);
    expect(keepBelow(0, 0, 300)).toBe(0);
  });
});

describe("1337: Hide and Expand keep his place", () => {
  it("Hide on a page that starts above the view keeps its foot where it was (the lines below do not move)", async () => {
    const { view, card } = put();
    const c = card();
    view.getBoundingClientRect = () => rect(0, 400);
    view.scrollTop = 3000;
    let h = 1900;
    // The card's top 1600 px above the view; its foot (the buttons) at 300. Its top stays put as it folds.
    c.getBoundingClientRect = () => rect(-1600, h);
    const hide = Array.from(c.querySelectorAll("button")).find((b) => b.textContent!.includes("Hide"))!;
    const at = view.scrollTop;
    hide.click();
    h = 28; // folded to one line
    await tick();
    await new Promise((r) => setTimeout(r, 0));
    // happy-dom has no layout: the stub folds the card from 1900 px to 28, so its foot moved up by 1872.
    expect(card().querySelector(".rp-fold")).not.toBeNull();
    expect(view.scrollTop).toBe(at - 1872);
  });
  it("Hide on a page that starts in view leaves the scroll alone", async () => {
    const { view, card } = put();
    const c = card();
    view.getBoundingClientRect = () => rect(0, 400);
    view.scrollTop = 500;
    c.getBoundingClientRect = () => rect(40, 300);
    Array.from(c.querySelectorAll("button")).find((b) => b.textContent!.includes("Hide"))!.click();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
    expect(view.scrollTop).toBe(500);
  });
  it("Expand opens over the window and Esc closes it; the transcript's place is untouched", async () => {
    const { view, card } = put();
    view.scrollTop = 640;
    Array.from(card().querySelectorAll("button")).find((b) => b.textContent!.includes("Expand"))!.click();
    flushSync();
    expect(document.querySelector(".rp-over")).not.toBeNull();
    expect(view.scrollTop).toBe(640);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    flushSync();
    expect(document.querySelector(".rp-over")).toBeNull();
    expect(view.scrollTop).toBe(640);
  });
});

describe("1337: every view keeps its state", () => {
  it("Hide stays hidden across leaving and coming back (unmount, mount again)", () => {
    const a = put("keep");
    Array.from(a.card().querySelectorAll("button")).find((b) => b.textContent!.includes("Hide"))!.click();
    flushSync();
    expect(a.card().querySelector(".rp-fold")).not.toBeNull();
    for (const r of roots) unmount(r);
    roots = [];
    document.body.innerHTML = "";
    const b = put("keep");
    expect(b.card().querySelector(".rp-fold")).not.toBeNull();
    expect(b.card().querySelector(".rp-acts")).toBeNull();
    // Show again, and that is kept too.
    Array.from(b.card().querySelectorAll("button")).find((x) => x.textContent!.includes("Show"))!.click();
    flushSync();
    for (const r of roots) unmount(r);
    roots = [];
    document.body.innerHTML = "";
    expect(put("keep").card().querySelector(".rp-acts")).not.toBeNull();
  });
});

describe("1337: diagrams get the same treatment", () => {
  it("a drawn diagram has no frame at rest, its head at the foot shown on hover, its ground lit on hover", () => {
    expect(diagramCss).toMatch(/\.md-diagram-mount\.is-drawn:not\(\.is-source\) \{[^}]*border: none;/);
    expect(diagramCss).toMatch(/\.md-diagram-mount\.is-drawn:not\(\.is-source\) \.md-diagram-head \{[^}]*order: 2;[^}]*min-height: 26px;[^}]*opacity: 0;/);
    expect(diagramCss).toMatch(/\.md-diagram-mount\.is-drawn:not\(\.is-source\):hover \.md-diagram-frame::before \{[^}]*opacity: 1;/);
    // No longer behind the design round's switch.
    expect(diagramCss).not.toMatch(/data-rp-look/);
  });
});

describe("1337 review: a page sized by its frame (100vh) does not feed back", () => {
  const VH_PAGE = "<style>body{min-height:100vh}</style><p>full-screen page</p>";
  it("trackFit: reports that each exceed the frame by the same few px lock the frame where it was", () => {
    let t = FIT_TRACK;
    let frame = fitHeight(null, 4000); // 320 before the page says
    const seen: number[] = [];
    for (let i = 0; i < 40; i++) {
      t = trackFit(t, frame + 4, frame); // body bottom = 100vh + the 2+2 px padding
      frame = fitHeight(t.h, 4000);
      seen.push(frame);
    }
    expect(Math.max(...seen)).toBeLessThanOrEqual(328);
    expect(frame).toBe(320);
    expect(t.locked).toBe(true);
  });
  it("trackFit: a page whose own content grows is followed (different excess each time)", () => {
    let t = FIT_TRACK;
    let frame = 320;
    for (const h of [330, 352, 390, 1078]) {
      t = trackFit(t, h, frame);
      frame = fitHeight(t.h, 4000);
    }
    expect(frame).toBe(1078);
    expect(t.locked).toBe(false);
  });
  it("the real HtmlPage with a 100vh page settles near its start height, never at the 100000 px clamp", () => {
    const el = document.createElement("div");
    document.body.appendChild(el);
    const fits: number[] = [];
    roots.push(mount(HtmlPage, { target: el, props: { html: VH_PAGE, place: "t:vh", title: "vh", fit: true, cap: 4000, onfit: (h: number) => fits.push(h) } }));
    flushSync();
    const f = el.querySelector("iframe")!;
    for (let i = 0; i < 30; i++) {
      const H = parseInt(f.style.height, 10);
      window.dispatchEvent(new MessageEvent("message", { data: { tag: BRIDGE_TAG, kind: "size", h: H + 4, vh: H }, source: f.contentWindow }));
      flushSync();
    }
    expect(parseInt(f.style.height, 10)).toBeLessThanOrEqual(328);
    expect(Math.max(0, ...fits)).toBeLessThanOrEqual(328);
  });
  it("a page past the ceiling is drawn at the ceiling and told to scroll inside", () => {
    const el = document.createElement("div");
    document.body.appendChild(el);
    roots.push(mount(HtmlPage, { target: el, props: { html: "<p>x</p>", place: "t:ceil", title: "c", fit: true, cap: 4000 } }));
    flushSync();
    const f = el.querySelector("iframe")!;
    const sent: unknown[] = [];
    f.contentWindow!.postMessage = ((m: unknown) => sent.push(m)) as never;
    window.dispatchEvent(new MessageEvent("message", { data: { tag: BRIDGE_TAG, kind: "size", h: 9000, vh: 320 }, source: f.contentWindow }));
    flushSync();
    expect(f.style.height).toBe("4000px");
    expect(sent).toContainEqual({ tag: BRIDGE_TAG, kind: "overflow", on: true });
  });
});

describe("1337 review: the hover ends when the pointer leaves the window from the page's frame", () => {
  it("the page's bridge says it left: off after a moment, unless the pointer is back on the card", async () => {
    // No IntersectionObserver: the card counts as on screen and its frame is made at once.
    const io = globalThis.IntersectionObserver;
    (globalThis as { IntersectionObserver?: unknown }).IntersectionObserver = undefined;
    const { card } = put("kleave");
    globalThis.IntersectionObserver = io;
    const c = card();
    c.getBoundingClientRect = () => rect(100, 300);
    c.dispatchEvent(pointer("pointerenter", { y: 102 }));
    flushSync();
    const f = c.querySelector("iframe")!;
    window.dispatchEvent(new MessageEvent("message", { data: { tag: BRIDGE_TAG, kind: "leave" }, source: f.contentWindow }));
    await new Promise((r) => setTimeout(r, 150));
    flushSync();
    expect(c.classList.contains("hot")).toBe(false);
    // Out of the frame onto the button row instead: the row's pointerover keeps it lit.
    c.dispatchEvent(pointer("pointerenter", { y: 102 }));
    window.dispatchEvent(new MessageEvent("message", { data: { tag: BRIDGE_TAG, kind: "leave" }, source: f.contentWindow }));
    c.querySelector(".rp-acts button")!.dispatchEvent(pointer("pointerover", { y: 390 }));
    await new Promise((r) => setTimeout(r, 150));
    flushSync();
    expect(c.classList.contains("hot")).toBe(true);
  });
  it("leaving the window from the reply's own document, or the window losing focus, ends it", () => {
    const el = document.createElement("div");
    document.body.appendChild(el);
    let on = false;
    const w = hoverWatch(el, (v) => (on = v));
    el.dispatchEvent(pointer("pointerenter"));
    document.documentElement.dispatchEvent(new MouseEvent("mouseleave"));
    expect(on).toBe(false);
    el.dispatchEvent(pointer("pointerenter"));
    window.dispatchEvent(new Event("blur"));
    expect(on).toBe(false);
    w.stop();
  });
});

describe("1337 review: Hide is never corrected twice", () => {
  it("the button row stays a scroll anchor (opting it out let a page straddling the top move the lines under it)", () => {
    expect(/\.rp-acts \{([^}]*)\}/.exec(src)![1]).not.toMatch(/overflow-anchor/);
  });
  it("where the browser already held the place (native anchoring), keeping() adds nothing", async () => {
    const { view, card } = put("knative");
    const c = card();
    view.getBoundingClientRect = () => rect(0, 400);
    view.scrollTop = 3000;
    let folded = false;
    // Before: top 1600 px above, foot at 300. After the fold the browser has already scrolled so the foot is at 300.
    c.getBoundingClientRect = () => (folded ? rect(272, 28) : rect(-1600, 1900));
    Array.from(c.querySelectorAll("button")).find((b) => b.textContent!.includes("Hide"))!.click();
    folded = true;
    view.scrollTop = 3000 - 1872; // the browser's own correction
    await tick();
    await new Promise((r) => setTimeout(r, 0));
    expect(view.scrollTop).toBe(3000 - 1872);
  });
});
