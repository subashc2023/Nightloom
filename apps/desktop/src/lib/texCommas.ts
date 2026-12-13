/**
 * Item 1258 (his report 2026-12-13, "$19{,}017.67" drawn raw): models write TeX's thousands comma `{,}` in prose
 * money too, where no formula draws it. In text tokens only (formulas and code are their own tokens and keep it),
 * `{,}` between two digits is a plain comma.
 */
import type { MarkedExtension, Token } from "marked";

export function plainTexCommas(s: string): string {
  return s.replace(/(\d)\{,\}(?=\d)/g, "$1,");
}

export const texCommas: MarkedExtension = {
  walkTokens(t: Token) {
    if (t.type !== "text" || !t.text.includes("{,}")) return;
    t.text = plainTexCommas(t.text);
    t.raw = plainTexCommas(t.raw);
  },
};
