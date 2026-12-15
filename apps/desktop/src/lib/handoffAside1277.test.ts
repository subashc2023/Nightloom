import { describe, expect, it } from "vitest";
import { Marked } from "marked";
import { handoffTag, plainHandoffs } from "./handoffTag";
import logicSource from "./assistantMessage/logic.svelte.ts?raw";

// Item 1277: an aside never hands off — a `<handoff>` block a model writes
// in an aside is drawn as plain text, never the "Next chat's prompt" card.
const md = new Marked();
md.use(handoffTag);
const card = (s: string) => (md.parse(s) as string).includes("handoff-card");

describe("plainHandoffs (item 1277)", () => {
  it("turns a tagged block into its plain text, so no card is drawn", () => {
    const reply = "Not building it in this chat.\n\n<handoff>\nGoal: build the thing.\nRead HANDOFF.md first.\n</handoff>\n";
    expect(card(reply)).toBe(true);
    const plain = plainHandoffs(reply);
    expect(card(plain)).toBe(false);
    expect(plain).not.toContain("<handoff>");
    expect(plain).toContain("Goal: build the thing.");
    expect(plain).toContain("Not building it in this chat.");
  });
  it("turns item 583's fenced fallback under a hand-off heading into text too", () => {
    const reply = "## Hand-off prompt\n\n```\nGoal: carry on.\n```\n";
    expect(card(reply)).toBe(true);
    const plain = plainHandoffs(reply);
    expect(card(plain)).toBe(false);
    expect(plain).toContain("Goal: carry on.");
  });
  it("leaves a reply with no hand-off as it was", () => {
    const reply = "Plain answer.\n\n```js\nx()\n```\n";
    expect(plainHandoffs(reply)).toBe(reply);
  });
  it("is what a reply drawn in an aside goes through", () => {
    expect(logicSource).toMatch(/runFrom\?\.aside \? plainHandoffs\(/);
  });
});
