// Item 1258: TeX thousands commas in prose money read as plain commas; formulas and code keep theirs.
import { describe, expect, it } from "vitest";
import { plainTexCommas, texCommas } from "./texCommas";
import { Marked } from "marked";

const md = new Marked();
md.use(texCommas);

describe("1258: {,} between digits in prose", () => {
  it("his line", () => {
    expect(plainTexCommas("bill of $19{,}017.67, a withdrawal costs about $1{,}904")).toBe("bill of $19,017.67, a withdrawal costs about $1,904");
  });
  it("renders as a plain comma in prose, kept in code", () => {
    const html = md.parse("From $19{,}017.67 to $10{,}483.67, and `1{,}000` stays.") as string;
    expect(html).toContain("$19,017.67");
    expect(html).toContain("$10,483.67");
    expect(html).toContain("<code>1{,}000</code>");
  });
  it("leaves {,} not between digits alone", () => {
    expect(plainTexCommas("a{,}b and 1{,} x")).toBe("a{,}b and 1{,} x");
  });
});
