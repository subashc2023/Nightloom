import { describe, expect, it } from "vitest";
import { findTypedMath } from "./typedMath";
import { faithful } from "./typedMath";
import { LINES_1249 } from "./typedMath1249.fixture";
import { scoreAll, scoreLine } from "./typedMath1249.score";

// Item 1249: his own typed maths (215 lines) + 31 generated stats variants (1249b), hand-labelled. Measured before
// the fix (nightshift 6d91e743): 100/190 found (52.6%), 1 false positive; 1249b: 213/217 (98.2%), 1.
describe("item 1249: his typed maths, as a corpus", () => {
  const r = scoreAll();
  it("recall ≥ 90%, false positives not above before (1)", () => {
    expect(r.recall).toBeGreaterThanOrEqual(0.9);
    expect(r.fp).toBeLessThanOrEqual(1);
  });
  // Every line: what it finds is right (no prose turned into maths), and a
  // miss is only one of the known ones (each with its reason in the report).
  const KNOWN_MISSES = new Set([
    "C4. P(J or S) = 50+35-20 = 65. P(neither) = 0.35. P(S | J) = P(S^J) / P(J) which is P(S) + P(J) - P(S or J) / P(J)",
    "wait why is aX standard deviation √a^2 var^2 instead of just like √a*var^2.",
    "surely you could just find the original population std using the same std/√n equation",
    "T(n) = aT(n/b) + (n work)",
  ]);
  for (const line of LINES_1249)
    it(line.t, () => {
      const s = scoreLine(line);
      expect(s.fp.map((f) => f.src).filter((f) => f !== "i/j")).toEqual([]);
      if (!KNOWN_MISSES.has(line.t)) expect(s.missed).toEqual([]);
      // Every suggestion shows every symbol he typed, in his order.
      for (const sp of s.spans.filter((x) => !x.bare && !x.close)) expect(faithful(sp.src, sp.tex), sp.src).toBe(true);
    });
});

describe("item 1249: his reports, 2026-12-10", () => {
  const got = (t: string) => findTypedMath(t).map((s) => [s.src, s.tex]);
  it("the colon stays: H_0 : mu_A - mu_B = 0", () =>
    expect(got("H_0 : mu_A - mu_B = 0")).toEqual([["H_0 : mu_A - mu_B = 0", "H_{0} : \\mu_{A} - \\mu_{B} = 0"]]));
  it("one formula, one span: after an accepted part", () =>
    expect(got("$H_{a} : \\mu_{A}$ ≠ μ_B")).toEqual([["$H_{a} : \\mu_{A}$ ≠ μ_B", "H_{a} : \\mu_{A} \\ne \\mu_{B}"]]));
  it("1.5 / √n, (σ/√n), H_a > 4min", () => {
    expect(got("the SE is 1.5 / √n")).toEqual([["1.5 / √n", "\\frac{1.5}{\\sqrt{n}}"]]);
    expect(got("z = (x̄ - μ) / (σ/√n)")[0][1]).toContain("\\sqrt{n}");
    expect(got("H_a > 4min.")).toEqual([["H_a > 4", "H_{a} > 4"]]);
  });
  it("a suggestion that would lose a symbol is not offered", () => {
    expect(faithful("H_0 : mu_A", "H_{0} \\mu_{A}")).toBe(false);
    expect(faithful("X ~ Y", "X ~ Y")).toBe(false);
    expect(faithful("Binom(5, 0.7)", "B \\in o m (5, 0.7)")).toBe(false);
  });
});
