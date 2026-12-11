import { describe, expect, it } from "vitest";
import { sumGhost } from "./sumAnswer";
import { LINES_1249 } from "./typedMath1249.fixture";

// Item 1249: his `SE = √((25/20) + 36/16) =` was answered 3.5 (the √ ignored).
describe("item 1249: the sum answer", () => {
  it("the sum answer reads √ and ^ (SE = √((25/20) + 36/16) = → 1.87…)", () => {
    expect(sumGhost("SE = √((25/20) + 36/16) =")).toBe(" 1.87082869338697");
    expect(sumGhost("2^10 + 1 =")).toBe(" 1025");
    expect(sumGhost("-2^2 =")).toBe(" -4");
  });
  it.each(["x^2 + 3 =", "x^ (2 + 3) =", "3! + 2 =", "a_1 + 2 =", "sin(30) + 1 =", "∛8 + 1 ="])("no answer when glued to what it cannot read: %s", (t) =>
    expect(sumGhost(t)).toBeNull());
});

/** A reference evaluation, separate from the parser: √ and ^ rewritten for JS. */
function reference(expr: string): number {
  let s = expr.replace(/[×·]/g, "*").replace(/÷/g, "/").replace(/[−–]/g, "-").replace(/\^/g, "**");
  s = s.replace(/√\(/g, "Math.sqrt(").replace(/√(\d+(?:\.\d+)?)/g, "Math.sqrt($1)");
  return Function(`"use strict"; return (${s});`)() as number;
}
describe("item 1249: the sum answer is right or absent, on every corpus line ending in =", () => {
  const lines = [
    ...LINES_1249.map((l) => l.t).filter((t) => /=\s?$/.test(t)),
    "SE = √((25/20) + 36/16) =", "2^50/2^12=", "1 - 0.3^5 =", "√16.5 =", "1.96 * 15/√25 =", "(3-0)^2 + (4-0)^2 =",
    "1 - (0.7)^3 =", "0.9^3 * (0.1) =", "√0.5*(0.5)/100 =", "2 ^ 3 ^ 2 =", "b. 2GB/4KB which is 2^31/2^12=",
  ];
  it.each(lines)("%s", (t) => {
    const g = sumGhost(t);
    if (g === null) return;
    const expr = /([0-9.,+\-−–*×·÷/^√() \t]+)=\s?$/.exec(t)![1].replace(/,/g, "").trim();
    expect(Number(g.trim().replace(/,/g, ""))).toBeCloseTo(reference(expr), 10);
  });
});
