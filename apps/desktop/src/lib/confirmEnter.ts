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
 * - the confirm button is disabled (busy, or a tick box not yet ticked).
 */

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
  if (!card || !confirm || confirm.disabled) return false;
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
  e.stopPropagation();
  confirm!.click();
}
