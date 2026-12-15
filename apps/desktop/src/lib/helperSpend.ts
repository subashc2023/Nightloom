/**
 * Blocker 2694 (item 1216): what the helpers a reply called spent, on its
 * cost chip. The backend records a `helper_spend` event after the turn's
 * last reply (every engine; an aside's answer carries the same runs). The
 * chip adds the OpenRouter dollars to the reply's cost and counts the
 * helpers; its hover names the parts. Pure: the Mac footer, the aside
 * transcript and the phone's reply line all read it.
 */
import type { SessionEvent } from "./types";

export interface HelperRun {
  engine: string;
  model?: string | null;
  /** OpenRouter's bill-scale dollars; absent on a plan-quota helper. */
  usd?: number | null;
  input: number;
  cached: number;
  output: number;
  write?: boolean;
}

export interface HelperSum {
  /** The paid runs' dollars; null when none was paid. */
  usd: number | null;
  paid: number;
  plan: number;
  /** The plan runs' tokens, in + out (`input` includes cached). */
  planTokens: number;
  runs: number;
}

export function helperSum(runs: readonly HelperRun[] | null | undefined): HelperSum | null {
  if (!runs || runs.length === 0) return null;
  let usd: number | null = null;
  let paid = 0;
  let plan = 0;
  let planTokens = 0;
  for (const r of runs) {
    if (typeof r.usd === "number" && Number.isFinite(r.usd)) {
      usd = (usd ?? 0) + r.usd;
      paid++;
    } else {
      plan++;
      planTokens += (r.input ?? 0) + (r.output ?? 0);
    }
  }
  return { usd, paid, plan, planTokens, runs: runs.length };
}

/** The reply's cost with its helpers' dollars; undefined when neither has one. */
export function withHelpers(cost: number | null | undefined, runs: readonly HelperRun[] | null | undefined): number | undefined {
  const s = helperSum(runs);
  if (cost == null && s?.usd == null) return undefined;
  return (cost ?? 0) + (s?.usd ?? 0);
}

function money(c: number): string {
  return c > 0 && c < 0.01 ? `$${c.toFixed(4)}` : `$${c.toFixed(2)}`;
}

function tokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1000) return `${Math.round(n / 1000)}k`;
  return String(n);
}

/** The chip's count after the cost: " · 2 helpers"; "" with none. */
export function helperCount(runs: readonly HelperRun[] | null | undefined): string {
  const s = helperSum(runs);
  return s ? ` · ${s.runs} helper${s.runs === 1 ? "" : "s"}` : "";
}

/** The hover's helper part, numbers first, at most two short lines; null with none. */
export function helperTip(runs: readonly HelperRun[] | null | undefined): string | null {
  const s = helperSum(runs);
  if (!s) return null;
  const lines: string[] = [];
  if (s.usd != null) lines.push(`${money(s.usd)} of it: ${s.paid} OpenRouter helper${s.paid === 1 ? "" : "s"}`);
  if (s.plan > 0) lines.push(`${tokens(s.planTokens)} tokens: ${s.plan} plan helper${s.plan === 1 ? "" : "s"}, no $`);
  return lines.join("\n");
}

/**
 * The runs recorded for the reply that ends at log index `last`: the
 * `helper_spend` events after it, up to the next message either way.
 */
export function helpersAfter(events: readonly SessionEvent[], last: number): HelperRun[] {
  const out: HelperRun[] = [];
  for (let i = last + 1; i < events.length; i++) {
    const e = events[i];
    if (!e || e.event === "user_message" || e.event === "assistant_message") break;
    if (e.event === "helper_spend") out.push(...e.runs);
  }
  return out;
}

/**
 * The Mac transcript's half (`transcript/logic.svelte.ts`): a
 * `helper_spend` event joins the footer of the last reply before it, never
 * one past his message. Returns whether a reply took it.
 */
export function joinLastReply(
  items: { kind: string; footer?: { helpers?: HelperRun[] } | null }[],
  runs: readonly HelperRun[],
): boolean {
  for (let k = items.length - 1; k >= 0; k--) {
    const it = items[k];
    if (it.kind === "user") return false;
    if (it.kind === "assistant" && it.footer) {
      it.footer = { ...it.footer, helpers: [...(it.footer.helpers ?? []), ...runs] };
      return true;
    }
  }
  return false;
}
