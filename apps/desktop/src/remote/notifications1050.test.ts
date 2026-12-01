/**
 * Item 1050 (his bug, 11:39 PM Nov 30: "I don't see any notifs on the phone options"): the ☰ drawer has a
 * Notifications row that opens a sheet holding PushRow (it stays in the settings sheet too), and in Safari the
 * sheet says to add the page to the Home Screen first. The logic lives in `pushSheet.ts`, `schemeReload.ts`
 * and `push.ts`, which `Remote.svelte` and `PushRow.svelte` use (item 980: no source-text tests).
 */
import { describe, expect, it } from "vitest";
import { pushSupport, supportWords } from "./push";
import { NOTIFICATIONS_ROW, PUSH_SHEET, pushOpened } from "./pushSheet";
import { keptSheet } from "./schemeReload";

describe("notifications from the drawer (item 1050)", () => {
  it("offers a Notifications row that closes the drawer and opens its own sheet", () => {
    expect(NOTIFICATIONS_ROW).toEqual({ act: "notifications", label: "Notifications" });
    expect(pushOpened()).toEqual({ drawer: false, sheetTall: false, sheet: PUSH_SHEET });
    // A reload on the sheet comes back to it.
    expect(keptSheet(PUSH_SHEET)).toBe(PUSH_SHEET);
  });

  it("in Safari on an iPhone says to add it to the Home Screen first", () => {
    const safari = pushSupport({ secure: true, worker: true, push: false, notification: false, standalone: false, ios: true });
    expect(safari).toBe("needs-home-screen");
    expect(supportWords(safari)).toMatch(/^Add to Home Screen first: Share → Add to Home Screen, then open Nightloom from its icon/);
    // The Home Screen app can subscribe: no words, so PushRow shows the switch.
    expect(supportWords(pushSupport({ secure: true, worker: true, push: true, notification: true, standalone: true, ios: true }))).toBeNull();
  });
});
