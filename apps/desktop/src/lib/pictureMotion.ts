/**
 * Item 1138 (his words, 2026-12-03: "short animation for clicking into and out of an image / like svg normal image
 * all of that / jus like something small so it isnt abrupt"): the one picture viewer (`PictureViewer`, item 885;
 * every picture since 1133) opens and closes with a short motion instead of a cut.
 *
 *   open   200 ms — the dark layer fades in; the picture grows from 88 % to its size and fades in, out of the
 *          spot that was clicked (the thumbnail, the drawn diagram, the web picture), so it reads as that picture
 *          coming forward
 *   close  140 ms — the reverse, quicker, back toward that spot; the layer takes no clicks while it goes
 *
 * Jarvis draws both. Classic (`data-layout="classic"`) gets the fade alone, no growth. Reduce motion: none.
 * Pure frames (`layerFrame`, `stageFrame`) for the tests; Svelte transitions (`pvLayer`, `pvStage`) for the viewer.
 */
import { cubicIn, cubicOut } from "svelte/easing";
import { reducedMotion } from "./sendMotion";

export const PV_IN_MS = 200;
export const PV_OUT_MS = 140;
/** The picture's size at the start of its growth (and the end of its shrink). */
export const PV_FROM_SCALE = 0.88;

export type PictureLook = "jarvis" | "classic" | "none";

export function pictureLook(root: Element | null = typeof document !== "undefined" ? document.documentElement : null): PictureLook {
  if (reducedMotion()) return "none";
  return root?.getAttribute("data-layout") === "classic" ? "classic" : "jarvis";
}

/** Where the picture came from, as a viewport rectangle (the clicked thumbnail's). */
export interface PictureFrom {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** A clicked element's rectangle, for `from`. */
export function fromOf(el: Element | null | undefined): PictureFrom | undefined {
  if (!el) return undefined;
  const r = el.getBoundingClientRect();
  if (!(r.width > 0 && r.height > 0)) return undefined;
  return { left: r.left, top: r.top, width: r.width, height: r.height };
}

/** The layer at `t` (0 gone, 1 shown). At rest, nothing: the layer's own rules. Pure. */
export function layerFrame(t: number): string {
  return t >= 1 ? "" : `opacity:${t.toFixed(3)};`;
}

/** The stage at `t`: grown from `PV_FROM_SCALE` (Jarvis) and faded in. `origin` is the clicked spot in the
 *  stage's own coordinates, or its centre when not known. Pure. */
export function stageFrame(t: number, look: PictureLook, origin: { x: number; y: number } | null): string {
  if (t >= 1) return "";
  const o = `opacity:${Math.min(1, t * 1.25).toFixed(3)};`;
  if (look !== "jarvis") return o;
  const s = PV_FROM_SCALE + (1 - PV_FROM_SCALE) * t;
  const at = origin ? `transform-origin:${origin.x.toFixed(1)}px ${origin.y.toFixed(1)}px;` : "";
  return `${o}${at}transform:scale(${s.toFixed(4)});`;
}

/** `from`'s centre in `node`'s own coordinates; null when there is none. */
export function originIn(node: Element, from: PictureFrom | undefined): { x: number; y: number } | null {
  if (!from) return null;
  const r = node.getBoundingClientRect();
  return { x: from.left + from.width / 2 - r.left, y: from.top + from.height / 2 - r.top };
}

interface Motion {
  duration: number;
  easing: (t: number) => number;
  css: (t: number) => string;
}

/** The dark layer's transition: in, and out (where it also stops taking clicks). */
export function pvLayer(node: HTMLElement, _p: unknown, opts: { direction: "in" | "out" | "both" }): Motion {
  const look = pictureLook();
  const out = opts.direction === "out";
  if (out) {
    // A closing layer takes no clicks and is not the open viewer (`data-closing`).
    node.style.pointerEvents = "none";
    node.dataset.closing = "";
  }
  return { duration: look === "none" ? 0 : out ? PV_OUT_MS : PV_IN_MS, easing: out ? cubicIn : cubicOut, css: layerFrame };
}

/** The stage's transition: grows out of (and back into) the clicked spot. */
export function pvStage(node: HTMLElement, p: { from?: PictureFrom }, opts: { direction: "in" | "out" | "both" }): Motion {
  const look = pictureLook();
  const out = opts.direction === "out";
  const origin = originIn(node, p?.from);
  return { duration: look === "none" ? 0 : out ? PV_OUT_MS : PV_IN_MS, easing: out ? cubicIn : cubicOut, css: (t) => stageFrame(t, look, origin) };
}
