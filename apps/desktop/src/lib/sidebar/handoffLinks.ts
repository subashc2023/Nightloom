/**
 * Item 1051 (his pick, blocker 2400): the pure parts of the hand-off link and the context cells.
 *
 * The link (option B): a hand-off's new chat no longer says "from <parent>". When the parent's row is in the same
 * list (a thread's rows, or the chats in no thread), an elbow is drawn: it leaves the parent at its name and bends
 * into the child's name with an arrow. Two elbows that would cross take two lanes. A third lane, or a parent that is
 * not in the list, gets a stub (a short arrow into the name, its hover naming the parent).
 *
 * The cells (option Y, on the second line): one cell per 50k tokens up to the chat's hand-off line (300k by default,
 * so six), a wall at the line, then up to two cells past it. Lit cells take the cache colour, the two before the wall
 * light orange, and cells past it light red. A mark too far for eight 50k cells uses the next round size (100k, 200k,
 * 500k), so the row never holds more than ten cells.
 */

export type Cell = "off" | "on" | "near" | "past";

export interface CellsLook {
  cells: Cell[];
  /** Index of the first cell past the wall (the wall is drawn before it); null when there is no hand-off line. */
  wall: number | null;
  /** Tokens per cell. */
  size: number;
}

const SIZES = [50_000, 100_000, 200_000, 500_000];
/** Cells up to the wall, at most. */
const MAX_TO_WALL = 8;
/** Cells past the wall. */
const PAST = 2;

/** The smallest round size that puts `span` tokens in at most eight cells. */
export function cellSize(span: number): number {
  for (const s of SIZES) if (Math.ceil(span / s) <= MAX_TO_WALL) return s;
  return SIZES[SIZES.length - 1];
}

/**
 * The cells for `used` tokens against a hand-off line at `markTokens` (null: the chat is never handed off, so the
 * cells run to the window `limit` with no wall and no warning colours).
 */
export function cellsLook(used: number, markTokens: number | null, limit: number): CellsLook {
  const u = Math.max(0, Number.isFinite(used) ? used : 0);
  if (markTokens === null || markTokens <= 0) {
    const size = cellSize(limit > 0 ? limit : u);
    const n = Math.max(1, Math.min(MAX_TO_WALL, Math.ceil((limit > 0 ? limit : u) / size)));
    const lit = Math.min(n, Math.ceil(u / size));
    return { cells: Array.from({ length: n }, (_, i) => (i < lit ? "on" : "off")), wall: null, size };
  }
  const size = cellSize(markTokens);
  const toWall = Math.max(1, Math.ceil(markTokens / size));
  const room = limit > 0 ? Math.max(0, Math.ceil((limit - toWall * size) / size)) : PAST;
  const past = Math.min(PAST, room);
  const n = toWall + past;
  const lit = Math.min(n, Math.ceil(u / size));
  const nearFrom = toWall - (toWall > 3 ? 2 : 1);
  const cells: Cell[] = Array.from({ length: n }, (_, i) =>
    i >= lit ? "off" : i >= toWall ? "past" : i >= nearFrom ? "near" : "on",
  );
  return { cells, wall: toWall, size };
}

/** 50_000 → "50k"; 1_000_000 → "1M". */
export function short(n: number): string {
  if (n >= 1_000_000) return `${parseFloat((n / 1_000_000).toFixed(1))}M`;
  if (n >= 1000) return `${Math.round(n / 1000)}k`;
  return String(Math.max(0, Math.round(n)));
}

/** The cells' hover, two short lines, numbers first: the size against the line and the cell size, then the cache. */
export function cellsTip(used: number, markTokens: number | null, size: number, cacheLine: string): string {
  const past = markTokens !== null && used > markTokens;
  const line =
    markTokens === null
      ? `${short(used)} used`
      : past
        ? `${short(used)} · past the ${short(markTokens)} hand-off`
        : `${short(used)} of ${short(markTokens)} hand-off`;
  return `${line} · ${short(size)} a cell\n${cacheLine}`;
}

// ---- the links ----

export interface LinkRow {
  id: string;
  /** The chat this one continues (`forked_from` with `reason: "handoff"`), or null. */
  parent: string | null;
}

export interface Elbow {
  child: string;
  parent: string;
  /** 0 is the inner lane (nearer the names), 1 the outer. */
  lane: number;
}

export interface LinkPlan {
  elbows: Elbow[];
  /** Children whose parent is not in this list (or would need a third lane): a stub arrow. */
  stubs: string[];
}

const LANES = 2;

/**
 * Which hand-offs get an elbow in one list, `rows` in the order drawn. An elbow spans the rows from the child to
 * the parent; a chain (A → B → C) shares one lane because its elbows meet only at their ends. Shorter spans pick
 * first so the common case, a parent right under its child, stays in the inner lane.
 */
export function linkPlan(rows: readonly LinkRow[]): LinkPlan {
  const at = new Map(rows.map((r, i) => [r.id, i]));
  const spans: { child: string; parent: string; a: number; b: number }[] = [];
  const stubs: string[] = [];
  rows.forEach((r, i) => {
    if (!r.parent) return;
    const j = at.get(r.parent);
    if (j === undefined || j === i) stubs.push(r.id);
    else spans.push({ child: r.id, parent: r.parent, a: Math.min(i, j), b: Math.max(i, j) });
  });
  spans.sort((x, y) => x.b - x.a - (y.b - y.a) || x.a - y.a);
  const taken: { a: number; b: number }[][] = Array.from({ length: LANES }, () => []);
  const elbows: Elbow[] = [];
  for (const s of spans) {
    const lane = taken.findIndex((l) => l.every((t) => !(s.a < t.b && t.a < s.b)));
    if (lane < 0) {
      stubs.push(s.child);
      continue;
    }
    taken[lane].push({ a: s.a, b: s.b });
    elbows.push({ child: s.child, parent: s.parent, lane });
  }
  return { elbows, stubs };
}

/** The elbow's path in the list's own pixels: up from the parent's name line, round the corner, into the child's. */
export function elbowPath(x: number, yParent: number, yChild: number, xEnd: number): string {
  const r = Math.min(6, Math.abs(yParent - yChild) / 2);
  const dir = yParent > yChild ? 1 : -1;
  return `M${x},${yParent} L${x},${yChild + dir * r} Q${x},${yChild} ${x + r},${yChild} L${xEnd},${yChild}`;
}
