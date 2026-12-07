import { describe, expect, it } from "vitest";
import katex from "katex";
import { findTypedMath } from "./typedMath";

// Item 1208 (his bug, 2026-12-06: "why doesnt this math format gang"): `log_2(10)` after prose stayed
// plain text — a function with an index or a power before its argument read as one unknown word.
const one = (text: string) => findTypedMath(text).map((s) => [s.src, s.tex]);

describe("item 1208: a function with an index or a power before its argument", () => {
  const cases: [string, string, string][] = [
    ["what is log_2(10)", "log_2(10)", "\\log_{2}(10)"],
    ["what is log_2(10) roughly", "log_2(10)", "\\log_{2}(10)"],
    ["so log_b(x) is", "log_b(x)", "\\log_{b}(x)"],
    ["and log_e(x) too", "log_e(x)", "\\log_{e}(x)"],
    ["take log_(10)(x)", "log_(10)(x)", "\\log_{10}(x)"],
    ["so ln(x) here", "ln(x)", "\\ln(x)"],
    ["the term sin^2(x)", "sin^2(x)", "\\sin^{2}(x)"],
    ["inverse sin^(-1)(x)", "sin^(-1)(x)", "\\sin^{- 1}(x)"],
    ["log_10(1000) = 3", "log_10(1000) = 3", "\\log_{10}(1000) = 3"],
  ];
  for (const [text, src, tex] of cases)
    it(text, () => {
      expect(one(text)).toEqual([[src, tex]]);
      expect(() => katex.renderToString(tex, { throwOnError: true })).not.toThrow();
    });
  it("a brace index typed without its backslash wraps upright: log_{10}(100)", () => {
    expect(one("compute log_{10}(100)")).toEqual([["log_{10}(100)", "\\log_{10}(100)"]]);
  });
  it("\\log_{10} as typed stays as typed", () => {
    expect(one("\\log_{10}")).toEqual([["\\log_{10}", "\\log_{10}"]]);
  });
});

describe("item 1208: prose and code stay out", () => {
  for (const text of [
    "log_level(x)",
    "cos_sim(a, b)",
    "exp_backoff(3)",
    "what's log2(10)",
    "the sin^2 term",
    "call `log_2(x)` in the code",
    "set_value(x) then go",
    "I logged in(at noon)",
  ])
    it(text, () => expect(one(text)).toEqual([]));
});
