/**
 * Item 1056 (blocker 2407): the Mac's folded AskUserQuestion forms, by approval id — kept outside the card so a
 * re-mount (a chat switch and back, the aside's card re-drawn) still shows the folded line, not the form.
 * The rules: `askFormDismiss.ts`.
 */
import { makeFormDismisser } from "./askFormDismiss";

export const formDismissed = $state({ ids: {} as Record<string, true> });

export const formDismisser = makeFormDismisser((id, on) => {
  if (on) formDismissed.ids[id] = true;
  else delete formDismissed.ids[id];
});

export function isFormDismissed(id: string): boolean {
  return formDismissed.ids[id] === true;
}
