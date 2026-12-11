// @vitest-environment happy-dom
/*
 * Item 1135, review 2 finding 8: the typed-maths bar (item 456) waits only while a sum's answer is on screen in the
 * box. The REAL Composer, mounted, with the sum ghost installed: a formula above and `1 + 1 =` at the caret → the
 * answer shows and the bar waits; he dismisses the answer → the bar comes back (it stayed away before).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
  Object.defineProperty(navigator, "platform", { value: "MacIntel", configurable: true });
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { drafts } = await import("./drafts.svelte");
const { composerFormat } = await import("./composerFormat.svelte");
const { typedMathPrefs } = await import("./typedMathPrefs.svelte");
const { sumAnswers, sumShown } = await import("./sumPrefs.svelte");
const { installSumGhost, shownSum, hideSum } = await import("./sumGhostField");
const Composer = (await import("./Composer.svelte")).default;

let mounted: Record<string, unknown>[] = [];
let off: () => void = () => {};
const swallow = (e: PromiseRejectionEvent) => e.preventDefault?.();

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  composerFormat.on = false;
  typedMathPrefs.on = true;
  sumAnswers.on = true;
  app.asides = [];
  app.connecting = true;
  app.activeSessionId = "chat-A";
  app.toasts = [];
  document.body.innerHTML = "";
  off = installSumGhost(window);
  window.addEventListener("unhandledrejection", swallow as never);
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  off();
  hideSum();
  window.removeEventListener("unhandledrejection", swallow as never);
});

async function settle(ms = 0): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, ms));
  }
  flushSync();
}
const box = () => document.querySelector("textarea[data-own-undo]") as HTMLTextAreaElement;
function type(s: string): void {
  const ta = box();
  ta.focus();
  for (const ch of s) {
    ta.dispatchEvent(new InputEvent("beforeinput", { bubbles: true, cancelable: true, inputType: "insertText", data: ch }));
    const at = ta.selectionStart;
    ta.value = ta.value.slice(0, at) + ch + ta.value.slice(ta.selectionEnd);
    ta.selectionStart = ta.selectionEnd = at + 1;
    ta.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: ch }));
  }
  flushSync();
}

describe("1135: the maths bar comes back once the sum's answer is dismissed", () => {
  it("answer showing: the bar waits; Escape hides the answer: the bar shows", async () => {
    mounted.push(mount(Composer, { target: document.body, props: {} }));
    await settle();
    type("the square root of b^2 - 4ac\n1 + 1 =");
    // The maths offer looks after a pause (600 ms).
    await settle(250);
    expect(shownSum()?.ghost).toBe(" 2");
    expect(sumShown.box).toBe(box());
    expect(document.querySelector(".tm-bar")).toBeNull();
    box().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await settle();
    expect(shownSum()).toBeNull();
    expect(sumShown.box).toBeNull();
    expect(box().value).toBe("the square root of b^2 - 4ac\n1 + 1 =");
    expect(document.querySelector(".tm-bar")).not.toBeNull();
  });
});

describe("1249: a power sum (^ now answered) still gets the maths offer once the answer is dealt with", () => {
  async function start(): Promise<void> {
    mounted.push(mount(Composer, { target: document.body, props: {} }));
    await settle();
    type("b. 2GB/4KB which is 2^31/2^12=");
    await settle(250);
    expect(shownSum()?.ghost.trim()).toBe("524288");
    expect(document.querySelector(".tm-bar")).toBeNull();
  }
  it("Escape: the answer goes, the bar offers the formula", async () => {
    await start();
    box().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await settle(250);
    expect(shownSum()).toBeNull();
    expect(document.querySelector(".tm-bar .tm-src")?.textContent).toContain("2^31/2^12=");
  });
  it("Tab: the answer goes in, the bar offers the whole formula with it", async () => {
    await start();
    box().dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true }));
    await settle(250);
    expect(shownSum()).toBeNull();
    expect(box().value).toMatch(/2\^31\/2\^12= ?524288$/);
    expect(document.querySelector(".tm-bar .tm-src")?.textContent).toMatch(/2\^31\/2\^12= ?524288/);
  });
});
