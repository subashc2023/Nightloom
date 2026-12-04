/**
 * Item 1121 wave 2: the ChatGPT plan's usage, drawn where Claude's plan gauges are — the top bar's chip and the
 * right rail's "Plan use" — while the rail is on ChatGPT. Pure: a reading (`api.codexPlanUsage`) → what each
 * surface shows. Each window is named by its own length (a free plan has one 30-day window, measured live
 * 2026-12-04), never assumed to be Claude's five hours and week.
 */
import type { CodexPlan, CodexPlanWindow } from "./api";
import { resetClock } from "./usageFigures";

/** The chip's short mark for a window: "5h", "wk", "30d". */
export function shortLabel(
  w: Pick<CodexPlanWindow, "label" | "minutes">,
): string {
  const m = w.minutes ?? 0;
  if (m === 10_080) return "wk";
  if (m > 0 && m % 1_440 === 0) return `${m / 1_440}d`;
  if (m > 0 && m % 60 === 0) return `${m / 60}h`;
  if (m > 0) return `${m}m`;
  return w.label;
}

/** The window the chip shows: the fullest (ties: the shorter, which comes first). */
export function tightest(plan: CodexPlan): CodexPlanWindow | null {
  let best: CodexPlanWindow | null = null;
  for (const w of plan.windows)
    if (!best || w.used_percent > best.used_percent) best = w;
  return best;
}

export interface CodexChip {
  /** "1%", or "limit" when the plan is used up. */
  figure: string;
  /** "30d". */
  mark: string;
  share: number;
  limit: boolean;
  /** Two short lines, numbers first (memory tooltips-two-short-lines). */
  tip: string;
  /** For the dial's label. */
  label: string;
}

/** The top bar chip, or null when there is nothing to show (no reading, no window). */
export function codexChip(
  plan: CodexPlan | null,
  nowMs: number = Date.now(),
): CodexChip | null {
  if (!plan) return null;
  const w = tightest(plan);
  if (!w) return null;
  const when = resetClock(w.resets_at, nowMs);
  const others = plan.windows
    .filter((x) => x !== w)
    .map((x) => `${x.label} ${x.used_percent}%`);
  const first = plan.limit_reached
    ? `ChatGPT limit reached${when ? ` · resets ${when}` : ""}`
    : `ChatGPT ${w.label} ${w.used_percent}%${when ? ` · resets ${when}` : ""}`;
  const second = [
    ...others,
    plan.plan ? `${plan.plan} plan` : null,
    "account-wide",
  ]
    .filter(Boolean)
    .join(" · ");
  return {
    figure: plan.limit_reached ? "limit" : `${w.used_percent}%`,
    mark: shortLabel(w),
    share: plan.limit_reached ? 1 : Math.min(w.used_percent, 100) / 100,
    limit: plan.limit_reached,
    tip: `${first}\n${second}`,
    label: `ChatGPT ${w.label} window ${w.used_percent}%`,
  };
}

export interface CodexRailRow {
  /** "30 days", capitalised for the rail: "30 days", "Week", "5 hours". */
  name: string;
  percent: number;
  resets: string | null;
  full: boolean;
}

/** The right rail's rows, shortest window first. */
export function codexRailRows(
  plan: CodexPlan | null,
  nowMs: number = Date.now(),
): CodexRailRow[] {
  if (!plan) return [];
  return plan.windows.map((w) => ({
    name: w.label.charAt(0).toUpperCase() + w.label.slice(1),
    percent: w.used_percent,
    resets: resetClock(w.resets_at, nowMs),
    full: w.used_percent >= 100,
  }));
}
