// Item 1254 (his report 2026-12-11): `$H_0: \mu = $ claim` rendered raw — a space just inside a `$`.
// Plain TeX inside wins; money with spaces stays text.
import { describe, expect, it } from "vitest";
import { findMath } from "./math";

const spans = (s: string) => findMath(s).map((m) => s.slice(m.from, m.to));

describe("1254: a space just inside $…$ when the inside is plainly TeX", () => {
  it("renders the cases models write", () => {
    expect(spans("| $H_0: \\mu = $ claim |")).toEqual(["$H_0: \\mu = $"]);
    expect(spans("so $ \\bar{x} - \\mu_0$ over SE")).toEqual(["$ \\bar{x} - \\mu_0$"]);
    expect(spans("df is $n^2 $ here")).toEqual(["$n^2 $"]);
  });
  it("keeps money as text", () => {
    expect(spans("between $5 and $10")).toEqual([]);
    expect(spans("it costs $5 or so, maybe $ 7")).toEqual([]);
    expect(spans("save $100 and $200$300")).toEqual([]);
  });
});
