/**
 * "Left it? · kept warm" (nightshift item 1237; his words: "those should especilaly beo nes that the cache is
 * still being saved those are important. and i should be able to turn off the cache being saved from the popup
 * if i realze im done w the chat for the time period"). The corner card's second kind, beside item 771's daily
 * one: a chat whose cache Nightloom is keeping warm (pings scheduled), that he left a while ago. It comes first,
 * it never tucks itself away on a timer — it stays until he answers or the chat goes cold — and it offers
 * *Stop keeping warm*, the same stop as Settings' "Chats kept warm now" (`stopKeeper`).
 *
 * Pure over plain data so the suite can pin every rule; `LeftItCard.svelte` holds the state.
 */
import { isKeeping, isWarm, type KeepWarmStatus } from "./keepWarm";

/** He has been out of the chat this long before it is asked about (the first ping comes ~55 min after the reply). */
export const WARM_AWAY_MS = 15 * 60_000;
/** merge9 review: a chat with no read mark (never recorded, or pruned after a day) cannot show he was back in it;
 *  its answered card is asked again after this long instead of never. */
export const WARM_REASK_UNKNOWN_MS = 24 * 60 * 60_000;

/**
 * The kept-warm chat to ask about now, or null. `leftAt`: when he last had each chat in front (the read marks'
 * `opened`; a chat with none counts as long left). `asked`: when he last answered its card; a chat is asked again
 * only after he has been back in it since. `skip`: running chats and the one in front. The soonest to go cold first.
 */
export function warmPick(
  byChat: Readonly<Record<string, KeepWarmStatus>>,
  now: number,
  skip: ReadonlySet<string>,
  leftAt: (chat: string) => number,
  asked: Readonly<Record<string, number>>,
): KeepWarmStatus | null {
  let best: KeepWarmStatus | null = null;
  for (const s of Object.values(byChat)) {
    if (!s?.chat || skip.has(s.chat) || !isKeeping(s, now)) continue;
    const left = leftAt(s.chat);
    if (now - left < WARM_AWAY_MS) continue;
    const a = asked[s.chat];
    if (a != null && a >= left && !(left === 0 && now - a >= WARM_REASK_UNKNOWN_MS)) continue;
    if (!best || (s.warm_until_ms as number) < (best.warm_until_ms as number)) best = s;
  }
  return best;
}

/** Whether an open kept-warm card still stands: the cache warm, and the chat not in front or running. */
export function warmStands(s: KeepWarmStatus | null | undefined, now: number, skip: ReadonlySet<string>): boolean {
  return !!s && !skip.has(s.chat) && isWarm(s, now);
}

/** Its second line: why it is asked, until when the cache stays, what the pings cost so far. */
export function warmWhy(s: KeepWarmStatus, now: number, clock: (ms: number) => string): string {
  const parts = [`Cache kept warm until ${clock(s.warm_until_ms as number)}`];
  if (!isKeeping(s, now)) parts[0] = `Warm until ${clock(s.warm_until_ms as number)}, no more pings`;
  const p = s.spent;
  if (p && p.pings > 0) parts.push(`${p.pings} ping${p.pings === 1 ? "" : "s"}${p.cost_usd > 0 ? ` ≈ $${p.cost_usd.toFixed(2)}` : ""}`);
  return parts.join(" · ");
}

/** Prune answers for chats no longer kept: the store stays small. */
export function prunedAsked(asked: Readonly<Record<string, number>>, now: number, keepMs = 7 * 86_400_000): Record<string, number> {
  const out: Record<string, number> = {};
  for (const [k, v] of Object.entries(asked)) if (typeof v === "number" && now - v < keepMs) out[k] = v;
  return out;
}
