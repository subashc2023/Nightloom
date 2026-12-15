/**
 * The send motion (nightshift backlog 194, 2026-09-25): a sent message
 * travels from where it was typed into its place in the thread, trailing a
 * thin accent thread — the loom's shuttle carrying the weft across.
 *
 * One module for every composer. The composer calls `launch(channel, el)`
 * at the moment its box clears, naming where the words were; the thread's
 * new bubble carries `use:arrive={{ channel }}`, and when it mounts (or its
 * `active` turns true) it takes the pending launch and flies:
 *
 *   0–340 ms   a ghost of the bubble — a copy with the bubble's computed
 *              look, fixed over the page, so no scroll box clips it — lifts
 *              from the box to the bubble's place. It rises fast and drifts
 *              across later (y eased harder than x), so the path bows; its
 *              tint fills in over the first 45 %: the typed text becomes a
 *              bubble on the way. The thread runs from the launch point to
 *              the ghost's foot, brightest near the ghost, fading out.
 *              A bubble taller than the transcript's view (item 417) flies
 *              as a window one view high onto its foot, clipped at the
 *              view's top, so no copy of it ever reaches the tabs or header.
 *   340–520    the real turn fades in under the ghost (seamless: the ghost
 *              sits exactly over the bubble), then the ghost goes.
 *   340–760    a soft accent ring settles out from the landed bubble.
 *
 * Only transforms and a fixed overlay move; the real node keeps its box
 * throughout (opacity only), so nothing in the transcript shifts. The
 * target is re-measured every frame, so the transcript's own scroll to the
 * foot does not fight it. No launch pending, the target out of view, or
 * `prefers-reduced-motion: reduce` → no flight (the transcript keeps its
 * short rise for a turn with no launch, and nothing when motion is reduced).
 *
 * The whole timeline is `frameAt(ms)`, a pure function, so the harness can
 * hold any instant (`window.__sendMotionHold = ms`) and the tests can read it.
 */

export const FLIGHT_MS = 340;
export const REVEAL_MS = 180;
export const SETTLE_MS = 420;
export const TOTAL_MS = FLIGHT_MS + SETTLE_MS;
/** Item 924: the channel of a message sent while a turn runs — it lands on
 *  its waiting bubble (`MidTurnBubble`), the main chat's and an aside's. */
export const QUEUED_CHANNEL = "queued";
/** A launch not taken within this long is stale (the send failed, or went to the queue). */
export const LAUNCH_TTL_MS = 1500;

export interface Launch {
  channel: string;
  at: number;
  /** Where the words were: the box's rect, inset by its padding. */
  x: number;
  y: number;
  w: number;
  h: number;
}

let pending: Launch | null = null;

function now(): number {
  return typeof performance !== "undefined" ? performance.now() : Date.now();
}

/** Record where a message left from. `el` is the box (or the queue row); null records nothing. */
export function launch(channel: string, el: Element | null | undefined, at: number = now()): void {
  if (!el || typeof getComputedStyle === "undefined") return;
  const r = el.getBoundingClientRect();
  const cs = getComputedStyle(el);
  const pl = parseFloat(cs.paddingLeft) || 0;
  const pt = parseFloat(cs.paddingTop) || 0;
  pending = { channel, at, x: r.left + pl, y: r.top + pt, w: Math.max(0, r.width - 2 * pl), h: r.height };
  // Item 563: a send from the new-chat page also takes its dial along.
  if (channel === "chat") departDial(at);
}

/** A fresh launch is waiting on this channel (not consumed). */
export function hasLaunch(channel: string, at: number = now()): boolean {
  return !!pending && pending.channel === channel && at - pending.at <= LAUNCH_TTL_MS;
}

/** For tests and callers that measured already. */
export function launchAt(l: Launch): void {
  pending = l;
}

/** Take the pending launch if it is this channel's and fresh; it is consumed either way it matches. */
export function takeLaunch(channel: string, at: number = now()): Launch | null {
  const l = pending;
  if (!l || l.channel !== channel) return null;
  pending = null;
  return at - l.at <= LAUNCH_TTL_MS ? l : null;
}

export function reducedMotion(): boolean {
  const w = typeof window !== "undefined" ? (window as unknown as { __sendMotionReduce?: boolean }) : null;
  if (w?.__sendMotionReduce) return true;
  try {
    return typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  } catch {
    return false;
  }
}

// ---- the timeline, pure -----------------------------------------------------

const clamp01 = (t: number) => (t < 0 ? 0 : t > 1 ? 1 : t);
const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
export const easeOutQuart = (t: number) => 1 - Math.pow(1 - clamp01(t), 4);
export const easeOutCubic = (t: number) => 1 - Math.pow(1 - clamp01(t), 3);
const smooth = (a: number, b: number, t: number) => {
  const u = clamp01((t - a) / (b - a));
  return u * u * (3 - 2 * u);
};

export interface Box {
  x: number;
  y: number;
}

export interface Frame {
  /** The ghost's top-left. */
  x: number;
  y: number;
  /** 0..1: how much of the bubble's tint the ghost carries. */
  tint: number;
  ghostOpacity: number;
  /** The accent thread's opacity; 0 = not drawn. */
  thread: number;
  /** The real node's opacity. */
  node: number;
  /** 0..1 progress of the settle ring; null = no ring. */
  ring: number | null;
  /** The ghost is still on the page. */
  ghost: boolean;
  done: boolean;
}

/** The whole motion at `ms` after it starts, from `from` (the box) to `to` (the bubble, now). */
export function frameAt(ms: number, from: Box, to: Box): Frame {
  const t = clamp01(ms / FLIGHT_MS);
  // y leads x: the bubble lifts off the box first, then drifts across — a
  // bowed path rather than a diagonal slide.
  const x = lerp(from.x, to.x, easeOutCubic(t));
  const y = lerp(from.y, to.y, easeOutQuart(t));
  const after = ms - FLIGHT_MS;
  const node = after <= 0 ? 0 : clamp01(after / REVEAL_MS);
  const threadUp = smooth(0, 0.2, t);
  const threadDown = 1 - smooth(0.55, 1.15, ms / FLIGHT_MS);
  return {
    x,
    y,
    tint: smooth(0, 0.45, t),
    ghostOpacity: 0.55 + 0.45 * smooth(0, 0.3, t),
    thread: 0.9 * threadUp * threadDown,
    node,
    ring: after < 0 ? null : after >= SETTLE_MS ? null : after / SETTLE_MS,
    ghost: after < REVEAL_MS,
    done: ms >= TOTAL_MS,
  };
}

// ---- the DOM side -----------------------------------------------------------

const COPIED = [
  "fontFamily",
  "fontSize",
  "fontWeight",
  "fontStyle",
  "lineHeight",
  "letterSpacing",
  "color",
  "paddingTop",
  "paddingRight",
  "paddingBottom",
  "paddingLeft",
  "borderTopLeftRadius",
  "borderTopRightRadius",
  "borderBottomLeftRadius",
  "borderBottomRightRadius",
  "whiteSpace",
  "wordBreak",
  "overflowWrap",
  "textAlign",
] as const;

function ghostOf(bubble: HTMLElement): { el: HTMLElement; bg: string } {
  const cs = getComputedStyle(bubble);
  const el = bubble.cloneNode(true) as HTMLElement;
  el.removeAttribute("id");
  el.querySelectorAll("[id]").forEach((n) => n.removeAttribute("id"));
  el.setAttribute("aria-hidden", "true");
  el.classList.add("send-ghost");
  const s = el.style;
  for (const k of COPIED) s[k] = cs[k];
  s.position = "fixed";
  s.left = "0";
  s.top = "0";
  s.margin = "0";
  s.boxSizing = "border-box";
  s.width = `${bubble.getBoundingClientRect().width}px`;
  s.maxWidth = "none";
  s.border = "1px solid transparent";
  s.pointerEvents = "none";
  s.zIndex = "2147483000";
  s.willChange = "transform, opacity";
  return { el, bg: cs.backgroundColor };
}

/**
 * How much of the ghost's top to cut so none of it shows above the
 * transcript's scroll box (item 417, his bug 2026-10-26): a message taller
 * than the view lands with its top above the view, and the ghost, fixed over
 * the page, drew it over the tabs and the header on the way. Its foot and the
 * part rising from the composer stay whole.
 */
export function topCut(viewTop: number, ghostTop: number): number {
  return Math.max(0, viewTop - ghostTop);
}

/**
 * How much of a tall bubble's head the ghost leaves behind (item 417). A
 * bubble no taller than the view flies whole (0, as before). A taller one
 * flies as a window one view high onto its foot — the part the view shows
 * once it lands, scrolled to the foot — so the flight is one view's travel,
 * not the whole message sweeping past, and the ghost never carries more
 * than a screen of text. The cut head is clipped off the ghost's top.
 */
export function footHide(bubbleH: number, viewH: number): number {
  return viewH > 0 && bubbleH > viewH ? bubbleH - viewH : 0;
}

/**
 * Where the ghost goes for a frame whose visible window's top is `windowY`
 * (the timeline's y): its own top sits `hide` higher, and its clip cuts the
 * hidden head plus anything still above the transcript's top.
 */
export function ghostPlace(windowY: number, hide: number, viewTop: number): { y: number; cut: number } {
  return { y: windowY - hide, cut: hide + topCut(viewTop, windowY) };
}

const SVG = "http://www.w3.org/2000/svg";
let threadSeq = 0;

function threadOf(): { svg: SVGSVGElement; path: SVGPathElement; grad: SVGLinearGradientElement } {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("aria-hidden", "true");
  svg.style.cssText = "position:fixed;left:0;top:0;width:100vw;height:100vh;pointer-events:none;z-index:2147482999;overflow:visible";
  const id = `send-thread-${++threadSeq}`;
  const defs = document.createElementNS(SVG, "defs");
  const grad = document.createElementNS(SVG, "linearGradient");
  grad.setAttribute("id", id);
  grad.setAttribute("gradientUnits", "userSpaceOnUse");
  for (const [off, op] of [
    ["0", "0"],
    ["0.55", "0.35"],
    ["1", "1"],
  ]) {
    const stop = document.createElementNS(SVG, "stop");
    stop.setAttribute("offset", off);
    stop.setAttribute("stop-color", "var(--motion-ink, var(--accent, #e0a458))");
    stop.style.stopColor = "var(--motion-ink, var(--accent, #e0a458))";
    stop.setAttribute("stop-opacity", op);
    grad.appendChild(stop);
  }
  defs.appendChild(grad);
  svg.appendChild(defs);
  const path = document.createElementNS(SVG, "path");
  path.setAttribute("fill", "none");
  path.setAttribute("stroke", `url(#${id})`);
  path.setAttribute("stroke-width", "1.5");
  path.setAttribute("stroke-linecap", "round");
  svg.appendChild(path);
  return { svg, path, grad };
}

/** The nearest scrolling ancestor's visible rect, or the window's. */
function viewOf(el: HTMLElement): { top: number; bottom: number } {
  let p = el.parentElement;
  while (p) {
    const oy = getComputedStyle(p).overflowY;
    if (oy === "auto" || oy === "scroll") {
      const r = p.getBoundingClientRect();
      return { top: Math.max(0, r.top), bottom: Math.min(innerHeight, r.bottom) };
    }
    p = p.parentElement;
  }
  return { top: 0, bottom: innerHeight };
}

/**
 * Fly `bubble` (inside `node`) in from `l`. Returns a cancel that puts
 * everything back at once. `hold` freezes the motion at that many ms (the
 * harness's still frames); held frames are never cleaned up.
 */
export function fly(node: HTMLElement, bubble: HTMLElement, l: Launch, hold: number | null = null, elapsed = 0): () => void {
  const first = bubble.getBoundingClientRect();
  const view = viewOf(node);
  if (first.bottom < view.top || first.top > view.bottom || first.width === 0) return () => {};
  const viewH = view.bottom - view.top;
  const tall = footHide(first.height, viewH) > 0;
  const { el: ghost, bg } = ghostOf(bubble);
  const { svg, path, grad } = threadOf();
  const from: Box = { x: l.x - (parseFloat(ghost.style.paddingLeft) || 0), y: l.y - (parseFloat(ghost.style.paddingTop) || 0) };
  // The thread is tied where the words were: the box's first line, left.
  const ax = l.x + 6;
  const ay = l.y + 8;
  node.style.opacity = "0";
  document.body.appendChild(svg);
  document.body.appendChild(ghost);
  let raf = 0;
  let over = false;
  // Item 1286: a flight handed on from a waiting bubble the turn took mid-flight goes on where it was.
  const start = now() - Math.max(0, elapsed);
  const cleanup = () => {
    if (over) return;
    over = true;
    cancelAnimationFrame(raf);
    ghost.remove();
    svg.remove();
    node.style.opacity = "";
    bubble.style.boxShadow = "";
  };
  const paint = (ms: number) => {
    const to = bubble.getBoundingClientRect();
    // Aim inside the scroll box: if the thread scrolls the bubble past its
    // edge mid-flight (a fast reply pushing it up), the ghost lands at the
    // edge rather than flying off the top of the window (walk, chat A).
    // Only a bubble wholly outside is clamped — a visible one is always
    // landed on exactly (an aside's scroll box can start below its question).
    const ty = to.bottom < view.top ? view.top : to.top > view.bottom ? Math.max(view.top, view.bottom - to.height) : to.top;
    // A bubble taller than the view flies as its foot (item 417): the
    // timeline moves the visible window, aimed where the foot lands.
    const hide = tall ? footHide(to.height, viewH) : 0;
    const f = frameAt(ms, from, { x: to.left, y: ty + hide });
    const g = ghostPlace(f.y, hide, view.top);
    // Follow the bubble's width: an aside card grows in as the ghost flies,
    // and a width fixed at the start wrapped the ghost's words onto a
    // second line that snapped back on landing (194 fix pass).
    if (to.width > 0) ghost.style.width = `${to.width}px`;
    ghost.style.transform = `translate3d(${f.x}px, ${g.y}px, 0)`;
    ghost.style.clipPath = g.cut > 0 ? `inset(${g.cut}px 0 0 0)` : "";
    ghost.style.opacity = String(f.ghostOpacity);
    ghost.style.backgroundColor = `color-mix(in srgb, ${bg} ${Math.round(f.tint * 100)}%, transparent)`;
    ghost.style.display = f.ghost ? "" : "none";
    node.style.opacity = f.node >= 1 ? "" : String(f.node);
    if (f.thread > 0.01) {
      const gh = ghost.offsetHeight;
      const bx = f.x + Math.min(ghost.offsetWidth / 2, 40);
      const by = g.y + gh;
      // Leaves the box straight up, then bends toward the ghost's foot.
      path.setAttribute("d", `M ${ax} ${ay} C ${ax} ${lerp(ay, by, 0.6)}, ${bx} ${lerp(ay, by, 0.5)}, ${bx} ${by}`);
      grad.setAttribute("x1", String(ax));
      grad.setAttribute("y1", String(ay));
      grad.setAttribute("x2", String(bx));
      grad.setAttribute("y2", String(by));
      path.style.opacity = String(f.thread);
      svg.style.display = "";
    } else svg.style.display = "none";
    bubble.style.boxShadow =
      f.ring === null
        ? ""
        : `0 0 0 ${(1 + 9 * easeOutCubic(f.ring)).toFixed(2)}px color-mix(in srgb, var(--motion-ink, var(--accent, #e0a458)) ${Math.round(38 * (1 - f.ring))}%, transparent)`;
    return f.done;
  };
  if (hold !== null) {
    paint(hold);
    return cleanup;
  }
  const tick = () => {
    if (over) return;
    if (paint(now() - start)) cleanup();
    else raf = requestAnimationFrame(tick);
  };
  tick();
  return cleanup;
}

/** The transcript's rise for a turn that arrives with no launch (backlog 095's motion). */
export function rise(node: HTMLElement): void {
  if (reducedMotion() || typeof node.animate !== "function") return;
  node.animate(
    [
      { opacity: 0, transform: "translateY(6px)" },
      { opacity: 1, transform: "none" },
    ],
    { duration: 180, easing: "ease-out", fill: "backwards" },
  );
}

export interface ArriveParams {
  channel: string;
  /** False until this node is the one just sent (the transcript's index floor); default true. */
  active?: boolean;
  /** The bubble inside the node, by selector; default the node itself. */
  bubble?: string;
  /** With no launch pending, rise gently instead of standing still. */
  riseWithout?: boolean;
  /**
   * Item 1286: the words of a waiting bubble (his message sent mid-reply) that the turn may take before its
   * flight lands — a reply only waiting on a background step reads it at once. Leaving mid-flight, it hands
   * the flight on (`takeHandOff`) to the delivered bubble with these words, which flies the rest of the way.
   */
  handOff?: string;
}

/** Item 1286: how long a handed-on flight waits for its delivered bubble. */
export const HANDOFF_TTL_MS = 1000;

interface HandOff {
  text: string;
  launch: Launch;
  /** When the flight started (ms, `now()`); null = it had not started yet. */
  start: number | null;
  left: number;
}
// Item 1286b (review nit): ~~one slot (`let handed: HandOff | null`)~~ — two messages taken mid-flight within one
// flight overwrote each other's hand-off; each has its own now, matched by its words.
let handed: HandOff[] = [];
/** Item 1286b (review nit): words he cancelled or took back to edit mid-flight, and when — their bubble left
 *  without being delivered, so its flight is never handed on (a delivered bubble with the same words a moment
 *  later would replay it from the old box spot). */
let forgone: { text: string; at: number }[] = [];
const normText = (t: string) => t.replace(/\s+/g, " ").trim();
const fresh = (at: number) => <T extends { left?: number; at?: number }>(x: T) => at - (x.left ?? x.at ?? 0) <= HANDOFF_TTL_MS;

/** Item 1286: a waiting bubble left with its flight not landed — hand the flight on. */
export function noteHandOff(text: string, l: Launch, start: number | null, at: number = now()): void {
  const t = normText(text);
  if (!t) return;
  if (start !== null && at - start >= FLIGHT_MS) return;
  forgone = forgone.filter(fresh(at));
  const k = forgone.findIndex((f) => f.text === t);
  if (k >= 0) {
    forgone.splice(k, 1);
    return;
  }
  handed = handed.filter(fresh(at));
  handed.push({ text: t, launch: l, start, left: at });
}

/** Item 1286b: his Cancel or Edit on a waiting bubble — its flight, if it leaves mid-way, is not handed on. */
export function forgoHandOff(text: string, at: number = now()): void {
  const t = normText(text);
  if (!t) return;
  const k = handed.findIndex((h) => h.text === t);
  if (k >= 0) handed.splice(k, 1);
  else forgone.push({ text: t, at });
}

/**
 * Item 1286: the delivered bubble with these words takes the handed-on flight, once: where it left from and
 * how far along it is (0 if it had not started). Null when none is fresh, the words differ, or it would have
 * landed by now (the waiting bubble was seen landed; its brighten is the motion then).
 */
export function takeHandOff(text: string, at: number = now()): { launch: Launch; elapsed: number } | null {
  handed = handed.filter(fresh(at));
  forgone = forgone.filter(fresh(at));
  const k = handed.findIndex((h) => h.text === normText(text));
  if (k < 0) return null;
  const [h] = handed.splice(k, 1);
  const elapsed = h.start === null ? 0 : at - h.start;
  return elapsed >= FLIGHT_MS ? null : { launch: h.launch, elapsed };
}

/**
 * A Svelte action on the thread's new bubble. Fires at most once per node.
 *
 * The flight starts one frame after the bubble mounts, not at the mount
 * (194 fix pass, 2026-09-25). At the mount the thread has not yet scrolled
 * to its foot — the transcript does that after Svelte's `tick()` — so the
 * new bubble sits just below the view, `fly` read it as out of view, and a
 * plain chat got no flight at all: the walk saw the message "already in
 * place" (app-walk-2026-09-25 part 2). By the next frame the follow-the-
 * bottom scroll has run, and the rect is where the bubble will be seen.
 * The node is hidden for that one frame so it does not flash in place.
 */
export function arrive(node: HTMLElement, params: ArriveParams) {
  let fired = false;
  let cancel: (() => void) | null = null;
  let raf = 0;
  let cur = params;
  /** Item 1286: the flight taken (and when it started), for a hand-off if the node leaves mid-flight. */
  let took: Launch | null = null;
  let flewAt: number | null = null;
  const check = (p: ArriveParams) => {
    cur = p;
    if (fired || p.active === false) return;
    fired = true;
    const l = takeLaunch(p.channel);
    if (reducedMotion()) return;
    if (!l) {
      if (p.riseWithout) rise(node);
      return;
    }
    const bubble = (p.bubble ? node.querySelector<HTMLElement>(p.bubble) : null) ?? node;
    const w = window as unknown as { __sendMotionHold?: number };
    if (typeof w.__sendMotionHold === "number") {
      cancel = fly(node, bubble, l, w.__sendMotionHold);
      return;
    }
    node.style.opacity = "0";
    took = l;
    const go = () => {
      raf = 0;
      node.style.opacity = "";
      flewAt = now();
      cancel = fly(node, bubble, l);
    };
    if (typeof requestAnimationFrame === "function") raf = requestAnimationFrame(go);
    else go();
  };
  check(params);
  return {
    update: (p: ArriveParams) => check(p),
    destroy: () => {
      if (raf) cancelAnimationFrame(raf);
      raf = 0;
      node.style.opacity = "";
      cancel?.();
      if (took && cur.handOff) noteHandOff(cur.handOff, took, flewAt);
    },
  };
}

// ---- the dial's move (item 563, Filament IV stage 4) ----------------------

/**
 * The first send from the new-chat page (521 report §2, Motion: "the dial
 * shrinks from 330 px to 104 px and moves to the right column over about
 * 400 ms … one transform on one element"). The page registers its dial with
 * `use:departs`; a `launch("chat")` while one is registered copies it — a
 * fixed ghost at the dial's place, so the page unmounting under it does not
 * matter — and waits for two things: the page's dial to leave the document
 * (the send landed: the page gives way to the transcript), and the right
 * column's dial to appear (`[data-dial-dock]`, else the column's `.dial-at
 * .dial`). Then the ghost flies onto it, scaling, and cross-fades into it.
 *
 * The page's dial still there after `LAUNCH_TTL_MS` (the send failed, or
 * went to the queue) → the ghost is dropped unseen. No column (a narrow
 * window, the aside panel, Classic) → the ghost shrinks a little where it
 * is and fades. Reduced motion → nothing; the column's dial is simply there.
 * The right column slides in from the right on the same timeline (item
 * 563's leftover: transform and opacity on `[data-rail-col]`, cleared at the
 * end), and the flight aims at where the column's dial will be once the slide
 * is done, so the ghost lands on it.
 * The timeline is `dialFrameAt(ms)`, pure; `window.__dialMotionHold = ms`
 * holds an instant for the harness.
 */
export const DIAL_MS = 400;
/** When the ghost starts handing over to the column's own dial (share of DIAL_MS). */
export const DIAL_FADE_FROM = 0.7;

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface DialFrame {
  /** The ghost's translation from where it started, px, and its scale. */
  dx: number;
  dy: number;
  scale: number;
  ghost: number;
  /** The column's dial's opacity; null when there is no target. */
  target: number | null;
  /**
   * Item 563 (521 §2 Motion, "while the column slides in"): how much of the
   * right column's width it still sits to the right of its place, 1 → 0 on
   * the dial's own easing (one timeline), and its opacity. 0 / 1 with no target.
   */
  slide: number;
  colOpacity: number;
  done: boolean;
}

/** The dial's move at `ms`: centre to centre, scaled to the target's width. */
export function dialFrameAt(ms: number, from: Rect, to: Rect | null): DialFrame {
  const t = clamp01(ms / DIAL_MS);
  const e = easeOutCubic(t);
  const fade = smooth(DIAL_FADE_FROM, 1, t);
  if (!to) {
    return { dx: 0, dy: 0, scale: lerp(1, 0.86, e), ghost: 1 - smooth(0.2, 1, t), target: null, slide: 0, colOpacity: 1, done: t >= 1 };
  }
  const fcx = from.x + from.w / 2;
  const fcy = from.y + from.h / 2;
  const tcx = to.x + to.w / 2;
  const tcy = to.y + to.h / 2;
  const s = from.w > 0 ? to.w / from.w : 1;
  return {
    dx: lerp(0, tcx - fcx, e),
    // y leads, as the bubble's flight does: the path bows.
    dy: lerp(0, tcy - fcy, easeOutQuart(t)),
    scale: lerp(1, s, e),
    ghost: 1 - fade,
    target: fade,
    slide: 1 - e,
    colOpacity: lerp(0.35, 1, smooth(0, 0.6, t)),
    done: t >= 1,
  };
}

let departing: HTMLElement | null = null;

/** The new-chat page's dial: the element a first send carries to the column. */
export function departs(node: HTMLElement) {
  departing = node;
  return {
    destroy: () => {
      if (departing === node) departing = null;
    },
  };
}

function rectOf(el: Element): Rect {
  const r = el.getBoundingClientRect();
  return { x: r.left, y: r.top, w: r.width, h: r.height };
}

function dockOf(): HTMLElement | null {
  if (typeof document === "undefined") return null;
  const el =
    document.querySelector<HTMLElement>("[data-dial-dock] .dial") ??
    document.querySelector<HTMLElement>("[data-dial-dock]") ??
    document.querySelector<HTMLElement>(".dial-at .dial");
  if (!el) return null;
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.height > 0 ? el : null;
}

let dialCancel: (() => void) | null = null;

function departDial(at: number): void {
  const src = departing;
  if (!src || !src.isConnected || typeof document === "undefined" || reducedMotion()) return;
  dialCancel?.();
  const from = rectOf(src);
  if (from.w <= 0 || from.h <= 0) return;
  const ghost = src.cloneNode(true) as HTMLElement;
  // A cloned canvas is blank: copy the motion layer's pixels (item 581's DialMotion) so the ghost carries them.
  const srcCanvases = src.querySelectorAll("canvas");
  ghost.querySelectorAll("canvas").forEach((c, i) => {
    const from = srcCanvases[i];
    if (!from || !from.width) return;
    c.width = from.width;
    c.height = from.height;
    try {
      c.getContext("2d")?.drawImage(from, 0, 0);
    } catch {
      /* a tainted or lost context: the ghost flies without that layer */
    }
  });
  ghost.setAttribute("aria-hidden", "true");
  ghost.removeAttribute("role");
  Object.assign(ghost.style, {
    position: "fixed",
    left: `${from.x}px`,
    top: `${from.y}px`,
    width: `${from.w}px`,
    height: `${from.h}px`,
    margin: "0",
    zIndex: "60",
    pointerEvents: "none",
    transformOrigin: "50% 50%",
    visibility: "hidden",
  });
  document.body.appendChild(ghost);

  let raf = 0;
  let target: HTMLElement | null = null;
  /** Item 563: the right column, slid in on the dial's timeline; `slid` is the offset painted last, px. */
  let col: HTMLElement | null = null;
  let slid = 0;
  let started = -1;
  const w = window as unknown as { __dialMotionHold?: number };
  const end = () => {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
    ghost.remove();
    if (target) target.style.opacity = "";
    if (col) {
      col.style.transform = "";
      col.style.opacity = "";
    }
    if (dialCancel === end) dialCancel = null;
  };
  dialCancel = end;
  const paint = (f: DialFrame) => {
    ghost.style.visibility = "visible";
    ghost.style.transform = `translate(${f.dx}px, ${f.dy}px) scale(${f.scale})`;
    ghost.style.opacity = String(f.ghost);
    if (target && f.target != null) target.style.opacity = String(f.target);
    if (col) {
      slid = f.slide * col.offsetWidth;
      col.style.transform = slid > 0.01 ? `translateX(${slid}px)` : "";
      col.style.opacity = f.colOpacity < 1 ? String(f.colOpacity) : "";
    }
  };
  const step = (ts: number) => {
    raf = 0;
    const t = now();
    if (started < 0) {
      // Waiting: the page must give way (the send landed) before anything moves.
      if (src.isConnected) {
        if (t - at > LAUNCH_TTL_MS) return end();
        raf = requestAnimationFrame(step);
        return;
      }
      target = dockOf();
      // The column mounts with the transcript, in the same flush; one more
      // frame's grace for its layout.
      if (!target && t - at < 120) {
        raf = requestAnimationFrame(step);
        return;
      }
      col = target?.closest<HTMLElement>("[data-rail-col]") ?? null;
      started = ts;
    }
    const hold = typeof w.__dialMotionHold === "number" ? w.__dialMotionHold : null;
    const ms = hold ?? ts - started;
    // The target is re-measured every frame: the column may still be settling.
    // Item 563: less the slide painted last frame, so the flight lands where the
    // column's dial will be when the slide ends (a transform moves no layout).
    let to = target ? rectOf(target) : null;
    if (to && slid) to = { ...to, x: to.x - slid };
    const f = dialFrameAt(ms, from, to);
    paint(f);
    if (hold != null) return; // held for the harness; left on the page
    if (f.done) return end();
    raf = requestAnimationFrame(step);
  };
  raf = requestAnimationFrame(step);
}
