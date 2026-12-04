// @vitest-environment happy-dom
/*
 * Item 1138b (his words, 2026-12-04: "Is it part of the plan to fix the close animation instead of jus removing it"):
 * the viewer's close motion is back, and closing never waits on it. 1138's `out:` transitions broke closing (item
 * 1162): Svelte read the outro's `from={big.from}` after `big` went null, threw inside its pause, and the closed viewer
 * stayed drawn. Now every way out removes the viewer at once and the close plays on a stand-in (`.pv-ghost`) that is
 * inert, takes no clicks, and is gone within `PV_CLOSE_GRACE` × the motion even when no animation event ever comes —
 * which is what every test here runs under (`animate()` returns an animation that never finishes).
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import { closePicture, openPicture, pictureOpen } from "./pictureOpen";
import { PV_CLOSE_GRACE, PV_FROM_SCALE, PV_IN_MS, PV_OUT_MS, closeFrames } from "./pictureMotion";
import Host from "./__fixtures__/PictureHost1138b.svelte";

const SRC = "data:image/png;base64,AAAA";
const FROM = { left: 10, top: 20, width: 100, height: 60 };
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const GRACE = Math.ceil(PV_OUT_MS * PV_CLOSE_GRACE);

// No animation event ever arrives: no `onfinish`, `finished` never settles (jsdom/happy-dom-like, and the case that broke).
const realAnimate = Element.prototype.animate;
let played: { el: Element; frames: Keyframe[] }[] = [];
beforeEach(() => {
  played = [];
  Element.prototype.animate = function (this: Element, frames: Keyframe[] | PropertyIndexedKeyframes | null) {
    played.push({ el: this, frames: (frames ?? []) as Keyframe[] });
    return { onfinish: null, finished: new Promise(() => {}), cancel() {}, playState: "running", effect: null, currentTime: 0 } as unknown as Animation;
  };
});
let host: (ReturnType<typeof mount> & { open(): void; isOpen(): boolean }) | null = null;
afterEach(() => {
  Element.prototype.animate = realAnimate;
  closePicture();
  if (host) unmount(host);
  host = null;
  flushSync();
  for (const n of document.querySelectorAll(".pv-ghost, .pv-over")) n.remove();
  delete (window as unknown as { __sendMotionReduce?: boolean }).__sendMotionReduce;
});

const viewer = () => document.querySelector<HTMLElement>(".pv-over");
const ghost = () => document.querySelector<HTMLElement>(".pv-ghost");
const click = (el: Element, at?: { x: number; y: number }) => {
  el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, clientX: at?.x ?? 0, clientY: at?.y ?? 0 }));
  flushSync();
};
const button = (name: string) => Array.from(viewer()!.querySelectorAll("button")).find((b) => b.textContent === name)!;

type Way = [string, () => void];
const WAYS: Way[] = [
  ["Escape", () => (window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })), flushSync())],
  ["a click on the dark layer", () => click(viewer()!)],
  ["Close", () => click(button("Close"))],
  // zoomable's `onoutside`: a click on the stage off the picture (happy-dom lays the picture out at 0×0).
  ["a click on the stage beside the picture", () => click(viewer()!.querySelector(".pv-stage")!, { x: 500, y: 400 })],
];

async function closesWithMotion(open: () => void, isOpen: () => boolean, close: () => void): Promise<void> {
  open();
  flushSync();
  expect(viewer()).toBeTruthy();
  await wait(PV_IN_MS + 20); // the open has played
  close();
  // The viewer is gone at once — nothing waits on the motion.
  expect(viewer()).toBeNull();
  expect(isOpen()).toBe(false);
  // The close plays on a stand-in that is not the viewer and takes nothing.
  const g = ghost()!;
  expect(g).toBeTruthy();
  expect(g.getAttribute("aria-hidden")).toBe("true");
  expect(g.inert).toBe(true);
  expect(g.style.pointerEvents).toBe("none");
  expect(g.getAttribute("role")).toBeNull();
  expect(g.querySelector("[data-picture-viewer]")).toBeNull();
  const onGhost = played.filter((p) => p.el === g || p.el.parentElement === g);
  expect(onGhost.length).toBe(2); // the layer fades, the picture shrinks back toward where it came from
  const stage = onGhost.find((p) => p.el !== g)!.frames;
  expect(stage[0]).toMatchObject({ opacity: "1", transform: "scale(1)" }); // at rest
  expect(stage[stage.length - 1]).toMatchObject({ opacity: "0.000", transform: `scale(${PV_FROM_SCALE.toFixed(4)})` });
  // …and is gone by PV_CLOSE_GRACE × the motion though no animation event came.
  await wait(GRACE + 30);
  expect(ghost()).toBeNull();
  expect(document.querySelectorAll(".pv-over, .pv-ghost").length).toBe(0);
}

describe("1138b: every way out closes at once and plays the close on a stand-in, with no animation events", () => {
  for (const [name, close] of WAYS) {
    it(`shared viewer (drawn SVG/Mermaid, web pictures, use:viewable thumbnails): ${name}`, async () => {
      await closesWithMotion(() => openPicture({ src: SRC, label: "one", from: FROM }), pictureOpen, close);
    });
    it(`a parent that clears its state in {#if} (reply picture strip, the 1162 break): ${name}`, async () => {
      host = mount(Host, { target: document.body, props: { src: SRC, from: FROM } }) as typeof host;
      await closesWithMotion(() => host!.open(), () => host!.isOpen(), close);
    });
  }

  it("the parent's own close ('Open as a tab' clears its state) and closePicture() (a second picture, close all)", async () => {
    host = mount(Host, { target: document.body, props: { src: SRC, from: FROM } }) as typeof host;
    await closesWithMotion(() => host!.open(), () => host!.isOpen(), () => click(button("Open as a tab")));
    await closesWithMotion(() => openPicture({ src: SRC, from: FROM }), pictureOpen, () => (closePicture(), flushSync()));
    // A second picture replaces the first: one viewer open, the first one's close on a stand-in.
    openPicture({ src: SRC });
    flushSync();
    await wait(PV_IN_MS + 20);
    openPicture({ src: "data:image/png;base64,BBBB" });
    flushSync();
    expect(document.querySelectorAll(".pv-over").length).toBe(1);
    expect(document.querySelectorAll(".pv-ghost").length).toBe(1);
    await wait(GRACE + 30);
    expect(document.querySelectorAll(".pv-ghost").length).toBe(0);
    expect(document.querySelectorAll(".pv-over").length).toBe(1);
  });

  it("closed mid-open: gone at once, the close starts from where the open was and is shorter", async () => {
    openPicture({ src: SRC, from: FROM });
    flushSync();
    await wait(PV_IN_MS / 4);
    closePicture();
    flushSync();
    expect(viewer()).toBeNull();
    const g = ghost();
    if (g) {
      const layer = played.find((p) => p.el === g)!.frames;
      expect(Number(layer[0].opacity)).toBeLessThan(1);
    }
    await wait(GRACE + 30);
    expect(ghost()).toBeNull();
  });

  it("reduce motion: closes at once with no stand-in", async () => {
    (window as unknown as { __sendMotionReduce?: boolean }).__sendMotionReduce = true;
    openPicture({ src: SRC, from: FROM });
    flushSync();
    await wait(PV_IN_MS + 20);
    closePicture();
    flushSync();
    expect(viewer()).toBeNull();
    expect(ghost()).toBeNull();
  });
});

describe("1138b: the close's frames", () => {
  it("full close: 140 ms, layer 1 → 0, picture back to 88 % toward the clicked spot; every frame names every property", () => {
    const f = closeFrames(1, "jarvis", { x: 60, y: 50 });
    expect(f.duration).toBe(PV_OUT_MS);
    expect(f.layer[0].opacity).toBe("1");
    expect(f.layer[f.layer.length - 1].opacity).toBe("0.000");
    expect(f.stage[f.stage.length - 1].transform).toBe(`scale(${PV_FROM_SCALE.toFixed(4)})`);
    expect(f.stage.every((s) => s.transformOrigin === "60.0px 50.0px")).toBe(true);
    const keys = JSON.stringify(Object.keys(f.stage[0]).sort());
    expect(f.stage.every((s) => JSON.stringify(Object.keys(s).sort()) === keys)).toBe(true);
  });
  it("closed half-way into the open: half as long, from half-way; Classic fades only; reduce motion: nothing", () => {
    const half = closeFrames(0.5, "jarvis", null);
    expect(half.duration).toBe(PV_OUT_MS / 2);
    expect(half.layer[0].opacity).toBe("0.500");
    expect(closeFrames(1, "classic", null).stage.some((s) => "transform" in s)).toBe(false);
    expect(closeFrames(1, "none", null).duration).toBe(0);
  });
});
