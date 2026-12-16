/**
 * The phone's limit cards as data (the full review's should-fix 3, item 980): what the chat's card and the aside sheet's
 * card say and do — the Mac's L2 card model (Jarvis) and the Classic card's notes — so tests call this, not read
 * Remote.svelte's text. Remote.svelte draws them.
 */
import { asideContinueWords, clock12, limitCard, phoneLimitPause, resetMs, type Aside, type LimitPauseWire } from "./client";
import type { LimitCard as MacLimitCard } from "../lib/transcriptSource.svelte";

/** When this page first saw each pause (a host before `paused_at` names none) — where the ring's fill starts then. */
export type SeenPauses = Map<string, number>;

function seen(map: SeenPauses, k: string, nowMs: number): number {
  if (!map.has(k)) map.set(k, nowMs);
  return map.get(k) as number;
}

/** The words of the button on the Mac when the phone's Nightloom page is newer than the Mac's. */
export const OLDER_MAC_CONTINUE = "This Mac's Nightloom is older than the phone page: press Continue on the Mac.";

/** Item 1294b/c: the chat's pause as the Mac's L2 card reads it. Continue is the host's own resume (`go`); once set,
 *  the card says when it goes (the phone has no cancel op). `setAt`: the phone's own early Continue (ms), if any. */
export function phoneChatLimitModel(
  p: LimitPauseWire,
  o: { nowMs: number; seen: SeenPauses; setAt?: number | null; missing?: string | null; can: boolean; go: () => void },
): MacLimitCard {
  const lc = limitCard(p, o.nowMs);
  const at = seen(o.seen, `${p.chat}|${String(p.resets_at)}`, o.nowMs);
  const set = o.setAt ?? resetMs(p.resume_at) ?? undefined;
  return {
    // Item 1294c: the Mac's own pause time and stopped agents (a host before them: when this page first saw it).
    pause: phoneLimitPause(p, at),
    label: lc.label,
    scheduled: set ? `will continue at ${clock12(set)}` : null,
    button: lc.button,
    tip: o.missing || "",
    can: o.can,
    go: o.go,
    cancel: () => {},
    // Item 1294: what the host's Continue sends, as the Mac's card shows it (a continue-later's own message).
    ...(p.sends ? { sends: p.sends } : {}),
  };
}

/** Item 1294c: the aside sheet's pause as the Mac's L2 card reads it — Continue is the Mac's aside Continue (1290),
 *  held by the Mac once set. Null while it asks or when no limit stopped it. */
export function phoneAsideLimitModel(
  a: Aside | null,
  o: { nowMs: number; seen: SeenPauses; busy: boolean; online: boolean; go: () => void },
): MacLimitCard | null {
  if (!a?.limit || a.state === "asking") return null;
  const p = a.limit;
  const lc = limitCard(p, o.nowMs);
  const at = seen(o.seen, `aside|${a.chat}|${a.seq}|${String(p.resets_at)}`, o.nowMs);
  const set = a.limitSet ?? resetMs(p.resume_at) ?? undefined;
  return {
    pause: phoneLimitPause(p, at),
    label: lc.label,
    scheduled: set ? `will continue at ${clock12(set)}` : null,
    button: lc.button,
    tip: a.thread === null ? "This aside's thread is not known here\nPress Continue on the Mac" : "",
    can: !o.busy && a.thread !== null && o.online,
    go: o.go,
    cancel: () => {},
    // Item 1294: the words the Mac's aside Continue sends, as the phone shows them while it starts.
    sends: asideContinueWords(p),
  };
}

/** The Classic card's note under its label: when Continue is set, or that an early one waits. `where`: "Mac" or
 *  "away server". */
export function phoneLimitNote(set: number | null | undefined, early: boolean, where: string): string | null {
  if (set) return `Continue is set on the ${where} for ${clock12(set)} — it goes then, never sooner.`;
  if (early) return `Continue now and it waits on the ${where} until the window opens.`;
  return null;
}
