import { describe, expect, it } from "vitest";
import katex from "katex";
import { findTypedMath } from "./typedMath";
import { sumGhost } from "./sumAnswer";

// Item 1152 (his bug, 2026-12-04): "b. 2GB/4KB which is 2^31/2^12=" stayed plain
// while "c. 2^31/2^12 = 2^19" on its own line converted. The prose before it was
// never the cause: an "=" at the end of a formula — glued ("2^12=") or spaced
// ("2^12 =") — dropped the formula as "half a formula", and a glued "=2^19"
// with no letter in it failed the compact-expression rule.
const got = (text: string) => findTypedMath(text).map((s) => [s.src, s.tex]);

describe("item 1152: his three lines", () => {
  it("a. a power after prose", () => {
    expect(got("a. physical add is like 2^31 so 31")).toEqual([["2^31", "2^{31}"]]);
  });
  it("b. a fraction of powers after prose and units, ending in a glued =", () => {
    expect(got("b. 2GB/4KB which is 2^31/2^12=")).toEqual([["2^31/2^12=", "\\frac{2^{31}}{2^{12}} ="]]);
  });
  it("b. with its answer half typed: the formula before the = is offered", () => {
    expect(got("b. 2GB/4KB which is 2^50/2^12=2^")).toEqual([["2^50/2^12", "\\frac{2^{50}}{2^{12}}"]]);
  });
  it("c. the whole-line formula still converts", () => {
    expect(got("c. 2^31/2^12 = 2^19")).toEqual([["2^31/2^12 = 2^19", "\\frac{2^{31}}{2^{12}} = 2^{19}"]]);
  });
  // 1249: the sum answer now reads ^, so these lines get their (correct) answer; the bar waits only while it shows and
  // offers the formula after Tab or Escape (sumMathBar1135.dom.test.ts, the 1249 block).
  it("the sum ghost answers these lines correctly (2^31/2^12 = 524288)", () => {
    for (const l of ["b. 2GB/4KB which is 2^31/2^12=", "b. 2GB/4KB which is 2^31/2^12 =", "2^31/2^12="]) expect(sumGhost(l)?.trim()).toBe("524288");
  });
});

describe("item 1152: the class — a formula after prose on its line is offered like a whole line", () => {
  const frac = "\\frac{2^{31}}{2^{12}}";
  const cases: [string, [string, string][]][] = [
    ["b. 2GB/4KB which is 2^31/2^12", [["2^31/2^12", frac]]],
    ["b. 2GB/4KB which is 2^31/2^12 =", [["2^31/2^12 =", `${frac} =`]]],
    ["b. 2GB/4KB which is 2^31/2^12=2^19", [["2^31/2^12=2^19", `${frac} = 2^{19}`]]],
    ["b. 2GB/4KB which is 2^31/2^12 = 2^19", [["2^31/2^12 = 2^19", `${frac} = 2^{19}`]]],
    ["1. so the page count is 2^31/2^12 = 524288", [["2^31/2^12 = 524288", `${frac} = 524288`]]],
    ["- which is 2^31/2^12=?", [["2^31/2^12=", `${frac} =`]]],
    ["2^31/2^12=", [["2^31/2^12=", `${frac} =`]]],
    ["so it is x^2/y^2=", [["x^2/y^2=", "\\frac{x^{2}}{y^{2}} ="]]],
    ["so it is x^2=", [["x^2=", "x^{2} ="]]],
    ["and then f(x)=", [["f(x)=", "f(x) ="]]],
    ["the limit is e^(i pi) =", [["e^(i pi) =", "e^{i \\pi} ="]]],
    ["a. 2^10=1024 bytes", [["2^10=1024", "2^{10} = 1024"]]],
    // "= prose": the formula is offered, the "=" stays his text.
    ["the cost is n^2 = too slow", [["n^2", "n^{2}"]]],
  ];
  for (const [line, want] of cases) it(line, () => expect(got(line)).toEqual(want));
  it("every one renders in KaTeX", () => {
    for (const [line] of cases) for (const s of findTypedMath(line)) expect(() => katex.renderToString(s.tex, { throwOnError: true })).not.toThrow();
  });
});

describe("item 1152: still plain", () => {
  for (const line of [
    "the ratio is 2GB/4KB",
    "set x = true",
    "so x =",
    "DEBUG=true",
    "set DEBUG=",
    "pass key=value pairs",
    "x^2==y",
    "16*4=",
    "a. the answer =",
    // test-change: item 1249 reads "T(n) = 2T(n/2) + n" and "x^2 = 2T(n/2)" whole
    // (typedMath1249.test.ts); the rule they stood for — never half-wrapped — holds.
  ])
    it(line, () => expect(got(line)).toEqual([]));
});
