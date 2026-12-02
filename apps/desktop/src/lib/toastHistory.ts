/**
 * The bell's Toasts tab (nightshift item 1075, his "two of them disappeared before i can screenshot"): every
 * toast, banner and push, newest first — from the toast log (`~/.nightloom/logs/toasts-errors.jsonl` and
 * `toasts-info.jsonl`, read by `toast_history`), with this window's toasts since that read on top. Pure: the
 * merge, the filter and the words; `ToastHistory.svelte` draws it.
 */
import type { ToastLogEntry } from "./api";

export interface ToastRow {
  key: string;
  text: string;
  kind: "error" | "info";
  at: number;
  /** Where it showed, in words, or "" for this Mac's window. */
  where: string;
  /** A banner's title or a toast's button. */
  title: string;
}

export type ToastFilter = "all" | "errors";

/** A source as the row names it: nothing for the window, which is where most are. */
export function whereWords(source: string): string {
  if (!source || source === "window") return "";
  if (source === "banner") return "macOS banner";
  if (source === "phone") return "phone";
  if (source === "push") return "push to phone";
  return source;
}

/**
 * The rows: the log's (`past`, newest first, read at `readAt`), under this window's toasts newer than that read
 * (`mine`, newest first) — a toast already in the log is not shown twice. `past` null (the log could not be read):
 * this window's alone.
 */
export function toastRows(
  past: readonly ToastLogEntry[] | null,
  readAt: number,
  mine: readonly { text: string; kind: "error" | "info"; at: number; action?: string }[],
  filter: ToastFilter,
): ToastRow[] {
  const fresh = (past ? mine.filter((m) => m.at > readAt) : mine).map((m, i) => ({
    key: `m${m.at}-${i}`,
    text: m.text,
    kind: m.kind,
    at: m.at,
    where: "",
    title: m.action ?? "",
  }));
  const logged = (past ?? []).map((e, i) => ({
    key: `l${e.at_ms}-${i}`,
    text: e.text,
    kind: e.kind,
    at: e.at_ms,
    where: whereWords(e.source),
    title: e.title ?? "",
  }));
  const rows = [...fresh, ...logged];
  return filter === "errors" ? rows.filter((r) => r.kind === "error") : rows;
}

const FILTER_KEY = "nightloom.toastFilter";
export function loadToastFilter(): ToastFilter {
  try {
    return localStorage.getItem(FILTER_KEY) === "errors" ? "errors" : "all";
  } catch {
    return "all";
  }
}
export function saveToastFilter(f: ToastFilter): void {
  try {
    localStorage.setItem(FILTER_KEY, f);
  } catch {
    /* kept for this run only */
  }
}

/** The clock a row shows: `4:08 PM` today, `Dec 1, 4:08 PM` before. */
export function clockWords(at: number, now = Date.now()): string {
  const d = new Date(at);
  const t = d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
  const n = new Date(now);
  const sameDay = d.getFullYear() === n.getFullYear() && d.getMonth() === n.getMonth() && d.getDate() === n.getDate();
  return sameDay ? t : `${d.toLocaleDateString("en-US", { month: "short", day: "numeric" })}, ${t}`;
}
