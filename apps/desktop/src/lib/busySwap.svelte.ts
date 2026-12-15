/**
 * Item 1271: the busy-stretch cards the window knows — kept in step with Rust's `busy-swap` events (a card up, or
 * gone: a send, Not now, a compaction, an accept from the phone) and read once for a chat as it is shown. His clicks
 * go to Rust (`busy_swap_accept` / `busy_swap_dismiss`); nothing here decides when a card shows.
 */
import { listen } from "@tauri-apps/api/event";
import * as api from "./api";
import { offerKey, type BusyOffer } from "./busySwap";

export const busyOffers = $state<Record<string, BusyOffer>>({});
/** Cards with a click in flight. */
export const busyActing = $state<Record<string, boolean>>({});

/** Record a card (or its going) under its key. */
export function noteOffer(chat: string, thread: string | null, offer: BusyOffer | null): void {
  const key = offerKey(chat, thread);
  if (offer) busyOffers[key] = offer;
  else delete busyOffers[key];
}

/** The card for `chat` (or its pinned aside `thread`), if one is up. */
export function offerFor(chat: string | null | undefined, thread?: string | null): BusyOffer | null {
  return chat ? (busyOffers[offerKey(chat, thread)] ?? null) : null;
}

/** Ask Rust for the card as a chat or aside is shown (an event before this window started is not missed). */
export async function readOffer(chat: string, thread: string | null): Promise<void> {
  try {
    noteOffer(chat, thread, await api.busySwapOffer(chat, thread));
  } catch {
    // Not in the app (a harness), or an older backend: no card.
  }
}

/**
 * His "Continue from summary". The card goes at once (Rust drops it too); `after` re-reads the chat. His draft is
 * never touched: the swap changes the chat's session, not the box.
 */
export async function acceptOffer(chat: string, thread: string | null, toast: (t: string) => void, after: () => Promise<void> | void): Promise<boolean> {
  const key = offerKey(chat, thread);
  if (busyActing[key]) return false;
  busyActing[key] = true;
  try {
    await api.busySwapAccept(chat, thread, "mac");
    noteOffer(chat, thread, null);
    await after();
    return true;
  } catch (e) {
    noteOffer(chat, thread, null);
    toast(`Not swapped: ${String(e)}`);
    return false;
  } finally {
    delete busyActing[key];
  }
}

/** His "Not now": the card goes; Rust drops the summary and logs it. */
export function dismissOffer(chat: string, thread: string | null): void {
  noteOffer(chat, thread, null);
  void api.busySwapDismiss(chat, thread, "mac").catch(() => {});
}

let listening = false;

/** Keep `busyOffers` in step with Rust (once per window). */
export async function listenBusySwap(): Promise<void> {
  if (listening) return;
  listening = true;
  try {
    await listen<{ chat: string; thread: string | null; offer: BusyOffer | null }>("busy-swap", (e) => {
      noteOffer(e.payload.chat, e.payload.thread, e.payload.offer);
    });
  } catch {
    listening = false;
  }
}
