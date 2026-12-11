import { describe, expect, it } from "vitest";
import katex from "katex";
import { findTypedMath } from "./typedMath";

// Item 1167 (his bug, 2026-12-04): six lines of algebra in the box with Math on; only line 3's tail
// ("5 - 5x <= 1.05") converted. The token reader saw "0.5x", "-4.5x", "-3.95", "0.05(10" and "3.95/4.5"
// (protected as a path) as words, so each line was plain — or, on line 3, half wrapped after the word.
const LINES = [
  "0.95 * 1 + 0.05(10 * x + (1-x)*100) <= 2",
  "0.95 + 0.5x + 5(1-x) <= 2",
  "0.5x + 5 - 5x <= 1.05",
  "-4.5x + 5 <= 1.05",
  "-4.5x <= -3.95",
  "x >= 3.95/4.5",
];

describe("item 1167: his six lines", () => {
  it("each line is one formula, whole, and KaTeX renders it", () => {
    const text = LINES.join("\n");
    const spans = findTypedMath(text);
    expect(spans.map((s) => s.src)).toEqual(LINES);
    for (const s of spans) {
      expect(text.slice(s.from, s.to)).toBe(s.src);
      expect(() => katex.renderToString(s.tex, { throwOnError: true })).not.toThrow();
    }
  });
  it("line 3 is never half a line", () => {
    expect(findTypedMath("0.5x + 5 - 5x <= 1.05").map((s) => s.src)).toEqual(["0.5x + 5 - 5x <= 1.05"]);
  });
  it("the symbols typed for <= and >= (item 1166) read the same", () => {
    expect(findTypedMath("x ≥ 3.95/4.5").map((s) => s.tex)).toEqual(["x \\ge \\frac{3.95}{4.5}"]);
    expect(findTypedMath("-4.5x ≤ -3.95").map((s) => s.src)).toEqual(["-4.5x ≤ -3.95"]);
  });
  it("a full stop after the formula stays outside it; leading spaces too", () => {
    expect(findTypedMath("  0.5x + 5 <= 2.").map((s) => s.src)).toEqual(["0.5x + 5 <= 2"]);
  });
});

describe("item 1167: prose is not swept in", () => {
  const whole = (line: string) => findTypedMath(line).some((s) => s.src === line);
  it.each([
    "I think x-ray in 3 - 4 days",
    "meet at 5 - 6pm = ok",
    "see 12/04 and x = 3",
    "the answer is x = 3.",
    "x = 3, so y = 2",
    "1 - 2",
    // test-change: "T(n) = 2T(n/2) + n" is now one formula, whole (item 1249).
    "c. use 3 - 4 cups",
    "C++ = 3",
    "i++ < 10",
  ])("%s", (line) => {
    expect(whole(line)).toBe(false);
  });
});
