// Item 1256 (his report 2026-12-11): `√((9^2/36) + 12^2/36)=` swapped into a formula with the `=` inside it, and
// no answer was offered. The formula's TeX is read back as a sum; the answer goes inside the closing `$`.
import { describe, expect, it } from "vitest";
import { sumFromTex, sumGhostAt } from "./sumAnswer";
import { applyTypedMath, findTypedMath } from "./typedMath";

const swapped = (t: string) => applyTypedMath(t, findTypedMath(t), t.length).text;

describe("1256: the sum answer after typed maths swapped the line", () => {
  it("answers his line as the box holds it after the swap", () => {
    const box = swapped("√((9^2/36) + 12^2/36)=");
    expect(box.endsWith("=$")).toBe(true);
    expect(sumGhostAt(box)).toEqual({ text: " 2.5", back: 1 });
  });
  it("skips a label before the last = and keeps his spacing", () => {
    expect(sumGhostAt("$\\text{SE} = \\sqrt{(\\frac{25}{20}) + \\frac{36}{16}} =$")).toEqual({ text: " 1.87082869338697", back: 1 });
  });
  it("reads \\frac, \\sqrt, powers, \\left \\right, \\cdot", () => {
    expect(sumFromTex("\\left(\\frac{1}{2}\\right) \\cdot 4^{2} =")).toBe("(((1)/(2))) × 4^(2)");
  });
  it("no sum: a bare value, a variable, an unknown command, a plain = line unchanged", () => {
    expect(sumGhostAt("$5 =$")).toBeNull();
    expect(sumGhostAt("$x + 1 =$")).toBeNull();
    expect(sumGhostAt("$\\alpha + 1 =$")).toBeNull();
    expect(sumGhostAt("2 + 3 =")).toEqual({ text: " 5", back: 0 });
  });
});
