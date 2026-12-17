/*
 * Item 1332, the review's three chip cases (notes/runner-design/1332-review-report-2026-12-16.md in nightshift-code):
 * a chip's cut never splits a formula `MathText` draws — bare LaTeX included, and a price's `$` does not fool it —
 * and a backtick code span keeps `\(…\)` / `$$…$$` as typed, as his sent message does.
 */
import { describe, expect, it } from "vitest";
import { noteLabel } from "./passageComments";
import { quoteSummary } from "./asideQuote";
import { mathParts } from "./userMath";

const formulas = (s: string) => mathParts(s.replace(/…$/, "")).filter((p) => p.kind === "math").map((p) => (p as { src: string }).src);

describe("1332: the chip's cut", () => {
  it("never cuts inside a bare-LaTeX formula", () => {
    const note = "\\frac{1}{2}+\\frac{3}{4}+\\frac{5}{6}";
    const chip = noteLabel(note, 28);
    // What is kept ends where one of the formulas MathText draws ends (or is the whole note) — never `\fra…`.
    const kept = chip.replace(/…$/, "");
    expect(note.startsWith(kept)).toBe(true);
    let at = 0;
    const ends = new Set<number>([0]);
    for (const p of mathParts(note)) ends.add((at += p.kind === "math" ? p.src.length : p.text.length));
    expect(mathParts(note).some((p) => p.kind === "math"), "the note is maths MathText draws").toBe(true);
    expect(ends.has(kept.length), `cut at ${kept.length}: "${chip}"`).toBe(true);
  });

  it("is not fooled by a price's dollar: the real formula is never split", () => {
    const note = "cost $5 or so, then $\\frac{a}{b}+c$ ok";
    const chip = noteLabel(note, 28);
    // Cut at 28 would land inside `$\frac{a}{b}+c$` (it starts at 20): the cut goes before it.
    expect(chip).toBe("cost $5 or so, then…");
    expect(formulas(chip)).toEqual([]);
  });

  it("keeps a backtick code span's \\(…\\) and $$…$$ as typed", () => {
    expect(quoteSummary("use `\\(x\\)` here", 80, { math: true })).toBe("use `\\(x\\)` here");
    expect(quoteSummary("use `$$y$$` here", 80, { math: true })).toBe("use `$$y$$` here");
    // Outside a code span the chip still puts it inline.
    expect(quoteSummary("then \\(x\\) here", 80, { math: true })).toBe("then $x$ here");
  });
});
