// @vitest-environment happy-dom
/*
 * Item 1069 (his words, 2026-12-01: "every time i let go of the resizing thing it like glitches out for a sec. and
 * like once i touched the resize for the first time the ... menu changed positions and moved into the message … also
 * the dot dot dot menu itself looks ugly as balls … stuffed all of the buttons in a thing in a random order").
 *
 * The REAL card and box (behaviour, not source text — item 980):
 * - a press on an edge alone changes nothing (the card is held, fixed and re-fitted, only once the pointer moves);
 * - letting go never restarts the entrance (`.entered` keeps `animation: none` once it has played or a resize began);
 * - a foot card (in the column's flow, right-aligned) is kept where it was let go (`aside.moved`), not re-flowed;
 * - ⋯ and Send sit in the box's own line at fit 1 and 0 alike (a resize between them never moves them);
 * - the ⋯ menu is labelled sections in a fixed order: model, show, actions, cache.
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
const AsideCard = (await import("./AsideCard.svelte")).default;
const Composer = (await import("./Composer.svelte")).default;

// happy-dom rejects a cancelled animation's `finished` (the ⋯ menu's hudIn, cut short by unmount); nobody reads it.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const swallow = (e: PromiseRejectionEvent) => e.preventDefault?.();
let mounted: Record<string, unknown>[] = [];
beforeEach(() => {
  app.activeSessionId = "chat-1069";
  app.project = { id: "p", name: "P", root: "/w", exists: true } as never;
  app.connection = { engine: "claude-code" } as never;
  app.asides = [];
  document.body.innerHTML = "";
  window.addEventListener("unhandledrejection", swallow as never);
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  app.connection = null;
  app.asides = [];
  window.removeEventListener("unhandledrejection", swallow as never);
});
async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
}
function rectOf(el: Element, r: { left: number; top: number; width: number; height: number }): void {
  (el as HTMLElement).getBoundingClientRect = () =>
    ({ ...r, x: r.left, y: r.top, right: r.left + r.width, bottom: r.top + r.height, toJSON: () => r }) as DOMRect;
}
function aside() {
  return {
    id: 1,
    uid: "uid-1069",
    quote: null,
    draft: false,
    anchor: null,
    moved: null as { left: number; top: number; width: number; from: string } | null,
    size: null as { width: number; height: number } | null,
    name: "Stuart",
    turns: [{ seq: 1, question: "Why?", partial: "", answer: "Because.", error: null, cancelled: false }],
  };
}
/** The real foot card (no passage), in a 720 px column whose viewport is 800 px tall; drawn at the column's right. */
async function footCard(): Promise<{ card: HTMLElement; a: ReturnType<typeof aside> }> {
  const frame = document.createElement("div");
  const viewport = document.createElement("div");
  document.body.append(viewport, frame);
  rectOf(frame, { left: 0, top: 0, width: 720, height: 2000 });
  rectOf(viewport, { left: 0, top: 0, width: 720, height: 800 });
  app.asides = [aside()] as never;
  mounted.push(
    mount(AsideCard, {
      target: document.body,
      props: { aside: app.asides[0], placement: null, front: true, frameWidth: 720, frame, viewport, footRoom: 800 },
    }),
  );
  await settle();
  const card = document.querySelector(".aside-card") as HTMLElement;
  expect(card).not.toBeNull();
  rectOf(card, { left: 280, top: 500, width: 440, height: 200 });
  return { card, a: app.asides[0] as never };
}
function pointer(el: Element, type: string, x: number, y: number): void {
  el.dispatchEvent(new PointerEvent(type, { clientX: x, clientY: y, button: 0, bubbles: true, cancelable: true, pointerId: 1 }));
}

describe("1069: resizing the small aside", () => {
  it("a press on an edge alone changes nothing — not held, not re-fitted, no size kept", async () => {
    const { card, a } = await footCard();
    const fitBefore = card.querySelector(".composer")!.getAttribute("data-aside-fit");
    const edge = card.querySelector('[data-aside-resize="s"]')!;
    pointer(edge, "pointerdown", 500, 700);
    await settle();
    expect(card.classList.contains("resizing")).toBe(false);
    expect(card.style.position).not.toBe("fixed");
    expect(card.querySelector(".composer")!.getAttribute("data-aside-fit")).toBe(fitBefore);
    pointer(edge, "pointerup", 500, 700);
    await settle();
    expect(a.size ?? null).toBeNull();
    expect(a.moved).toBeNull();
  });

  it("letting go never restarts the entrance, and a foot card stays where it was let go", async () => {
    const { card, a } = await footCard();
    const edge = card.querySelector('[data-aside-resize="e"]')!;
    pointer(edge, "pointerdown", 720, 600);
    pointer(edge, "pointermove", 700, 600);
    await settle();
    expect(card.classList.contains("resizing")).toBe(true);
    expect(card.style.position).toBe("fixed");
    pointer(edge, "pointerup", 700, 600);
    await settle();
    expect(card.classList.contains("resizing")).toBe(false);
    // `.entered` holds `animation: none` (the entrance from opacity 0 was the blink on every release).
    expect(card.classList.contains("entered")).toBe(true);
    expect(a.size).toEqual({ width: 420, height: 200 });
    // Pinned at its left edge (280 in the column), not re-flowed to the column's right.
    expect(a.moved).not.toBeNull();
    expect(a.moved!.left).toBe(280);
    expect(a.moved!.width).toBe(420);
  });

  it("the entrance marks itself played when it ends", async () => {
    const { card } = await footCard();
    expect(card.classList.contains("entered")).toBe(false);
    card.dispatchEvent(new Event("animationend"));
    await settle();
    expect(card.classList.contains("entered")).toBe(true);
  });
});

describe("1069: ⋯ and Send never move between the small sizes; the ⋯ menu is in order", () => {
  const thread = { id: 41, uid: "uid-1069b", quote: null, draft: false, anchor: null, turns: [] } as never;
  async function box(fitRows: 0 | 1 | 2): Promise<HTMLElement> {
    const host = document.createElement("div");
    document.body.append(host);
    app.asides = [thread];
    mounted.push(mount(Composer, { target: host, props: { aside: thread, fitRows } as never }));
    await settle();
    return host;
  }
  it("fit 1 and fit 0 lay ⋯ and Send in the box's own line, the same way", async () => {
    for (const fit of [1, 0] as const) {
      const host = await box(fit);
      const c = host.querySelector(".composer")!;
      expect(c.classList.contains("fit-inline"), `fit ${fit}`).toBe(true);
      const row = c.querySelector(".card > .row")!;
      const order = [...row.querySelectorAll("[data-aside-more], button.fil-send")].map((b) =>
        b.hasAttribute("data-aside-more") ? "more" : "send",
      );
      expect(order, `fit ${fit}`).toEqual(["more", "send"]);
    }
  });
  it("the ⋯ menu: labelled sections, model → show → actions → cache", async () => {
    const host = await box(0);
    host.querySelector<HTMLButtonElement>("[data-aside-more]")!.click();
    await settle();
    const menu = document.querySelector(".more-menu")!;
    expect(menu).toBeTruthy();
    const secs = [...menu.querySelectorAll(":scope > .more-sec")].map((s) => s.getAttribute("aria-label"));
    expect(secs).toEqual(["Model", "Show", "Actions", "Cache"]);
    for (const s of menu.querySelectorAll(":scope > .more-sec")) expect(s.querySelector(".more-k"), "a label").toBeTruthy();
    const model = menu.querySelector(".more-model")!;
    expect(model.querySelectorAll(".pick-btn").length).toBeGreaterThanOrEqual(2);
    expect(model.querySelector('[aria-label="Attach files"]'), "Attach is an action, not a picker").toBeNull();
    const acts = menu.querySelector(".more-act")!;
    expect(acts.querySelector('[aria-label="Attach files"]')).toBeTruthy();
    expect(acts.querySelector("[data-aside-ask-aside]")).toBeTruthy();
    expect(acts.querySelector('[aria-label="Council"]')).toBeTruthy();
    const show = menu.querySelector(".more-show")!;
    expect([...show.querySelectorAll("button.bottom-toggle")].map((b) => b.textContent?.trim())).toEqual(["✦thinking", "⚒tools", "∑format"]);
  });
});
