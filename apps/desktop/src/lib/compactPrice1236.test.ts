import { describe, expect, it } from "vitest";
import { compactPrice, compactPriceLabel, compactPriceTip } from "./compactPrice";
import { COMPACT_TIP } from "./compactCc.svelte";

const rates = { read: 0.5, write: 10, from: "t" };
const facts = { compactions: 4, ledger_usd: 0.4, next_tokens: 12_000, measured_turns: 1 };

describe("1236: Compact shows a measured price", () => {
  it("is the median ledger cost plus the next send's write at the neighbours' rate", () => {
    const p = compactPrice(facts, rates)!;
    expect(p.next).toBeCloseTo(0.12);
    expect(p.total).toBeCloseTo(0.52);
    expect(compactPriceLabel("Compact", p, false)).toBe("Compact (≈ $0.52)");
  });
  it("says a plain Compact under three compactions, without rates, or while running", () => {
    expect(compactPrice({ ...facts, compactions: 2 }, rates)).toBeNull();
    expect(compactPrice({ ...facts, ledger_usd: null }, rates)).toBeNull();
    expect(compactPrice(facts, null)).toBeNull();
    expect(compactPrice(null, rates)).toBeNull();
    expect(compactPriceLabel("Compact", null, false)).toBe("Compact");
    expect(compactPriceLabel("Compacting…", compactPrice(facts, rates), true)).toBe("Compacting…");
  });
  it("tooltip: two short lines, numbers first; the plain tip without a price", () => {
    const tip = compactPriceTip(compactPrice(facts, rates), COMPACT_TIP);
    const lines = tip.split("\n");
    expect(lines).toEqual(["Summary ≈ $0.40 + next send ≈ $0.12", "Median of your last 4 compactions"]);
    for (const l of lines) expect(l.length).toBeLessThanOrEqual(44);
    expect(compactPriceTip(null, COMPACT_TIP)).toBe(COMPACT_TIP);
  });
});
