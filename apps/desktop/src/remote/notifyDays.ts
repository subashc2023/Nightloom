/**
 * Item 1352 issue 5 (audit pass 1, 34-bell.png): the bell put every row under one "Tonight" head — at 2:20 PM it
 * held rows from 1:30 PM, 8:03 AM, 12:24 AM and three from yesterday. The rows are now grouped by the day they
 * happened, as their times say: Today, Yesterday, then the weekday and date. Rows come newest first; a group is a
 * run of rows of one day, so the order is kept.
 */
export interface DayGroup<T> {
  label: string;
  rows: { row: T; i: number }[];
  /** Rows in it, a folded run counted by its rows (the head's figure). */
  count: number;
}

const DAY = 86_400_000;

function dayStart(t: number): number {
  const d = new Date(t);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** The head for a row at `at` (an ISO time; unknown → "Earlier") seen at `now`. */
export function dayLabel(at: string | null | undefined, now: number): string {
  const t = at ? Date.parse(at) : NaN;
  if (!Number.isFinite(t)) return "Earlier";
  const days = Math.round((dayStart(now) - dayStart(t)) / DAY);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  return new Date(t).toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
}

/** The rows in runs of one day each, every row with its place in the whole list (the deal-in order). */
export function dayGroups<T>(rows: readonly T[], at: (r: T) => string | null | undefined, size: (r: T) => number, now: number): DayGroup<T>[] {
  const out: DayGroup<T>[] = [];
  rows.forEach((row, i) => {
    const label = dayLabel(at(row), now);
    const last = out[out.length - 1];
    if (last && last.label === label) {
      last.rows.push({ row, i });
      last.count += size(row);
    } else out.push({ label, rows: [{ row, i }], count: size(row) });
  });
  return out;
}

/**
 * Item 1352 issue 14 (audit pass 2, p2-05-bell.png): under the YESTERDAY head every row read "Yesterday · Done" —
 * the head said it already and the time was lost. Under a day head a row shows its clock time ("7:04 PM"); a row
 * with no known time keeps the words it came with.
 */
export function rowTime(at: string | null | undefined, when: string): string {
  const t = at ? Date.parse(at) : NaN;
  if (!Number.isFinite(t)) return when;
  return new Date(t).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
}
