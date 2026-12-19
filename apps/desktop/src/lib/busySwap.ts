import { usd } from "./cachePrice";

/**
 * Item 1271: the busy-stretch card's words. Rust decides (`nightloom_service::busy_stretch`: a chat or pinned aside
 * at ≥ 250k whose stretch has had 5 sends past the floor) and makes the summary in the background; the card shows only
 * once it is ready. These are its pure rules, shared by the Mac composer (chat and aside) and the phone.
 */

/** The backend's `busy_stretch::Figures`. */
export interface BusyFigures {
  context: number;
  sends: number;
  /** The summary's measured cost — already spent when the card shows. */
  ledger_usd: number;
  /** The next send's write of the smaller cache. */
  rewrite_usd: number;
  seed_tokens: number;
  /** Requests per send at his pace. */
  pace: number;
  save_per_send: number;
  payback_sends: number;
}

/** The backend's `busy_stretch::Offer`. */
export interface BusyOffer {
  chat: string;
  thread: string | null;
  figures: BusyFigures;
}

/** One key per card: the chat, or the chat and its pinned aside's thread. */
export function offerKey(chat: string, thread?: string | null): string {
  return thread ? `${chat}\u0000${thread}` : chat;
}

function k(tokens: number): string {
  return `${Math.round(tokens / 1000)}k`;
}

/** The card's title: where the chat is and what the click does. */
export function swapTitle(f: BusyFigures, aside = false): string {
  // Item 1355: the swap no longer waits on this card — his next message goes out on the summary.
  return `${aside ? "Aside" : "Chat"} at ${k(f.context)}, ${f.sends} sends this stretch — your next message continues from a summary`;
}

/** The card's figures, one short line: the saving first. */
export function swapDetail(f: BusyFigures): string {
  if (f.save_per_send <= 0) return `summary ${usd(f.ledger_usd)}`;
  const back = f.payback_sends <= 1 ? "pays back next send" : `pays back in ${f.payback_sends} sends`;
  return `saves ≈ ${usd(f.save_per_send)}/send · ${back}`;
}

/** The tooltip: two short lines, numbers first (memory tooltips-two-short-lines). */
export function swapTip(f: BusyFigures): string {
  const swap = f.ledger_usd + f.rewrite_usd;
  return `Swap ≈ ${usd(swap)}: summary ${usd(f.ledger_usd)} (made) + rewrite ${usd(f.rewrite_usd)}\nThen ≈ ${usd(f.save_per_send)} less a send at ${f.pace.toFixed(1)} requests a send`;
}

/** The accept button's tooltip. */
export const SWAP_GO_TIP = "Swap now, as Compact does (your next message would)\nUndo is on the divider; your draft stays";
/** The dismiss button's tooltip. */
export const SWAP_NOT_NOW_TIP = "Keep the full chat\nNo swap until a new stretch";

/** What the window says when a busy-stretch swap went in (the open chat's names where Undo is). */
export function swapDoneToast(chatTitle: string | null): string {
  if (chatTitle === null) return "Continued from the summary — Undo is on the divider";
  return `“${chatTitle}” continued from the summary — Undo is on its divider`;
}

/** Item 1355: the toast when his send swapped the summary in (its Undo takes the chat back to the full one). */
export function swapAtSendToast(chatTitle: string | null): string {
  if (chatTitle === null) return "Your message went out on the summary (chat over 250k) — Undo goes back to the full chat";
  return `“${chatTitle}”: your message went out on the summary (over 250k) — Undo goes back to the full chat`;
}

/** Hold the card's place while a click is in flight, so a second click does nothing. */
export function canAct(offer: BusyOffer | null | undefined, acting: boolean): boolean {
  return !!offer && !acting;
}

/** The backend's `busy_stretch::SWAP_AT`: under it no card can show, so the phone does not ask. */
export const SWAP_AT = 250_000;

/** The newest reply's context (input + output) in a log — the phone's "could a card show" test; 0 with none. */
export function newestContext(events: readonly { event: string; usage?: { input_tokens: number; output_tokens: number } | null }[]): number {
  for (let i = events.length - 1; i >= 0; i--) {
    const e = events[i];
    if (e.event === "assistant_message" && e.usage) return e.usage.input_tokens + e.usage.output_tokens;
  }
  return 0;
}
