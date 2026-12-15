/**
 * A batch a chat started (nightshift item 1278b), as its one live row: the
 * `batch_llm` tool's run or the terminal command's, read from the backend's
 * registry (`batch::runs`). Pure — no app state — so the phone page uses
 * the same words.
 *
 * The row is the still-running line's (`StillRunningLine.svelte`): a dot,
 * a bold head, the figures, and Stop while it runs. Rows done / total, the
 * money spent / the ceiling (his plan's runs say "on the plan" instead: no
 * money), and why it stopped when it did.
 */
import { usd } from "./cachePrice";

/** The backend's `batch::runs::Row`. */
export interface BatchRun {
  id: string;
  chat: string;
  aside: string | null;
  out: string;
  model: string;
  /** running, done, stopped, failed, died */
  state: string;
  to_ask: number;
  asked: number;
  answered: number;
  errors: number;
  spent_usd: number;
  file_spent_usd: number;
  max_usd: number;
  paid: boolean;
  started: string;
  updated: string;
  notified: boolean;
  stop_reason: string | null;
  last_error: string | null;
  summary: string;
}

/** How long an ended run's row stays in its chat. */
export const ENDED_SHOWN_MS = 30 * 60 * 1000;

/** The aside key as its folder spells it (`AsideSeat::dir_for`): letters,
 *  digits, `-` and `_`; empty is `aside`. */
export function asideKey(uid: string): string {
  const clean = [...uid].filter((c) => /[A-Za-z0-9_-]/.test(c)).join("");
  return clean === "" ? "aside" : clean;
}

/** The rows one chat (or one of its asides) shows: running, or ended in the
 *  last half hour. `aside` null is the chat itself, never its asides'. */
export function runsFor(runs: readonly BatchRun[], chat: string | null, aside: string | null, now: number): BatchRun[] {
  if (!chat) return [];
  const key = aside === null ? null : asideKey(aside);
  return runs.filter((r) => {
    if (r.chat !== chat || (r.aside ?? null) !== key) return false;
    if (r.state === "running") return true;
    const t = Date.parse(r.updated);
    return Number.isFinite(t) && now - t < ENDED_SHOWN_MS;
  });
}

/** The phone's aside sheet (one per chat): the runs any aside of the chat
 *  started, on the same terms as `runsFor`. */
export function asideRunsOf(runs: readonly BatchRun[], chat: string | null, now: number): BatchRun[] {
  if (!chat) return [];
  return runs.filter((r) => {
    if (r.chat !== chat || r.aside === null) return false;
    if (r.state === "running") return true;
    const t = Date.parse(r.updated);
    return Number.isFinite(t) && now - t < ENDED_SHOWN_MS;
  });
}

export type BatchLineState = "running" | "done" | "stopped" | "failed";

/** The row's look and words. */
export function batchLine(r: BatchRun): { state: BatchLineState; head: string; figures: string; tip: string; file: string } {
  const state: BatchLineState =
    r.state === "running" ? "running" : r.state === "done" ? "done" : r.state === "stopped" ? "stopped" : "failed";
  const head =
    state === "running" ? "Batch running" : state === "done" ? "Batch done" : state === "stopped" ? "Batch stopped" : "Batch failed";
  const parts = [`${r.asked} / ${r.to_ask} rows`];
  parts.push(r.paid ? `${usd(r.file_spent_usd)} / ${usd(r.max_usd)}` : "on the plan");
  if (r.errors > 0) parts.push(`${r.errors} error${r.errors === 1 ? "" : "s"}`);
  const file = r.out.split("/").pop() ?? r.out;
  const why = state !== "running" && state !== "done" ? (r.stop_reason ?? r.last_error) : null;
  const tip = `${r.model} → ${file}${why ? `\n${why}` : ""}`;
  return { state, head, figures: parts.join(" · "), tip, file };
}

/** The runs whose end is owed a banner and a push: ended, not yet told,
 *  and ended within a day (an old run found at launch is not news). */
export function owedNews(runs: readonly BatchRun[], now: number): BatchRun[] {
  return runs.filter((r) => {
    if (r.state === "running" || r.notified) return false;
    const t = Date.parse(r.updated);
    return Number.isFinite(t) && now - t < 24 * 60 * 60 * 1000;
  });
}

/** The banner's two lines: `<chat> — batch finished` (or failed / stopped),
 *  then the figures and the file. */
export function batchBanner(r: BatchRun, chat: string): { title: string; body: string; failed: boolean } {
  const v = batchLine(r);
  const failed = v.state === "failed";
  const end = v.state === "done" ? "batch finished" : v.state === "stopped" ? "batch stopped" : "batch failed";
  return { title: `${chat} — ${end}`, body: `${v.figures} · ${v.file}`, failed };
}
