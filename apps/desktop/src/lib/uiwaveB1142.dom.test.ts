// @vitest-environment happy-dom
/*
 * UI wave B (items 1140, 1141, 1142) — Jarvis dress, purely visual. His words: 1140 "this doesnt feel jarvis
 * enough"; 1141 "more jarvis look for embedded images."; 1142 "need something that looks good but still copies
 * normally (like is jus a design thing doesnt change functionailty)". These pin that the new marks add no text and
 * change no words, labels, clicks or copied characters.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";


vi.mock("@tauri-apps/api/core", () => ({
  invoke: async () => {
    throw new Error("no backend");
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
// The order the app loads them in (aside1035's): asides first, then the bubble.
await import("./asides.svelte");
const UserBubble = (await import("./UserBubble.svelte")).default;

let cleanup: (() => void)[] = [];
afterEach(() => {
  for (const c of cleanup) c();
  cleanup = [];
});


describe("item 1142: his sent quote's Jarvis look copies exactly as before", () => {
  it("the quote holds only the quoted words — no element or character added — and his lines follow it", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const text = "> plain quote, the kind a Reply leaves\nmy reply to it\n\n> second quote\nand another line";
    const c = mount(UserBubble, { target, props: { text } as never });
    flushSync();
    cleanup.push(() => (unmount(c), target.remove()));
    const qs = Array.from(target.querySelectorAll("blockquote.user-quote"));
    expect(qs.map((q) => q.textContent)).toEqual(["plain quote, the kind a Reply leaves", "second quote"]);
    for (const q of qs) expect(q.children.length).toBe(0);
    expect(target.querySelector(".user-text")!.textContent).toBe(
      "plain quote, the kind a Reply leavesmy reply to itsecond quoteand another line",
    );
  });
});

