import { usd, type ChipRates } from "./cachePrice";

/**
 * Item 1236 (blocker 2596, his "sure. as long as it's been measured so that
 * that changes over time"): the cache-cold bar's `Compact (≈ $X)`. X is
 * measured, never assumed: the median ledger cost of the newest compactions
 * logged here (`compact_telemetry::price_facts`, which reads
 * `telemetry/compact`) plus the next message's write of the compacted, smaller
 * cache — its median size, priced at the write rate the bar's neighbours use
 * (the model the next send goes to). Under three logged compactions, or with no
 * rates for that model, the button says a plain "Compact".
 */

/** The backend's `compact_telemetry::PriceFacts`. */
export interface PriceFacts {
  compactions: number;
  ledger_usd: number | null;
  next_tokens: number | null;
  measured_turns: number;
}

/** The backend's `PRICE_MIN`. */
export const PRICE_MIN = 3;

export interface CompactPrice {
  ledger: number;
  next: number;
  total: number;
  /** Done compactions the medians came from. */
  from: number;
}

/** The price, or null when there is no measured figure to show. */
export function compactPrice(f: PriceFacts | null | undefined, rates: ChipRates | null | undefined): CompactPrice | null {
  if (!f || !rates || f.compactions < PRICE_MIN || f.ledger_usd == null || f.next_tokens == null) return null;
  const next = (f.next_tokens * rates.write) / 1e6;
  return { ledger: f.ledger_usd, next, total: f.ledger_usd + next, from: f.compactions };
}

/** The button's words: `Compact (≈ $0.31)`, or `label` as is (`Compact`, `Compacting…`). */
export function compactPriceLabel(label: string, p: CompactPrice | null, running: boolean): string {
  return p && !running ? `${label} (≈ ${usd(p.total)})` : label;
}

/** Two short lines, numbers first (item 776's rule); without a price, `fallback`. */
export function compactPriceTip(p: CompactPrice | null, fallback: string): string {
  if (!p) return fallback;
  return `Summary ≈ ${usd(p.ledger)} + next send ≈ ${usd(p.next)}\nMedian of your last ${p.from} compactions`;
}
