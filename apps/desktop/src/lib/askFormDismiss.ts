/**
 * Item 1056, blocker 2407 (default "build the X, with the call answered 'dismissed by user' so the hook never
 * blocks"): the AskUserQuestion form's X — the turn-end question card's X (1032) on the question a RUNNING turn
 * asks (main chat, asides, phone).
 *
 * The form is a live tool call: the turn (or the aside's answer) is parked on it, its hook waiting up to an hour.
 * So hiding the card alone would leave the turn parked. The X folds the card to 1032's line ("1 question dismissed
 * · show") and, after the Undo window, answers the call with `FORM_DISMISSED_REASON` — the deny the form's Skip
 * sends, in words that say he dismissed it — so the hook returns and the turn goes on. Show or Undo inside the window
 * brings the card back, half-typed answers and all, and nothing is sent. Pure (no Svelte), so the Mac's card and the
 * phone page share it; each keeps its own drawn state through `onChange`.
 */

/** What the model reads as the call's result when he dismisses the form. */
export const FORM_DISMISSED_REASON =
  "the user dismissed this question without answering; do not ask it again — carry on and decide yourself";

/** Item 923's stay for a toast with an action: the call is answered when it ends. */
export const FORM_UNDO_MS = 12_000;

export interface FormDismisser {
  /** Fold the form `id`; `send` answers its call once the window passes (unless Show/Undo first). */
  dismiss(id: string, send: () => void): void;
  /** Show / Undo: back, nothing sent. False when the answer already went (the call is closed). */
  undo(id: string): boolean;
  /** Whether `id` is folded and its answer not yet sent. */
  waiting(id: string): boolean;
}

export function makeFormDismisser(
  onChange: (id: string, dismissed: boolean) => void,
  ms: number = FORM_UNDO_MS,
  timers: {
    set: (fn: () => void, ms: number) => unknown;
    clear: (h: unknown) => void;
  } = { set: (fn, t) => setTimeout(fn, t), clear: (h) => clearTimeout(h as ReturnType<typeof setTimeout>) },
): FormDismisser {
  const live = new Map<string, unknown>();
  return {
    dismiss(id, send) {
      const had = live.get(id);
      if (had !== undefined) timers.clear(had);
      onChange(id, true);
      live.set(
        id,
        timers.set(() => {
          live.delete(id);
          send();
        }, ms),
      );
    },
    undo(id) {
      const h = live.get(id);
      if (h === undefined) return false;
      timers.clear(h);
      live.delete(id);
      onChange(id, false);
      return true;
    },
    waiting(id) {
      return live.has(id);
    },
  };
}
