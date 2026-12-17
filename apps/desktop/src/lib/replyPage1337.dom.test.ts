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
  it("has no cap: the page is drawn at its full height", () => {
    expect(src).toMatch(/fit cap=\{FULL\}/);
    expect(src).toMatch(/const FULL = 1_000_000;/);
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
