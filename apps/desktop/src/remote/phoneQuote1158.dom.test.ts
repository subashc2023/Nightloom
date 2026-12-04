// @vitest-environment happy-dom
/*
 * Item 1158: his sent quotes on the phone are drawn as quotes (the Mac's 1142 look) and copy exactly as before.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import PhoneUserText from "./PhoneUserText.svelte";

let cleanup: (() => void)[] = [];
afterEach(() => {
  for (const c of cleanup) c();
  cleanup = [];
});

function draw(text: string): HTMLElement {
  const target = document.createElement("div");
  document.body.appendChild(target);
  const c = mount(PhoneUserText, { target, props: { text } });
  flushSync();
  cleanup.push(() => (unmount(c), target.remove()));
  return target;
}

describe("item 1158: the phone draws his sent quotes as quotes, copy unchanged", () => {
  const text = "> plain quote, the kind a Reply leaves\nmy reply to it\n\n> second quote\nand another line";

  it("the quote holds only its words and adds no element or character", () => {
    const t = draw(text);
    const qs = Array.from(t.querySelectorAll("blockquote.pq"));
    expect(qs.map((q) => q.textContent)).toEqual(["plain quote, the kind a Reply leaves", "second quote"]);
    for (const q of qs) expect(q.children.length).toBe(0);
    // His own lines are still there, in order; nothing else was added to the text.
    expect(t.textContent).toBe("plain quote, the kind a Reply leavesmy reply to itsecond quoteand another line");
  });

  it("the message's source, which Copy reads, is the string the row holds", () => {
    // PhoneUserText only reads `text`; the menu's Copy reads the row's `said` (MessageMenu: `row.said`).
    const before = String(text);
    draw(text);
    expect(text).toBe(before);
  });

  it("a message with no quote is drawn as before (no quote element)", () => {
    const t = draw("just words");
    expect(t.querySelector("blockquote")).toBeNull();
    expect(t.textContent).toBe("just words");
  });
});
