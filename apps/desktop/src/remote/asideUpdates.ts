/**
 * Item 1265 (his decision 2026-12-14), the phone's half: a pinned aside holds
 * the main chat where it branched; the main chat's replies since go in only
 * when he ticks "add main chat updates" on the message he sends (per message,
 * off by default). The away server marks the rows of the thread the next
 * question continues (`next`) with how many replies it could add (`updates`)
 * and their rough size (`updates_tokens`) — `serve.rs` `mark_next_thread`.
 */
import { ratesFromWire, type CacheRatesWire } from "../lib/cachePrice";
// The window's own label and tip (Worker A's `lib/asideUpdates.ts`), so the two read the same.
import { MID_TURN_NOTE, updatesLabel as windowLabel } from "../lib/asideUpdates";

export interface NextUpdates {
  /** Main-chat replies the next question could add. */
  count: number;
  /** Their rough size, in tokens. */
  tokens: number;
}

interface MarkedRow {
  next?: boolean;
  updates?: number;
  updates_tokens?: number;
}

/** What the next question could add, or null when there is nothing new (or
 *  the host does not say: a Mac host, an older server). */
export function nextUpdates(list: readonly unknown[] | null | undefined): NextUpdates | null {
  if (!Array.isArray(list)) return null;
  for (const raw of list) {
    if (!raw || typeof raw !== "object") continue;
    const r = raw as MarkedRow;
    if (r.next !== true) continue;
    const count = typeof r.updates === "number" && Number.isFinite(r.updates) ? r.updates : 0;
    if (count <= 0) return null;
    const tokens = typeof r.updates_tokens === "number" && Number.isFinite(r.updates_tokens) ? Math.max(0, r.updates_tokens) : 0;
    return { count, tokens };
  }
  return null;
}

/** Whether the host pinned the thread the next question continues — its
 *  own session holds the thread, so nothing of it is re-sent (1266's carry
 *  is 0). */
export function nextIsPinned(list: readonly unknown[] | null | undefined): boolean {
  return Array.isArray(list) && list.some((r) => !!r && typeof r === "object" && (r as MarkedRow).next === true);
}

/** The tick's label: `+ main chat updates · 5 replies · ≈ $0.04` — the
 *  price their tokens cost written at the aside model's rate; without rates,
 *  the count alone (the window's `updatesLabel`). */
export function updatesLabel(u: NextUpdates, rates: CacheRatesWire | null | undefined): string {
  return windowLabel(u.count, u.tokens, u.tokens > 0 ? ratesFromWire(rates) : null);
}

/** Item 1265: the line under a pinned answer opened while a main turn ran (the window's). */
export const MID_TURN_TIP = MID_TURN_NOTE;
