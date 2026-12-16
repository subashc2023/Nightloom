import { describe, expect, it } from "vitest";
import playwrightSource from "./PlaywrightCard.svelte?raw";
import promptSource from "./ApprovalPrompt.svelte?raw";

/*
 * Nightshift item 743: the Mac's Playwright card gets "Not now — carry on", the same words, hover text and
 * `later` reply as ApprovalPrompt's call cards (approvalLater743.test.ts covers resolveApproval("later") itself).
 */
describe("743: Not now — carry on on the Mac's Playwright card", () => {
  it("the card carries the button, sending `later` through its own decide (the note routed like Allow)", () => {
    const buttons = playwrightSource.match(/<button[^>]*data-act="later"[^>]*onclick=\{\(\) => decide\("later"\)\}>Later<\/button>/g) ?? [];
    expect(buttons.length).toBe(1);
  });

  it("it is off once the card is answered, like the other three", () => {
    expect(playwrightSource).toMatch(/data-act="later" disabled=\{done\}/);
  });

  it("same hover text as the approval card's", () => {
    // 1323b/1323c: the Playwright card names the chat's engine (`${who}`); on a Claude chat it reads as the prompt's.
    const tipOf = (src: string) =>
      (src.match(/const LATER_TIP = "([^"]+)";/)?.[1] ?? src.match(/const LATER_TIP = \$derived\(`([^`]+)`\);/)?.[1])?.replace("${who}", "Claude");
    expect(tipOf(playwrightSource)).toBeDefined();
    expect(tipOf(playwrightSource)).toBe(tipOf(promptSource));
  });
});
