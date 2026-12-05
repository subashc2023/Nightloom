/**
 * Item 1121 wave 2: the ChatGPT plan's usage, drawn where Claude's plan gauges are — the top bar's chip and the
 * right rail's "Plan use" — while the rail is on ChatGPT. Pure: a reading (`api.codexPlanUsage`) → what each
 * surface shows. Each window is named by its own length (a free plan has one 30-day window, measured live
 * 2026-12-04), never assumed to be Claude's five hours and week.
 */
import type { CodexPlan, CodexPlanWindow } from "./api";
import type { WindowPace } from "./types";
import { resetClock } from "./usageFigures";
import { MIN_CHECKS, WARN_PCT, paceWhen } from "./pace";
import { dialWindow, type DialFigures } from "./planDials";

/**
 * Item 1182: the open chat's engine's own plan — ChatGPT's (`app.codexPlan`) or Gemini's (`app.geminiPlan`), the
 * same shape — with the name the surfaces say; null on a Claude chat (its own gauges) or with no reading.
 */
export interface EnginePlan {
  engine: "codex" | "gemini";
  /** "ChatGPT", "Gemini". */
  name: string;
  plan: CodexPlan;
}

export function enginePlan(
  engine: string | null | undefined,
  plans: { codexPlan: CodexPlan | null; geminiPlan?: CodexPlan | null },
): EnginePlan | null {
  if (engine === "codex" && plans.codexPlan) return { engine, name: "ChatGPT", plan: plans.codexPlan };
  if (engine === "gemini" && plans.geminiPlan) return { engine, name: "Gemini", plan: plans.geminiPlan };
  return null;
}

/** Item 1182: a window's pace in a few words, numbers first, as Claude's hover line (`pace.ts` `paceLine`):
 *  `80% at Thu 9:00 AM · empty at Fri 2:00 PM`, `~12% at reset`, `learning pace (3 of 10)`; null without one. */
export function enginePaceLine(p: WindowPace | null | undefined, nowMs: number): string | null {
  if (!p) return null;
  if (!p.ready) return `learning pace (${p.backtest.checks} of ${MIN_CHECKS[p.window] ?? 10})`;
  const parts: string[] = [];
  if (p.pct >= WARN_PCT) parts.push(`past ${WARN_PCT}%`);
  else if (p.at80_ms != null) parts.push(`${WARN_PCT}% at ${paceWhen(p.at80_ms, nowMs)}`);
  if (p.at100_ms != null) parts.push(`empty at ${paceWhen(p.at100_ms, nowMs)}`);
  else parts.push(`~${Math.round(p.end_pct)}% at reset`);
  return parts.join(" · ");
}

/** `30 days` → `30-day`, `5 hours` → `5-hour`, `week` → `weekly`: the reset's adjective. */
export function resetAdjective(label: string): string {
  if (label === "week") return "weekly";
  if (label === "day") return "daily";
  const m = /^(\d+) (day|hour|minute)s$/.exec(label);
  return m ? `${m[1]}-${m[2]}` : label;
}

/** The window the new-chat dial's slow hand tracks: the shortest with a reset, and its length in ms. */
export function handWindow(p: EnginePlan | null): { used: number; resetsAt: string; windowMs: number; name: string } | null {
  if (!p) return null;
  const w = p.plan.windows.find((x) => x.resets_at && (x.minutes ?? 0) > 0);
  if (!w || !w.resets_at || !w.minutes) return null;
  return { used: w.used_percent, resetsAt: w.resets_at, windowMs: w.minutes * 60_000, name: `${p.name} ${resetAdjective(w.label)} window` };
}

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
  name: string = "ChatGPT",
): CodexChip | null {
  if (!plan) return null;
  const w = tightest(plan);
  if (!w) return null;
  const when = resetClock(w.resets_at, nowMs);
  const others = plan.windows
    .filter((x) => x !== w)
    .map((x) => `${x.label} ${x.used_percent}%`);
  const first = plan.limit_reached
    ? `${name} limit reached${when ? ` · resets ${when}` : ""}`
    : `${name} ${w.label} ${w.used_percent}%${when ? ` · resets ${when}` : ""}`;
  // Item 1182: the window's pace leads the second line (numbers first).
  const second = [
    plan.limit_reached ? null : enginePaceLine(w.pace, nowMs),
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
    label: `${name} ${w.label} window ${w.used_percent}%`,
  };
}

export interface CodexRailRow {
  /** "30 days", capitalised for the rail: "30 days", "Week", "5 hours". */
  name: string;
  percent: number;
  resets: string | null;
  full: boolean;
  /** Item 1182: its pace in a few words; null with none. */
  pace: string | null;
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
    pace: enginePaceLine(w.pace, nowMs),
  }));
}

/** Item 1182: `/schedule reset` / `/schedule week` on a ChatGPT or Gemini chat: the shortest window's reset, or the
 *  week's (else the longest) — that plan's, never Claude's. */
export function planResetFor(
  p: EnginePlan | null,
  kind: "five_hour" | "seven_day",
): { resetsAt: string | null; plan: { engine: "codex" | "gemini"; name: string } } | null {
  if (!p || p.plan.windows.length === 0) return null;
  const ws = p.plan.windows;
  const w = kind === "five_hour" ? ws[0] : (ws.find((x) => x.minutes === 10_080) ?? ws[ws.length - 1]);
  return { resetsAt: w.resets_at, plan: { engine: p.engine, name: `${p.name} ${resetAdjective(w.label)} reset` } };
}

/** Item 1182: the gauge card's two plan dials for a ChatGPT or Gemini plan — its first two windows (shortest
 *  first), each named by its own length ("30 d", "Week", "5 h"), each with its projected percent at the reset. */
export function engineDials(p: EnginePlan | null, nowMs: number): Pick<DialFigures, "five" | "week" | "names"> {
  if (!p) return { five: null, week: null };
  const [a, b] = p.plan.windows;
  const name = (w: CodexPlanWindow) => {
    const m = shortLabel(w);
    return m === "wk" ? "Week" : m.replace(/^(\d+)([a-z])$/, "$1 $2");
  };
  return {
    five: a ? dialWindow(a.used_percent, a.resets_at, a.pace ?? null, nowMs) : null,
    week: b ? dialWindow(b.used_percent, b.resets_at, b.pace ?? null, nowMs) : null,
    names: { five: a ? name(a) : undefined, week: b ? name(b) : undefined },
  };
}
