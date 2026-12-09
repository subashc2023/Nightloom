/*
 * Item 1234 (mock round, 2026-12-08): where "Chats kept warm now" (item 913) shows besides Settings.
 * His words: "gang so i can only see if it i go into settings??? im never gonna even see it then bro".
 * The mock round shows three placements; the harness switches `at` per tab. Once he picks one, this
 * becomes that one placement and the switch goes.
 *   settings — today: Settings → Claude Code → Keeping caches warm only
 *   pill     — A: a "N warm" read-out in the sidebar's foot; a click opens the list as a menu
 *   section  — B: a foldable "Warm now" section at the top of the sidebar, one row per chat
 *   card     — C: a "Kept warm" panel on Home's Watching view
 */
import { clockTime, type KeepWarmStatus } from "../keepWarm";

export type KeepersPlace = "settings" | "pill" | "section" | "card";
export const keepersPlace = $state<{ at: KeepersPlace }>({ at: "settings" });

const FOLD_KEY = "nightloom.warmNow.folded";
function readFold(): boolean {
  try {
    return localStorage.getItem(FOLD_KEY) === "1";
  } catch {
    return false;
  }
}
/** B's fold, kept across launches (every view keeps its state). */
export const warmNowFold = $state<{ folded: boolean }>({ folded: readFold() });
export function setWarmNowFold(folded: boolean): void {
  warmNowFold.folded = folded;
  try {
    localStorage.setItem(FOLD_KEY, folded ? "1" : "0");
  } catch {
    // no storage: the fold lasts the session
  }
}

/** "cold in 42 min", "cold in 2 h 5 min" — the short words a row has room for. */
export function coldIn(s: KeepWarmStatus, now: number): string {
  const min = Math.max(0, Math.round(((s.warm_until_ms as number) - now) / 60_000));
  if (min < 60) return `cold in ${min} min`;
  const h = Math.floor(min / 60);
  const m = min % 60;
  return `cold in ${h} h${m ? ` ${m} min` : ""}`;
}

/** The row's tooltip: when it goes cold, its hold, its spend — two short lines. */
export function coldTip(s: KeepWarmStatus): string {
  const hold = s.hold_hours != null ? ` · held ${s.hold_hours} h` : "";
  const p = s.spent;
  const spend = p.pings > 0 ? `${p.pings} ping${p.pings === 1 ? "" : "s"}${p.cost_usd > 0 ? ` ≈ $${p.cost_usd.toFixed(2)}` : ""}` : "no pings yet";
  return `Warm until ${clockTime(s.warm_until_ms as number)}${hold}\n${spend}`;
}
