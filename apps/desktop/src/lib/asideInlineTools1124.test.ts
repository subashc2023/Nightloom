// Item 1124: a small aside's box (fit 0/1) showed only ⋯ at every width; slightly bigger (fit 2) it showed every
// tool. Now its line holds as many of the left tools as fit beside ⋯, in the full row's order; the menu the rest.
import { describe, expect, it } from "vitest";
import { INLINE_TOOLS, MIN_TEXT, TOOL_GAP, inlineToolCount, inlineToolRoom, pickShort } from "./asideInlineTools";

// Measured-like widths in compact form: Attach's icon, the model's and effort's short values.
const W = [30, 110, 80];
// ⋯ (30) + Send ▾ (64) + a gap: the line's base before any tool.
const BASE = 100;
const shownAt = (box: number) => inlineToolCount(W, inlineToolRoom(box, BASE));

describe("1124: how many tools the small aside's line holds", () => {
  it("at his card's width (~650 px, his shot) Attach, model and effort all show beside ⋯", () => {
    expect(shownAt(650)).toBe(3);
  });
  it("narrower, a prefix: 440 px holds Attach alone; 560 px Attach and the model", () => {
    expect(shownAt(440)).toBe(1);
    expect(shownAt(560)).toBe(2);
  });
  it("the narrowest card (260 px) keeps its text: no tool, ⋯ holds them all", () => {
    expect(shownAt(260)).toBe(0);
  });
  it("never only ⋯ when one tool fits: a room of exactly the first tool plus its gap shows it", () => {
    expect(inlineToolCount(W, 30 + TOOL_GAP)).toBe(1);
    expect(inlineToolCount(W, 30 + TOOL_GAP - 1)).toBe(0);
  });
  it("a prefix only — a later, narrower tool never jumps an earlier one", () => {
    expect(inlineToolCount([200, 10], 50)).toBe(0);
  });
  it("the text keeps MIN_TEXT", () => {
    expect(inlineToolRoom(BASE + MIN_TEXT + 12, BASE)).toBe(0);
    expect(INLINE_TOOLS).toEqual(["attach", "model", "effort", "drafts"]);
  });
});

describe("1124 review: the line's pickers say which is which", () => {
  it("at their defaults the model and effort pickers no longer both read \"default\"", () => {
    expect(pickShort("model", "default")).toBe("default model");
    expect(pickShort("effort", "default")).toBe("default effort");
    expect(pickShort("model", "default")).not.toBe(pickShort("effort", "default"));
  });
  it("a picked value stays the value alone", () => {
    expect(pickShort("model", "Opus 5.5")).toBe("Opus 5.5");
    expect(pickShort("effort", "medium")).toBe("medium");
  });
});
