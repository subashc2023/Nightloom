/**
 * Item 1263: the sheet card's arithmetic (`SheetCard.svelte`, his pick S2 "Instrument"), kept out of the component
 * so the sort, the bars and the figures strip are tested on their own.
 */

/** A cell as a number, or null: "1,240", "$31.50", "92.5%", "+3.1" and "−2.3" (a true minus) are numbers. */
export function num(s: string): number | null {
  const t = s.replace(/[$€£,%\s+]/g, "").replace(/^−/, "-");
  if (!t || !/^-?\d*\.?\d+(e[+-]?\d+)?$/i.test(t)) return null;
  return Number(t);
}

/** Per column: is every non-blank cell a number (and at least one is)? */
export function numCols(head: string[], body: string[][]): boolean[] {
  return head.map((_, c) => {
    let any = false;
    for (const r of body) {
      const v = r[c] ?? "";
      // A formula not yet computed (item 1308: "=SUM(B2:B9)") is neither text nor number: it does not turn a
      // number column into text.
      if (v === "" || v.startsWith("=")) continue;
      if (num(v) === null) return false;
      any = true;
    }
    return any;
  });
}

export type Sort = { col: number; dir: 1 | -1 } | null;

/** The next sort after a click on column `c` (his rule, 2026-12-15): a new column sorts low to high; the sorted
 *  column again flips its direction. */
export function nextSort(s: Sort, c: number): Sort {
  return !s || s.col !== c ? { col: c, dir: 1 } : { col: c, dir: s.dir === 1 ? -1 : 1 };
}

/** The rows' indices in display order. Numbers compare as numbers, text as text (natural, case-blind); blanks
 *  always last whichever way; ties keep the file's order. */
export function sortOrder(body: string[][], s: Sort): number[] {
  const ix = body.map((_, i) => i);
  if (!s) return ix;
  const col = body.map((r) => r[s.col] ?? "");
  const nums = col.map(num);
  return ix.sort((a, b) => {
    const x = col[a];
    const y = col[b];
    if (x === "" || y === "") return x === y ? a - b : x === "" ? 1 : -1;
    const nx = nums[a];
    const ny = nums[b];
    const d = nx !== null && ny !== null ? nx - ny : x.localeCompare(y, undefined, { numeric: true, sensitivity: "base" });
    return d * s.dir || a - b;
  });
}

export type Extent = { min: number; max: number } | null;

/** Each number column's range (for the bars). */
export function extents(head: string[], body: string[][], isNum: boolean[]): Extent[] {
  return head.map((_, c) => {
    if (!isNum[c]) return null;
    let min = Infinity;
    let max = -Infinity;
    for (const r of body) {
      const v = num(r[c] ?? "");
      if (v === null) continue;
      if (v < min) min = v;
      if (v > max) max = v;
    }
    return min === Infinity ? null : { min, max };
  });
}

/** A number cell's bar, as % of the cell: 8 at the column's least, 100 at its most; 0 for a blank or a flat column. */
export function barPct(v: string, e: Extent): number {
  const n = num(v);
  if (!e || n === null || e.max === e.min) return 0;
  return 8 + ((n - e.min) / (e.max - e.min)) * 92;
}

/** The column the figures strip reads: the sorted one if it is numeric, else the number column that varies most. */
export function statCol(s: Sort, isNum: boolean[], ext: Extent[]): number {
  if (s && isNum[s.col]) return s.col;
  const spread = (c: number) => {
    const e = ext[c];
    return e ? (e.max - e.min) / (Math.abs(e.max) + Math.abs(e.min) || 1) : -1;
  };
  let best = -1;
  for (let c = 0; c < isNum.length; c++) if (isNum[c] && (best < 0 || spread(c) > spread(best))) best = c;
  return best;
}

const fmt = (x: number) => (Math.abs(x) >= 100 ? Math.round(x).toLocaleString("en-US") : x.toFixed(1).replace(/\.0$/, ""));

/** Sum, average, least and most of one column, as shown. */
export function stats(body: string[][], c: number): { sum: string; avg: string; min: string; max: string } | null {
  if (c < 0) return null;
  const v = body.map((r) => num(r[c] ?? "")).filter((x): x is number => x !== null);
  if (!v.length) return null;
  const sum = v.reduce((a, b) => a + b, 0);
  return { sum: fmt(sum), avg: fmt(sum / v.length), min: fmt(Math.min(...v)), max: fmt(Math.max(...v)) };
}

/** "A", "B", … "Z", "AA" — a column's letter. */
export function colLetter(c: number): string {
  let s = "";
  for (let n = c + 1; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
  return s;
}

/** The rows as a tab-separated table, in display order (pastes into Sheets, Numbers, Excel). */
export function tsv(head: string[], body: string[][], order: number[]): string {
  const clean = (v: string) => v.replace(/[\t\r\n]+/g, " ");
  return [head, ...order.map((r) => head.map((_, c) => body[r]?.[c] ?? ""))].map((r) => r.map(clean).join("\t")).join("\n");
}

/** What the card's buttons do, per surface (the window, the phone page). */
export interface SheetActs {
  open(): void;
  /** The Mac only: show in the Finder. */
  reveal?(): void;
  /** The Mac only: a copy where he chooses (the chip's Save). */
  save?(): void;
  copy(text: string): void;
  /** The Mac only: the path's drag out (the chip's drag). */
  dragDown?(e: PointerEvent): void;
  dragMove?(e: PointerEvent): void;
}
