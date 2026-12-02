// Items 1034 + 1036 (2026-11-28): the sidebar row's marks as one Jarvis set (his pick C, blocker 2373) and the
// thread groups' Rail look (blocker 2374). Pure, for the suite; the components are `UnreadDot.svelte`,
// `FuelLine.svelte` and the thread markup in Sidebar.svelte / SidebarClassic.svelte.
//
// Option C: an amber dot only while a reply is unread (blocker 2372: unread did not exist before; "last opened"
// is the transcript's `opened` mark, item 771's store), and one 30 × 2 px fuel line that replaces the context bar
// (534) and the cache ring (1022): its length is how full (a tick at the hand-off line, orange past it), its colour
// the cache (lit amber while warm, dimming as it drains; grey once cold; blue only while running).
import { slide } from "svelte/transition";
import { cubicOut } from "svelte/easing";
import { reducedMotion } from "../sendMotion";
import type { DotFace } from "../cacheDot";

function ms(iso: string | null | undefined): number {
  if (!iso) return 0;
  const t = Date.parse(iso);
  return Number.isNaN(t) ? 0 : t;
}

/**
 * Unread: a reply landed after he last had the chat in front of him (`opened`, epoch ms), and after the marks
 * began (`since`, so the chats replied to before the store existed are not all lit at once). The chat in front
 * of him, and a chat whose turn runs, are never unread; opening the chat clears it.
 */
export function isUnread(
  lastReply: string | null | undefined,
  opened: number | null | undefined,
  since: number,
  inFront: boolean,
  running = false,
): boolean {
  if (inFront || running) return false;
  const r = ms(lastReply);
  return r > 0 && r > since && r > (opened ?? 0);
}

/** The dot's hover, two short lines, numbers first. */
export function unreadTip(lastReply: string | null | undefined): string {
  const r = ms(lastReply);
  const at = r ? new Date(r).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" }) : "";
  return `${at ? `${at} · ` : ""}new reply\nOpen the chat to clear it`;
}

/** Where on the line the hand-off tick sits when it can: 60% (the mock's 300k of a 500k span). */
const TICK_AT = 0.6;
/** The stub a row with no reading still draws, so its cache colour shows. */
const STUB = 4;

export type FuelState = "live" | "warm" | "cold";

export interface FuelLook {
  state: FuelState;
  /** The fill's colour (a CSS value). */
  color: string;
  /** Lit: a soft glow (warm, kept or running). */
  lit: boolean;
  /** The fill up to the tick, % of the line. */
  base: number;
  /** The part past the tick, % of the line (orange). */
  over: number;
  /** Where the tick sits, % of the line; null when the chat is never handed off or has no reading. */
  tick: number | null;
}

/**
 * The fuel line for a row. `fill` and `mark` are shares of the window (0..1; `mark` ≥ 1 for a chat never handed
 * off); `fill` null when there is no reading. The line spans the window up to `mark / 0.6`, so the tick sits at 60%
 * with room to see "past" (the window's end when the mark is late). `face`/`share`: the cache dot's
 * (`cacheDot.ts`), null with no cache yet.
 */
export function fuelLook(
  fill: number | null,
  mark: number,
  face: DotFace | null,
  share: number,
  live: boolean,
): FuelLook {
  const state: FuelState = live ? "live" : face === "kept" || face === "warm" ? "warm" : "cold";
  const s = Math.max(0, Math.min(1, face === "kept" ? 1 : share));
  const color =
    state === "live"
      ? "var(--signal)"
      : state === "warm"
        ? `color-mix(in srgb, var(--accent) ${Math.round(45 + 55 * s)}%, var(--ink2))`
        : "color-mix(in srgb, var(--ink2) 42%, transparent)";
  if (fill === null) return { state, color, lit: state !== "cold", base: STUB, over: 0, tick: null };
  const never = !(mark > 0 && mark < 1);
  const span = never ? 1 : Math.min(1, mark / TICK_AT);
  const f = Math.max(0, Math.min(fill, span));
  const pct = (x: number) => Math.round((x / span) * 1000) / 10;
  const base = never ? pct(f) : pct(Math.min(f, mark));
  const over = never || f <= mark ? 0 : pct(f - mark);
  return { state, color, lit: state !== "cold", base: Math.max(base, f > 0 ? STUB : 0), over, tick: never ? null : pct(mark) };
}

/** 184_000 → "184k"; under a thousand as is (`ctxText`'s rule, kept here so this file stays pure). */
function k(n: number): string {
  if (n >= 1_000_000) return `${parseFloat((n / 1_000_000).toFixed(1))}M`;
  if (n >= 1000) return `${Math.round(n / 1000)}k`;
  return String(Math.max(0, Math.round(n)));
}

/**
 * The line's hover, two short lines, numbers first: the size against the hand-off line, then the cache (the dot's
 * first line: "Warm · 42 min left", "Cold since 9:40 AM") or "Running".
 */
export function fuelTip(used: number | null, markTokens: number | null, past: boolean, cacheLine: string | null, live: boolean): string {
  const size =
    used === null
      ? "No reading yet"
      : markTokens === null
        ? `${k(used)} used`
        : past
          ? `${k(used)} · past the ${k(markTokens)} hand-off`
          : `${k(used)} of ${k(markTokens)} hand-off`;
  const cache = live ? "Running · cache in use" : (cacheLine ?? "No cache yet");
  return `${size}\n${cache}`;
}

// ---- 1036: the threads' order, told on screen ----

/** 1 → "1st", 2 → "2nd", 11 → "11th". */
export function ordinal(n: number): string {
  const t = n % 100;
  if (t >= 11 && t <= 13) return `${n}th`;
  return `${n}${{ 1: "st", 2: "nd", 3: "rd" }[n % 10] ?? "th"}`;
}

/** The Threads heading's rule: his drag order (with the new ones on top), or recency before his first drag. */
export function orderRule(dragged: boolean, fresh: number): string {
  if (!dragged) return "most recent first · drag one to set your order";
  return fresh > 0 ? `your order · ${fresh} new on top` : "your order";
}

export type ThreadPlace = "yours" | "new" | "recent";

/** How a thread got its place: placed by his drag, new since his last drag, or (never dragged) by recency. */
export function threadPlace(slug: string, order: readonly string[] | undefined): ThreadPlace {
  if (!order || order.length === 0) return "recent";
  return order.includes(slug) ? "yours" : "new";
}

/** The ◇ chip's hover, two short lines, numbers first: "2nd of 8 · placed by you / Drag ⋮⋮ to move it". */
export function threadRankTip(index: number, total: number, place: ThreadPlace): string {
  const at = `${ordinal(index + 1)} of ${total}`;
  if (place === "yours") return `${at} · placed by you\nDrag ⋮⋮ to move it`;
  if (place === "new") return `${at} · new, on top\nDrag ⋮⋮ to place it`;
  return `${at} · most recent first\nDrag ⋮⋮ to set your order`;
}

/** Each thread's newest chat (epoch ms of its last use, item 1068: a rename is not use), from the listing. */
export function newestByThread(sessions: readonly { thread?: string; modified: string; active?: string }[]): Map<string, number> {
  const out = new Map<string, number>();
  for (const s of sessions) {
    if (!s.thread) continue;
    const t = ms(s.active ?? s.modified);
    if (t > (out.get(s.thread) ?? 0)) out.set(s.thread, t);
  }
  return out;
}

// ---- 1036: the rail's motion ----

/** The chats slide down from the rail on open (180 ms) and back up on close (140 ms); nothing under Reduce motion. */
export function railIn(node: Element) {
  return slide(node, { duration: reducedMotion() ? 0 : 180, easing: cubicOut });
}
export function railOut(node: Element) {
  return slide(node, { duration: reducedMotion() ? 0 : 140, easing: cubicOut });
}
