import { describe, expect, it } from "vitest";
// Item 839: typing (and attaching) never shrinks the dial.
import { columnAtRest as atRest, dialSize as dial } from "./newChatPage";
describe("columnAtRest (839)", () => {
  it("takes the box's growth past its least height out of the column", () => {
    expect(atRest(400, 230, 60)).toBe(230);
    expect(atRest(400, 60, 60)).toBe(400);
  });
  it("is the measured column before a measure or with no growth", () => {
    expect(atRest(400, 0, Infinity)).toBe(400);
    expect(atRest(400, 100, Infinity)).toBe(400);
    expect(atRest(400, 100, 200)).toBe(400);
  });
  it("keeps the dial's size from 1 line to a full box at 1440 × 900", () => {
    const pane = 736;
    const rest = 120; // the column with an empty box
    const sizes = [60, 83, 130, 222, 232].map((slot) => dial(pane, atRest(rest - 60 + slot, slot, 60) + 58 + 52));
    expect(new Set(sizes).size).toBe(1);
  });
});

// Item 1046 (his bug, 2026-11-30): the page opened with his 8-line draft
// already in the box, and the dial came up at a third of its size — 839's
// least-seen box height started at the tall box. The rest height now comes
// from the box's geometry as it stands.
import { slotAtRest, slotRestHeight } from "./newChatPage";

/** A composer slot as the DOM has it: a textarea `boxH` tall (one line is
 *  23.25 + 2 + 2 px, the floating box's 15.5 px × 1.5 and its padding, to a
 *  whole 27 px as the box's scrollHeight is) and
 *  an attachment strip `stripH` tall with an 8 px margin under it. */
function fakeSlot(boxH: number, stripH = 0) {
  const style = (lineHeight: string, pad: string, margin = "0px") =>
    ({ lineHeight, fontSize: "15.5px", paddingTop: pad, paddingBottom: pad, borderTopWidth: "0px", borderBottomWidth: "0px", marginTop: "0px", marginBottom: margin, display: "block" }) as unknown as CSSStyleDeclaration;
  const box = { tagName: "TEXTAREA", getBoundingClientRect: () => ({ height: boxH }), querySelector: () => null, s: style("23.25px", "2px") };
  const strip = { getBoundingClientRect: () => ({ height: stripH }), s: style("normal", "0px", "8px") };
  const slot = {
    querySelector: (sel: string) => (sel.startsWith("textarea") ? box : null),
    querySelectorAll: () => (stripH > 0 ? [strip] : []),
  } as unknown as Element;
  const styleOf = (e: Element) => (e as unknown as { s: CSSStyleDeclaration }).s;
  return { slot, styleOf };
}
const ONE_LINE = 27;
/** The slot with an empty box: the card's chrome (row, padding) and one line. */
const SLOT_EMPTY = 34 + ONE_LINE;
/** The page's own rule (Welcome.svelte): the dial on the column at rest. */
function pageDial(pane: number, colEmpty: number, boxH: number, stripH = 0): number {
  const slotH = SLOT_EMPTY + (boxH - ONE_LINE) + (stripH > 0 ? stripH + 8 : 0);
  const colH = colEmpty - SLOT_EMPTY + slotH;
  const { slot, styleOf } = fakeSlot(boxH, stripH);
  const rest = slotRestHeight(slot, slotH, styleOf);
  return dial(pane, atRest(colH, slotH, rest) + 58 + 52);
}

describe("the box at rest from its geometry (1046)", () => {
  it("takes the text's growth past one line and the strip out of the slot", () => {
    expect(slotAtRest(240, 200, 27.25, 0)).toBeCloseTo(67.25);
    expect(slotAtRest(61.25, 27.25, 27.25, 0)).toBe(61.25);
    expect(slotAtRest(130, 27.25, 27.25, 68.75)).toBeCloseTo(61.25);
    expect(slotAtRest(0, 200, 27.25, 0)).toBe(0);
  });
  it("sizes the dial with his 8-line draft open exactly as with an empty box, at 1000 × 748 and 1440 × 900", () => {
    for (const pane of [584, 736]) {
      const empty = pageDial(pane, 300, ONE_LINE);
      const draft = pageDial(pane, 300, 200); // 8 lines: the floating box's 200 px cap
      expect(empty).toBeGreaterThan(0);
      expect(draft).toBe(empty);
      expect(pageDial(pane, 300, 200, 60)).toBe(empty); // and with attachments
    }
  });
  it("still never shrinks the dial as he types", () => {
    const sizes = [27, 50, 74, 120, 167, 200].map((b) => pageDial(736, 300, b));
    expect(new Set(sizes).size).toBe(1);
  });
  it("still drops the dial to 0 on a short window, draft or not", () => {
    expect(pageDial(480, 300, ONE_LINE)).toBe(0);
    expect(pageDial(480, 300, 200)).toBe(0);
  });
});
