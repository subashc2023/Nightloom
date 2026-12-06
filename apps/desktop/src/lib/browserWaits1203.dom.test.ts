// @vitest-environment happy-dom
/*
 * Item 1203 (a bug he reported: "i dont see any browser bro where is it"): a reply opened a sign-in page in
 * Claude's browser and ended on a question, so no message used the browser and item 557's rule hid the chip —
 * his only way to the page. The chip now shows while the browser is live and the chat waits on him; 557 holds
 * otherwise.
 */
import { beforeEach, describe, expect, it } from "vitest";
import "./asides.svelte";
import { app } from "./state.svelte";
import { applyStatus, chipShown, dismissChip, resetBrowsers } from "./claudeBrowser.svelte";
import { chatWaitsOnHim } from "./browserWaits.svelte";
import { dismissAsk, dismissedAsks } from "./askDismiss.svelte";
import chipSrc from "./ClaudeBrowserChip.svelte?raw";
import classicSrc from "./ClaudeBrowserChipClassic.svelte?raw";
import composerSrc from "./Composer.svelte?raw";

const CHAT = "chat-1203";
const LIVE = { live: true, url: "https://www.pensive.com/login", title: "Log in", held_by: "model" as const, width: 1280, height: 800, pages: 1 };
const Q = "Tell me once you're logged in";
const ASKS = `The sign-in page is open.

<ask>
${Q}
- I'm logged in
- Skip it
</ask>`;

function events(reply: string) {
  return [
    { event: "user_message", text: "log in to pensive", at: "2026-12-06T21:40:00Z" },
    { event: "assistant_message", blocks: [{ type: "text", text: reply }], at: "2026-12-06T21:45:00Z" },
  ] as never;
}

beforeEach(() => {
  localStorage.clear();
  for (const k of Object.keys(dismissedAsks)) delete dismissedAsks[k];
  resetBrowsers();
  app.view = "chat";
  app.activeSessionId = CHAT;
  app.busy = false;
  app.pendingApprovals = [];
  app.events = [] as never;
  // The reply used the browser, then ended: live, kept for its logins, no message using it.
  applyStatus(CHAT, { ...LIVE, in_use: true });
  applyStatus(CHAT, { ...LIVE, in_use: false });
});

describe("item 1203: the browser chip while the chat waits on him", () => {
  it("a live browser whose chat ends on a question card: the chip shows", () => {
    app.events = events(ASKS);
    expect(chatWaitsOnHim(CHAT)).toBe(true);
    expect(chipShown(CHAT, chatWaitsOnHim(CHAT))).toBe(true);
  });

  it("an approval card open in the chat counts as waiting", () => {
    app.events = events("Opening the page.");
    app.pendingApprovals = [{ id: "r1", name: "Bash", input: {}, effect: "mutating", chat: CHAT }] as never;
    expect(chipShown(CHAT, chatWaitsOnHim(CHAT))).toBe(true);
  });

  it("557 kept: no card, no question, no message using the browser → no chip", () => {
    app.events = events("Done — the page is read.");
    expect(chatWaitsOnHim(CHAT)).toBe(false);
    expect(chipShown(CHAT, chatWaitsOnHim(CHAT))).toBe(false);
  });

  it("a question he dismissed (the card's X) waits on nothing", () => {
    app.events = events(ASKS);
    dismissAsk(CHAT, { question: Q, options: ["I'm logged in", "Skip it"] }, 1);
    expect(chatWaitsOnHim(CHAT)).toBe(false);
  });

  it("the browser closed after its idle time: no chip, waiting or not", () => {
    app.events = events(ASKS);
    applyStatus(CHAT, { ...LIVE, live: false, in_use: false });
    expect(chipShown(CHAT, chatWaitsOnHim(CHAT))).toBe(false);
  });

  it("his Dismiss of this browser's offer still holds", () => {
    app.events = events(ASKS);
    dismissChip(CHAT);
    expect(chipShown(CHAT, true)).toBe(false);
  });

  it("another chat's question does not show this chat's chip", () => {
    app.events = events(ASKS);
    expect(chatWaitsOnHim("other-chat")).toBe(false);
  });

  it("both chips (Jarvis and Classic) take `waiting`, and the composer passes it for the chat and the aside", () => {
    for (const src of [chipSrc, classicSrc]) expect(src).toContain("chipShown(chat, waiting)");
    expect(composerSrc).toContain("waiting={chatWaitsOnHim(app.activeSessionId)}");
    expect(composerSrc).toContain("waiting={asideWaitsOnHim(app.activeSessionId, aside)}");
  });
});
