/*
 * Item 1352 issue 15 (audit pass 2, p2-06-search-spar.png): in "spare" the highlight of "spar" ended with a gap
 * before "e" — the mark's side padding widened the word. No side padding or margin on a search hit's mark.
 */
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

describe("1352 (15): a search highlight inside a word leaves no gap", () => {
  it(".p2-hit mark has no horizontal padding or margin", () => {
    const css = readFileSync(new URL("./phoneR2.css", import.meta.url), "utf8");
    const rule = css.match(/\.p2-hit mark\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(rule).not.toBe("");
    const pad = rule.match(/padding\s*:\s*([^;]+)/)?.[1]?.trim() ?? "0";
    const parts = pad.split(/\s+/);
    const sides = parts.length === 1 ? parts[0] : parts[1];
    expect(Number.parseFloat(sides!)).toBe(0);
    expect(rule).not.toMatch(/padding-(left|right|inline)|margin/);
  });
});
