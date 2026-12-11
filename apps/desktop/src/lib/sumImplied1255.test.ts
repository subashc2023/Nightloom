// Item 1255 (his report 2026-12-11): `ME = 1.71(0.24)=` offered no answer — implied multiplication.
import { describe, expect, it } from "vitest";
import { evalSum, sumGhost } from "./sumAnswer";

describe("1255: implied multiplication in the sum answer", () => {
  it("answers his line", () => {
    expect(sumGhost("ME = 1.71(0.24)=")).toBe("0.4104");
  });
  it("reads a number or ) before ( or √, and ) before a number, as ×", () => {
    expect(evalSum("2(3)")).toBe(6);
    expect(evalSum("(2)(3)")).toBe(6);
    expect(evalSum("(2)3")).toBe(6);
    expect(evalSum("2√9")).toBe(6);
    expect(evalSum("1 + 2(3)^2")).toBe(19);
    expect(evalSum("6/2(3)")).toBe(9);
  });
  it("two bare numbers are still no sum", () => {
    expect(evalSum("2 3")).toBeNull();
  });
});
