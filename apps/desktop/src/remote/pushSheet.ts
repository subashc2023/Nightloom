/**
 * Item 1050 (his bug, 11:39 PM Nov 30: "I don't see any notifs on the phone options"): the ☰ drawer's
 * Notifications row and the sheet it opens, holding PushRow (the switch stays in the settings sheet too).
 * `Remote.svelte` draws the row from [`NOTIFICATIONS_ROW`] and opens the sheet with [`pushOpened`]; a reload on
 * the sheet comes back to it (`schemeReload.ts`'s `keptSheet`).
 */

/** The sheet's name in `Remote.svelte`'s `sheet` state. */
export const PUSH_SHEET = "push" as const;

/** The drawer row: always offered; on Safari the sheet says to add the page to the Home Screen first. */
export const NOTIFICATIONS_ROW = { act: "notifications", label: "Notifications" } as const;

/** The page's state once the row is pressed: the drawer closes and the notifications sheet opens, short. Pure. */
export function pushOpened(): { drawer: false; sheetTall: false; sheet: typeof PUSH_SHEET } {
  return { drawer: false, sheetTall: false, sheet: PUSH_SHEET };
}
