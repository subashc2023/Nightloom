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
 * Item 1138b (2026-12-04): the close is no longer a Svelte `out:` transition. Svelte reads an outro's parameters when
 * the outro starts, after the parent's `{#if big}` went null, so `from={big.from}` (ReplyMedia) threw inside Svelte's
 * pause and the closed viewer stayed drawn for good (item 1162). Now the viewer is removed at once on every way out,
 * and `pvClose` plays the close on a stand-in copy of it (`playClose`): aria-hidden, inert, no clicks, and removed when
 * its motion ends OR after `PV_CLOSE_GRACE` × its length, whichever is first — closing never waits on an event.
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

/** Item 1138b: the stand-in is gone by this many times its motion's length even if no animation event ever comes. */
export const PV_CLOSE_GRACE = 1.5;

type Frame = Record<string, string>;

function cssFrame(css: string): Frame {
  const f: Frame = {};
  for (const part of css.split(";")) {
    const i = part.indexOf(":");
    if (i <= 0) continue;
    const k = part.slice(0, i).trim().replace(/-([a-z])/g, (_m, c: string) => c.toUpperCase());
    f[k] = part.slice(i + 1).trim();
  }
  return f;
}

/** Every frame names every property (a frame at rest names its rest value), so no engine has to fill one in. */
function filled(frames: Frame[]): Frame[] {
  const rest: Frame = { opacity: "1", transform: "scale(1)" };
  const keys = new Set(frames.flatMap((f) => Object.keys(f)));
  const any = (k: string) => frames.find((f) => k in f)?.[k] ?? rest[k] ?? "";
  return frames.map((f) => {
    const o: Frame = {};
    for (const k of keys) o[k] = f[k] ?? (k === "transformOrigin" ? any(k) : (rest[k] ?? any(k)));
    return o;
  });
}

/**
 * The close's keyframes, from where the open had got to (`t1`: 1 when it had finished, less when closed mid-open)
 * back to 0, eased as the open was in reverse; its length is `PV_OUT_MS` × `t1`. Pure.
 */
export function closeFrames(t1: number, look: PictureLook, origin: { x: number; y: number } | null): { duration: number; layer: Frame[]; stage: Frame[] } {
  const start = Math.max(0, Math.min(1, t1));
  const duration = look === "none" ? 0 : Math.round(PV_OUT_MS * start);
  const n = Math.max(2, Math.ceil(duration / (1000 / 60)));
  const layer: Frame[] = [];
  const stage: Frame[] = [];
  for (let i = 0; i <= n; i++) {
    const t = start * (1 - cubicIn(i / n));
    layer.push(cssFrame(layerFrame(t)));
    stage.push(cssFrame(stageFrame(t, look, origin)));
  }
  return { duration, layer: filled(layer), stage: filled(stage) };
}

const now = () => (typeof performance !== "undefined" ? performance.now() : Date.now());

/**
 * Play the close on a stand-in for the viewer layer `node` (already taken off the page, or about to be): a copy put on
 * <body> that is not the viewer (no `pv-over`, no dialog role, no `data-picture-viewer`), hidden from assistive tech,
 * inert, takes no clicks, and is removed when its motion ends or at `PV_CLOSE_GRACE` × its length — whichever is first.
 * `openedAt` is when the open began, so a viewer closed mid-open closes from where it was. Returns the stand-in, or
 * null when there is nothing to play (reduce motion, no document, a close too short to see).
 */
export function playClose(node: HTMLElement, from: PictureFrom | undefined, openedAt: number, at: number = now()): HTMLElement | null {
  if (typeof document === "undefined") return null;
  const look = pictureLook();
  if (look === "none") return null;
  const t1 = cubicOut(Math.max(0, Math.min(1, (at - openedAt) / PV_IN_MS)));
  if (Math.round(PV_OUT_MS * t1) < 16) return null;
  const ghost = node.cloneNode(true) as HTMLElement;
  ghost.classList.remove("pv-over");
  ghost.classList.add("pv-ghost");
  for (const a of ["role", "aria-modal", "aria-label", "tabindex"]) ghost.removeAttribute(a);
  for (const el of ghost.querySelectorAll("[data-picture-viewer]")) el.removeAttribute("data-picture-viewer");
  ghost.setAttribute("aria-hidden", "true");
  ghost.inert = true;
  ghost.style.pointerEvents = "none";
  ghost.dataset.closing = "";
  document.body.appendChild(ghost);
  const stage = ghost.querySelector<HTMLElement>(".pv-stage");
  const { duration, layer, stage: stageK } = closeFrames(t1, look, stage ? originIn(stage, from) : null);
  let gone = false;
  const end = () => {
    if (gone) return;
    gone = true;
    clearTimeout(timer);
    ghost.remove();
  };
  const timer = setTimeout(end, Math.ceil(duration * PV_CLOSE_GRACE));
  try {
    if (typeof ghost.animate !== "function") throw new Error("no Web Animations");
    const a = ghost.animate(layer, { duration, fill: "forwards" });
    a.finished?.catch(() => {});
    a.onfinish = end;
    stage?.animate(stageK, { duration, fill: "forwards" }).finished?.catch(() => {});
  } catch {
    end();
  }
  return ghost;
}

/**
 * `use:pvClose={{ from }}` on the viewer layer: when the viewer goes (any way: Esc, outside, Close, a parent clearing
 * its state, a second picture), its close plays on a stand-in (`playClose`). The viewer itself is gone at once.
 */
export function pvClose(node: HTMLElement, p: { from?: PictureFrom } = {}) {
  const openedAt = now();
  let from = p?.from;
  return {
    update(next: { from?: PictureFrom } = {}) {
      from = next?.from;
    },
    destroy() {
      playClose(node, from, openedAt);
    },
  };
}
