/**
 * Item 1050 (his bug, 11:39 PM Nov 30: "I don't see any notifs on the phone options"): the ☰ drawer has a
 * Notifications row that opens a sheet holding PushRow (it stays in the settings sheet too), and in Safari the
 * row says to add the page to the Home Screen first.
 */
import { describe, expect, it } from "vitest";
import remoteSrc from "./Remote.svelte?raw";
import pushRowSrc from "./PushRow.svelte?raw";
import { pushSupport, supportWords } from "./push";
import { keptSheet } from "./schemeReload";

describe("notifications from the drawer (item 1050)", () => {
  it("offers a Notifications row in the drawer that opens its own sheet with the switch", () => {
    const at = remoteSrc.indexOf("<div class=\"drawer-menu\" data-drawer-menu>");
    const menu = remoteSrc.slice(at, remoteSrc.indexOf("</div>", at));
    expect(menu).toContain('data-act="notifications" onclick={openPush}');
    expect(remoteSrc).toMatch(/\{:else if sheet === "push"\}\s*<PushRow hosts=\{pushHosts\} \/>/);
    // Still under the settings sheet's look, as before.
    expect(remoteSrc).toMatch(/\{:else if sheet === "rail"\}[\s\S]{0,300}<PushRow hosts=\{pushHosts\} \/>/);
    // A reload on the sheet comes back to it.
    expect(remoteSrc).toMatch(/case "push":\s*openPush\(\);/);
    expect(keptSheet("push")).toBe("push");
  });

  it("in Safari on an iPhone says to add it to the Home Screen first, and the row shows that line", () => {
    const safari = pushSupport({ secure: true, worker: true, push: false, notification: false, standalone: false, ios: true });
    expect(safari).toBe("needs-home-screen");
    expect(supportWords(safari)).toMatch(/^Add to Home Screen first: Share → Add to Home Screen, then open Nightloom from its icon/);
    // PushRow shows the words in place of the switch whenever there are any.
    expect(pushRowSrc).toMatch(/\{#if words\}\s*<small class="pr-small" data-push="unavailable">\{words\}<\/small>/);
  });
});
