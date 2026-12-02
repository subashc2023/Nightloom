/*
 * Item 1080: an `<ask>` block with the next message's text glued right after `</ask>` (no line break — the live
 * segment joined two assistant messages across a subagent's hand-back) rendered as one run-on paragraph. The REAL
 * reply renderer (markdown.ts) on his message's shape.
 */
import { describe, expect, it } from "vitest";
import { Marked } from "marked";
import { askTag, extractAsk } from "./askTag";

const glued =
  "7. **Test arms.**\n\n<ask>\nShould I make the two small repo fixes now?\n- Yes, make both fixes\n- No, leave the repo as it is for now\n</ask>The researcher has reviewed your method.";

describe("1080: a question block followed straight by more text", () => {
  const md = new Marked();
  md.use(askTag);
  it("is still the question box, and the text after it is its own paragraph", () => {
    const html = md.parse(glued) as string;
    expect(html).toContain('<div class="nl-ask">');
    expect(html).toContain("<li>Yes, make both fixes</li>");
    expect(html).toContain("<li>No, leave the repo as it is for now</li>");
    expect(html).toMatch(/<p>The researcher has reviewed your method\.<\/p>/);
    expect(html).not.toContain("<ask>");
  });
  it("the question is still read from it", () => {
    expect(extractAsk(glued)).toEqual({
      question: "Should I make the two small repo fixes now?",
      options: ["Yes, make both fixes", "No, leave the repo as it is for now"],
    });
  });
  it("a block that ends its line is unchanged", () => {
    const ok = glued.replace("</ask>The", "</ask>\n\nThe");
    expect(md.parse(ok)).toBe(md.parse(glued));
  });
});
