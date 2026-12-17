// Item 1342: the keyboard of the app's own dropdown (`Dropdown.svelte`), kept
// pure so it is tested without a page. A row is `{ label, disabled? }`.

export interface KeyRow {
  label: string;
  disabled?: boolean;
}

/** The next row that can be picked from `from`, stepping `dir` (wraps); -1 when none can. */
export function stepRow(rows: readonly KeyRow[], from: number, dir: 1 | -1): number {
  const n = rows.length;
  if (n === 0) return -1;
  let i = from;
  for (let k = 0; k < n; k++) {
    i = (((i + dir) % n) + n) % n;
    if (!rows[i]?.disabled) return i;
  }
  return -1;
}

/** The first (`dir` 1) or last (`dir` -1) row that can be picked; -1 when none can. */
export function endRow(rows: readonly KeyRow[], dir: 1 | -1): number {
  return stepRow(rows, dir === 1 ? -1 : rows.length, dir);
}

/**
 * Type-ahead, as a native select does it: the row whose label starts with
 * `typed` (case and leading space ignored), searching from the row after
 * `from` and wrapping. One letter pressed again and again cycles the rows
 * that start with it. -1 when nothing matches.
 */
export function typeAheadRow(rows: readonly KeyRow[], from: number, typed: string): number {
  const q = typed.toLowerCase();
  if (!q || rows.length === 0) return -1;
  const same = q.length > 1 && [...q].every((c) => c === q[0]);
  const needle = same ? q[0] : q;
  // A longer word keeps the lit row when it still matches; one letter moves on.
  const start = needle.length > 1 ? from : from + 1;
  const n = rows.length;
  for (let k = 0; k < n; k++) {
    const i = (((start + k) % n) + n) % n;
    const r = rows[i];
    if (r && !r.disabled && r.label.trim().toLowerCase().startsWith(needle)) return i;
  }
  return -1;
}

/** How long a pause ends a type-ahead word, ms (the native select's feel). */
export const TYPE_AHEAD_MS = 600;
