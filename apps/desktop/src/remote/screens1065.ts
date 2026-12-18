/**
 * Item 1065 (his round-2 picks, 1:18 PM Dec 1: "I like new chat 1. search2 and notificaitons 2"): the logic and the
 * motion helpers behind the three redesigned phone screens — New chat 1 (the lock-on card, picks fly into the
 * composer's chips), Search 2 (three scope tiles, each scanning its own lane at once; hits drop out of their tile) and
 * Notifications 2 (a drop from the bell that unrolls, deals its rows in, grows to fit up to the full screen, and clears
 * a row by a swipe). Mock: notes/runner-design/1048-mock/1065-design-round2.html (nightshift-code).
 *
 * Motion moves only transform, opacity and clip-path (the spec's rule): a layout change is drawn by FLIP — measure,
 * change, measure, then glide each moved node from where it was by a transform.
 */
import { decodeAt } from "../lib/askMotion";
import type { Rail, SearchResult, SearchScope } from "./client";

// ---------------------------------------------------------------------------------------------- shared motion

/** Reduced motion asked for (the OS setting); every helper here then lands at once. */
export function stillNow(): boolean {
  return typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Where each node sits now, for a FLIP after a change. */
export function measure(nodes: Iterable<Element>): Map<Element, DOMRect> {
  const m = new Map<Element, DOMRect>();
  for (const n of nodes) m.set(n, n.getBoundingClientRect());
  return m;
}

/** The transform that puts a node back where it was: the FLIP's "invert" step, as numbers. */
export function invert(was: { left: number; top: number }, now: { left: number; top: number }): { dx: number; dy: number } {
  return { dx: Math.round(was.left - now.left), dy: Math.round(was.top - now.top) };
}

/** Glide every node that moved from its old place to its new one (transform only). */
export function glideFrom(before: Map<Element, DOMRect>, ms = 340): void {
  if (stillNow()) return;
  for (const [n, was] of before) {
    if (!n.isConnected || !(n instanceof HTMLElement) || typeof n.animate !== "function") continue;
    const { dx, dy } = invert(was, n.getBoundingClientRect());
    if (!dx && !dy) continue;
    n.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "none" }], { duration: ms, easing: "cubic-bezier(0.2, 0.9, 0.25, 1.08)" });
  }
}

/** The decode the question card's header plays (askMotion.decodeAt), written into a node's text as it runs. */
export function decodeInto(node: HTMLElement, text: string, seed = 7): void {
  if (stillNow() || typeof requestAnimationFrame !== "function") {
    node.textContent = text;
    return;
  }
  const t0 = performance.now();
  const frame = () => {
    const ms = performance.now() - t0;
    node.textContent = decodeAt(text, ms, seed);
    if (ms < 760) requestAnimationFrame(frame);
    else node.textContent = text;
  };
  frame();
}

// ---------------------------------------------------------------------------------------------- New chat 1

/** The card's rows, in order (round-1 B's card): what each row sets. */
export type CardRow = "project" | "model" | "effort" | "mode";

/** Effort's choices, as the settings sheet offers them ("" is the Mac's default). */
export const EFFORTS = ["", "low", "medium", "high", "xhigh", "max"] as const;

/** The mode the chat starts in: Plan when the rail plans, else Normal. Unknown (an old host) → null. */
export function modeOf(rail: Rail | null): "Plan" | "Normal" | null {
  if (!rail || rail.plan === undefined) return null;
  return rail.plan ? "Plan" : "Normal";
}

/** The rail change a mode pick asks for: Plan asks and plans (the settings sheet's Plan); Normal stops planning and
 *  keeps the approval switch as it was. */
export function modePatch(mode: "Plan" | "Normal", rail: Rail | null): { ask?: boolean; plan: boolean } {
  return mode === "Plan" ? { ask: true, plan: true } : { ask: rail?.ask ?? false, plan: false };
}

/** Which rows the card draws for this host: effort and mode only where the rail has them (N9, N10). */
export function cardRows(rail: Rail | null): CardRow[] {
  const rows: CardRow[] = ["project"];
  if (!rail || rail.model !== undefined) rows.push("model");
  if (rail?.effort !== undefined) rows.push("effort");
  if (rail?.plan !== undefined) rows.push("mode");
  return rows;
}

/**
 * A picked value flies from the card down into its composer chip (his pick, New chat 1): a lit pill leaves the row,
 * travels on a curve-less ease to the chip's middle and fades as it lands; the chip then swells once. Transform and
 * opacity only; reduced motion skips the flight and the chip just shows the new value.
 */
/** Item 1065e: the pick's flight and the chip's swell (was 560 ms, then a 380 ms swell after it: ~940 ms a pick). */
export const FLY_MS = 200;
export const SWELL_AT = 90;
export const SWELL_MS = 130;

export function flyToChip(from: Element | null, to: Element | null, text: string): void {
  if (!from || !to || stillNow() || typeof document === "undefined") return;
  const a = from.getBoundingClientRect();
  const b = to.getBoundingClientRect();
  if (!a.width || !b.width) return;
  const pill = document.createElement("span");
  pill.className = "nc5-flyer";
  pill.textContent = text;
  pill.setAttribute("aria-hidden", "true");
  document.body.appendChild(pill);
  const x0 = a.left + Math.min(a.width, 160) / 2;
  const y0 = a.top + a.height / 2;
  const x1 = b.left + b.width / 2;
  const y1 = b.top + b.height / 2;
  const fly = pill.animate(
    [
      { transform: `translate(${x0}px, ${y0}px) translate(-50%, -50%) scale(1.1)`, opacity: 1 },
      { transform: `translate(${x1}px, ${y1}px) translate(-50%, -50%) scale(0.85)`, opacity: 1, offset: 0.78 },
      { transform: `translate(${x1}px, ${y1}px) translate(-50%, -50%) scale(0.8)`, opacity: 0 },
    ],
    { duration: FLY_MS, easing: "cubic-bezier(0.4, 0, 0.2, 1)", fill: "forwards" },
  );
  // Item 1065e: the chip swells as the pill reaches it (not after it fades), so the whole pick ends at SWELL_AT + SWELL_MS.
  if (to instanceof HTMLElement && typeof to.animate === "function")
    to.animate([{ transform: "scale(1)" }, { transform: "scale(1.12)" }, { transform: "scale(1)" }], { duration: SWELL_MS, delay: SWELL_AT, easing: "cubic-bezier(0.2, 0.9, 0.25, 1.3)" });
  const land = () => pill.remove();
  fly.onfinish = land;
  fly.oncancel = land;
}

// ---------------------------------------------------------------------------------------------- Search 2

export const LANES: readonly { scope: SearchScope; label: string }[] = [
  { scope: "this", label: "This project" },
  { scope: "all", label: "All chats" },
  { scope: "notes", label: "Notes" },
];

/** One tile's search: its answer (null until it lands), whether it is still scanning, and what went wrong. */
export interface Lane {
  result: SearchResult | null;
  busy: boolean;
  problem: string | null;
  /** Item 1353: `result` is the parts in so far, the rest still being read. */
  partial?: boolean;
}

export const emptyLanes = (): Record<SearchScope, Lane> => ({
  this: { result: null, busy: false, problem: null },
  all: { result: null, busy: false, problem: null },
  notes: { result: null, busy: false, problem: null },
});

/** A lane's whole answer: null while it has none or only some of its parts (item 1353). */
export function laneDone(l: Lane): SearchResult | null {
  return l.partial ? null : l.result;
}

/** A tile's number while a query is in: its match count once landed, null while it scans (the tile churns). */
export function laneCount(l: Lane): number | null {
  const r = laneDone(l);
  return r ? r.matches : null;
}

/** The hits a lane shows: chats in the chat scopes, notes in Notes — each lane keeps to its own kind, so a hit
 *  lands from the tile that found it. */
export function laneHits(scope: SearchScope, r: SearchResult | null): { groups: SearchResult["groups"]; notes: SearchResult["notes"] } {
  if (!r) return { groups: [], notes: [] };
  return scope === "notes" ? { groups: [], notes: r.notes } : { groups: r.groups, notes: r.notes };
}

/** No match where he looks: the first other tile that has some, to point at (S11) — null when none has. */
export function otherWithHits(cur: SearchScope, lanes: Record<SearchScope, Lane>): { scope: SearchScope; label: string; n: number } | null {
  for (const l of LANES) {
    if (l.scope === cur) continue;
    const n = laneCount(lanes[l.scope]);
    if (n && n > 0) return { scope: l.scope, label: l.label, n };
  }
  return null;
}

/**
 * Item 1352 issue 21: what a tile still scanning can show already — the slow first All chats search sat empty for
 * up to 14 s while This project had answered. This project's chats are a part of All chats, so its hits stand in
 * until All's own answer lands (notes and This project have no smaller place to borrow from: null).
 */
export function laneSoFar(cur: SearchScope, lanes: Record<SearchScope, Lane>): { result: SearchResult; label: string } | null {
  // Item 1353: the tile's own parts in so far come first, once they hold a hit.
  const own = lanes[cur];
  if (own.partial && own.result && own.result.groups.length + own.result.notes.length > 0)
    return { result: own.result, label: LANES.find((l) => l.scope === cur)?.label ?? "" };
  if (cur !== "all" || laneDone(lanes.all) || !lanes.all.busy) return null;
  const r = lanes.this.result;
  if (!r || r.groups.length === 0) return null;
  const matches = r.groups.reduce((n, g) => n + g.hits, 0);
  return { result: { ...r, notes: [], matches }, label: "This project" };
}

/**
 * Item 1353: two parts of one search as one answer — counts added, chats newest first (each once), notes after.
 */
export function joinParts(a: SearchResult, b: SearchResult): SearchResult {
  const seen = new Set(a.groups.map((g) => g.id));
  const groups = [...a.groups, ...b.groups.filter((g) => !seen.has(g.id))];
  groups.sort((x, y) => (y.modified ?? "").localeCompare(x.modified ?? ""));
  return {
    matches: a.matches + b.matches,
    messages: a.messages + b.messages,
    chats: a.chats + b.chats,
    shown: a.shown + b.shown,
    elapsed_ms: a.elapsed_ms + b.elapsed_ms,
    groups,
    notes: [...a.notes, ...b.notes],
    next: b.next ?? null,
  };
}

/** "Searching 1 place…", "Searching 3 places…" (~~"1 PLACES"~~, issue 21). */
export function searchingPlaces(n: number): string {
  return `Searching ${n} place${n === 1 ? "" : "s"}…`;
}

/** A tile's churning digits while it scans: a repeatable run of numbers (seeded per tile, so the three differ). */
export function churnAt(ms: number, seed: number): string {
  let s = (seed * 7919 + Math.floor(ms / 70)) & 0x7fffffff;
  s = (s * 1103515245 + 12345) & 0x7fffffff;
  return String((s >> 8) % 100);
}

const RECENT_KEY = "nightloom.remote.recentSearches";

/** The searches he ran last (newest first, five at most), for the empty field (S10). */
export function loadRecentSearches(store: Pick<Storage, "getItem"> | null = typeof localStorage === "undefined" ? null : localStorage): string[] {
  try {
    const v = JSON.parse(store?.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string").slice(0, 5) : [];
  } catch {
    return [];
  }
}

/** Keep `q` at the front (once, case-insensitive), five at most. */
export function pushRecentSearch(list: readonly string[], q: string): string[] {
  const t = q.trim();
  if (t.length < 2) return [...list];
  return [t, ...list.filter((x) => x.toLowerCase() !== t.toLowerCase())].slice(0, 5);
}

export function saveRecentSearches(list: readonly string[], store: Pick<Storage, "setItem"> | null = typeof localStorage === "undefined" ? null : localStorage): void {
  try {
    store?.setItem(RECENT_KEY, JSON.stringify(list.slice(0, 5)));
  } catch {
    // A full or blocked store: the list lives for this visit only.
  }
}

/** Hits drop out of the tile that found them: each starts over the tile's middle, small, and lands in its row. */
export function dropFrom(tile: Element | null, rows: Iterable<Element>): void {
  if (!tile || stillNow()) return;
  const a = tile.getBoundingClientRect();
  let i = 0;
  for (const r of rows) {
    if (!(r instanceof HTMLElement) || typeof r.animate !== "function") continue;
    const b = r.getBoundingClientRect();
    const dx = a.left + a.width / 2 - (b.left + b.width / 2);
    const dy = a.top + a.height / 2 - (b.top + b.height / 2);
    r.animate(
      [
        { transform: `translate(${dx}px, ${dy}px) scale(0.3)`, opacity: 0 },
        { opacity: 1, offset: 0.3 },
        { transform: "none", opacity: 1 },
      ],
      // 1065e: 300 ms, at most 150 ms of stagger (was 620 ms + 110 ms a row: ten hits took 1.6 s to land).
      { duration: 300, delay: Math.min(i, 5) * 30, easing: "cubic-bezier(0.2, 0.9, 0.25, 1.12)", fill: "backwards" },
    );
    i++;
  }
}

// ---------------------------------------------------------------------------------------------- Notifications 2

const CLEARED_KEY = "nightloom.remote.cleared";

/** Rows he swiped clear (feed keys → 1). Kept on this phone beside Home's own place; pruned to the rows still in the
 *  feed so it never grows. */
export function loadCleared(store: Pick<Storage, "getItem"> | null = typeof localStorage === "undefined" ? null : localStorage): Record<string, number> {
  try {
    const v = JSON.parse(store?.getItem(CLEARED_KEY) ?? "{}");
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, number>) : {};
  } catch {
    return {};
  }
}

export function saveCleared(m: Readonly<Record<string, number>>, store: Pick<Storage, "setItem"> | null = typeof localStorage === "undefined" ? null : localStorage): void {
  try {
    store?.setItem(CLEARED_KEY, JSON.stringify(m));
  } catch {
    // This visit only.
  }
}

/** The clears still worth keeping: keys still in the list. Returns `m` itself when nothing goes. */
export function pruneCleared(m: Readonly<Record<string, number>>, keys: readonly string[]): Record<string, number> {
  const live = new Set(keys);
  const out: Record<string, number> = {};
  let gone = false;
  for (const k of Object.keys(m)) {
    if (live.has(k)) out[k] = 1;
    else gone = true;
  }
  return gone ? out : (m as Record<string, number>);
}

/** What the drop lists: every row not cleared, and how many were cleared (they join "older, seen — not shown"). */
export function shownRows<T extends { key: string }>(list: readonly T[], cleared: Readonly<Record<string, number>>): { rows: T[]; cleared: number } {
  const rows = list.filter((r) => !cleared[r.key]);
  return { rows, cleared: list.length - rows.length };
}

/** A swipe ends: clear past a third of the row's width, or on a quick flick left. */
export function swipeClears(dx: number, width: number, ms: number): boolean {
  if (dx >= 0) return false;
  return -dx > width * 0.33 || (-dx > 40 && -dx / Math.max(ms, 1) > 0.6);
}

/** A pull up on the drop's grabber ends: close past 90 px up, or on a quick flick up. */
export function pullCloses(dy: number, ms: number): boolean {
  return -dy > 90 || (-dy > 24 && -dy / Math.max(ms, 1) > 0.6);
}

/** Svelte action: on mount, the node's children drop out of the tile `sel` names (Search 2's landing). */
export function dropIn(node: HTMLElement, sel: string) {
  const run = () => dropFrom(document.querySelector(sel), node.children);
  if (typeof requestAnimationFrame === "function") requestAnimationFrame(run);
  else run();
}
