import { describe, expect, it } from "vitest";
import { cleanLinkHref, linkPasteText } from "./mathPaste";
import { linkedPasteOf } from "./linkPaste";
import { textPastePlan } from "./textPaste";

// Real clipboard shapes (item 1338).
const CHROME =
  `<meta charset='utf-8'><span style="color: rgb(0, 0, 0); font-family: Arial;">See the </span><a href="https://example.com/docs/guide?utm_source=news&amp;utm_medium=email&amp;page=2" style="color: rgb(0, 0, 238);">install guide</a><span style="color: rgb(0, 0, 0);"> and </span><a href="https://example.org/">https://example.org/</a><span>.</span>`;
const DOCS =
  `<meta charset='utf-8'><meta charset="utf-8"><b style="font-weight:normal;" id="docs-internal-guid-1a2b3c4d-7fff-1111-2222-333344445555"><p dir="ltr" style="line-height:1.38;margin-top:0pt;margin-bottom:0pt;"><span style="font-size:11pt;font-family:Arial,sans-serif;">Read the </span><a href="https://www.google.com/url?q=https://example.com/spec(v2)&amp;sa=D&amp;source=editors&amp;ust=1700000000000000&amp;usg=AOvVaw3x" style="text-decoration:none;"><span style="font-size:11pt;color:#1155cc;text-decoration:underline;">design spec</span></a><span style="font-size:11pt;"> first.</span></p></b>`;
const NOTION =
  `<meta charset='utf-8'><style>.n{color:red}</style><div class="n"><h2>Plan</h2><ul><li>Ship <a href="https://www.notion.so/Roadmap-0123456789abcdef0123456789abcdef">Roadmap</a></li><li>Mail <a href="mailto:a@b.co">Ann</a></li><li>Jump <a href="#top">up</a></li></ul></div>`;
const BARE = `<a href="https://example.org/a">https://example.org/a</a>`;

describe("1338 linkPasteText", () => {
  it("Chrome selection: text link kept as Markdown, tracking dropped, bare URL as is", () => {
    expect(linkPasteText(CHROME)).toBe("See the [install guide](https://example.com/docs/guide?page=2) and https://example.org/.");
  });
  it("Google Docs: the redirect wrapper is unwrapped, parentheses encoded, no raw HTML", () => {
    const t = linkPasteText(DOCS)!;
    expect(t).toBe("Read the [design spec](https://example.com/spec%28v2%29) first.");
    expect(t).not.toMatch(/<|google\.com\/url/);
  });
  it("Notion: link, mailto kept; an anchor stays plain text; style dropped", () => {
    const t = linkPasteText(NOTION)!;
    expect(t).toContain("[Roadmap](https://www.notion.so/Roadmap-0123456789abcdef0123456789abcdef)");
    expect(t).toContain("[Ann](mailto:a@b.co)");
    expect(t).toContain("up");
    expect(t).not.toContain("](#top)");
    expect(t).not.toContain("color:red");
  });
  it("null with no link, or with only bare URLs, so the plain paste stands", () => {
    expect(linkPasteText("<p>hello <b>there</b></p>")).toBeNull();
    expect(linkPasteText(BARE)).toBeNull();
    expect(linkPasteText("")).toBeNull();
  });
  it("cleanLinkHref refuses javascript: and relative links", () => {
    expect(cleanLinkHref("javascript:alert(1)")).toBeNull();
    expect(cleanLinkHref("/x")).toBeNull();
    expect(cleanLinkHref("https://a.b/c d")).toBe("https://a.b/c%20d");
  });
});

describe("1338 the paste plan", () => {
  const base = { plain: "x", fileCount: 0, text: "", caret: 0 };
  it("turns a copy with links into the Markdown text", () => {
    expect(textPastePlan({ ...base, html: DOCS })).toEqual({ kind: "math", text: "Read the [design spec](https://example.com/spec%28v2%29) first." });
  });
  it("leaves a plain copy and a file paste to the box", () => {
    expect(textPastePlan({ ...base, html: "<p>hi</p>" })).toEqual({ kind: "plain" });
    expect(textPastePlan({ ...base, html: DOCS, fileCount: 1 })).toEqual({ kind: "files" });
  });
  it("linkedPasteOf: null when files ride along", () => {
    const d = (files: number) => ({ getData: () => CHROME, files: { length: files } as unknown as FileList });
    expect(linkedPasteOf(d(0))).toContain("[install guide]");
    expect(linkedPasteOf(d(1))).toBeNull();
  });
});
