/**
 * Item 1130 (his words: "in this screen and other confirmation cards pressing
 * enter should jus click discard"): Enter on a confirmation card presses its
 * confirm button. One rule for every card (ConfirmDialog — 27 call sites —
 * DisableDialog, RevertDialog; RewindDialog keeps its own Enter, item 1087).
 *
 * Bound in the capture phase on the window, so a message box still focused
 * behind the scrim never also takes the Enter (a send, or a newline).
 *
 * Enter does NOT confirm when:
 * - an IME composition is active (Enter commits the composition);
 * - Shift/⌘/Ctrl/Alt is held, or the key is auto-repeating;
 * - focus is in a text field that is part of the card (Enter is its own);
 * - focus is on another button or link inside the card (Enter presses that
 *   one, as the browser does — Tab to Cancel, Enter cancels);
 * - the confirm button is disabled (busy, or a tick box not yet ticked);
 * - the card is hidden (a kept tab behind another) or another card is open
 *   over it (only the top card acts), or the Enter was already taken.
 */

/**
 * The open cards, oldest first (review of 1130, 2026-12-03). Two cards can be
 * open at once (the aside-discard card, then ⌘Q's quit card over it); every
 * card listens on the window, so without this one Enter confirmed both. Only
 * the newest card he can see acts. A card joins with `use:confirmCard`.
 */
const cards: HTMLElement[] = [];

/** Svelte action: put a card on the stack while it is mounted. */
export function confirmCard(node: HTMLElement): { destroy(): void } {
  cards.push(node);
  return {
    destroy() {
      const i = cards.lastIndexOf(node);
      if (i >= 0) cards.splice(i, 1);
    },
  };
}

/** A card he cannot see: detached, inside an inert (kept, behind) tab, or hidden. */
export function cardHidden(card: HTMLElement): boolean {
  if (!card.isConnected) return true;
  if (card.closest("[inert]")) return true;
  const cv = (card as HTMLElement & { checkVisibility?: () => boolean }).checkVisibility;
  if (typeof cv === "function" && cv.call(card) === false) return true;
  if (typeof getComputedStyle === "function") {
    for (let el: HTMLElement | null = card; el; el = el.parentElement) {
      const st = getComputedStyle(el);
      if (st.display === "none") return true;
      if (el === card && st.visibility === "hidden") return true;
    }
  }
  return false;
}

/** The newest visible card on the stack, if any. */
export function topCard(): HTMLElement | null {
  for (let i = cards.length - 1; i >= 0; i--) if (!cardHidden(cards[i])) return cards[i];
  return null;
}

/** A focused element that takes typed text. */
export function isTextField(el: Element | null): boolean {
  if (!el) return false;
  if (el instanceof HTMLElement && el.isContentEditable) return true;
  const tag = el.tagName;
  if (tag === "TEXTAREA" || tag === "SELECT") return true;
  if (tag !== "INPUT") return false;
  const type = ((el as HTMLInputElement).type || "text").toLowerCase();
  return !["checkbox", "radio", "button", "submit", "reset", "range", "color", "file", "image"].includes(type);
}

/**
 * Whether this keydown should press the card's confirm button. `card` is the
 * dialog element; `confirm` the button Enter presses.
 */
export function confirmOnEnter(e: KeyboardEvent, card: HTMLElement | null | undefined, confirm: HTMLButtonElement | null | undefined): boolean {
  if (e.key !== "Enter") return false;
  if (e.isComposing || e.keyCode === 229) return false;
  if (e.shiftKey || e.metaKey || e.ctrlKey || e.altKey || e.repeat) return false;
  if (e.defaultPrevented) return false;
  if (!card || !confirm || confirm.disabled) return false;
  if (cardHidden(card)) return false;
  // Stacked cards: only the top one acts (a card not on the stack acts alone).
  if (cards.includes(card) && topCard() !== card) return false;
  const at = (typeof document !== "undefined" ? document.activeElement : null) ?? (e.target instanceof Element ? e.target : null);
  if (at && card.contains(at)) {
    if (isTextField(at)) return false;
    if (at !== confirm && (at.tagName === "BUTTON" || at.tagName === "A")) return false;
  }
  return true;
}

/** The capture-phase handler: press the confirm button, and keep the Enter from anything behind the card. */
export function pressConfirmOnEnter(e: KeyboardEvent, card: HTMLElement | null | undefined, confirm: HTMLButtonElement | null | undefined): void {
  if (!confirmOnEnter(e, card, confirm)) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  confirm!.click();
}
