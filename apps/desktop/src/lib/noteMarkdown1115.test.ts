/**
 * Item 1115: formatted pastes into a note keep their formatting as the
 * Markdown the note editor draws. Fixtures are clipboard `text/html` in the
 * shapes Chrome, Google Docs and Word write (Chrome: `<meta charset>` and
 * computed inline styles; Docs: the `docs-internal-guid` `<b>` with styled
 * spans; Word: `MsoNormal` paragraphs and `mso-list` list paragraphs).
 */
import { describe, expect, it } from "vitest";
import { bareFence, cleanHref, htmlToNoteMarkdown, imageUrls, looksLikeMarkdown, plainBullets, vscodeMode } from "./noteMarkdown";
import { planNoteMarkdownPaste, planNotePaste } from "./notePaste";

const CHROME_PAGE = `<meta charset='utf-8'><h1 style="color: rgb(31, 35, 40); font-family: -apple-system, sans-serif; font-weight: 600;">Lab 3: Assembly</h1><p style="color: rgb(31, 35, 40); font-family: -apple-system, sans-serif; font-size: 16px; font-weight: 400;">Read <strong style="font-weight: 600;">every</strong> step, <em>then</em> run <code style="font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13.6px;">make test</code>. See <a href="https://example.edu/lab3" style="color: rgb(9, 105, 218);">the handout</a>. <del>Old due date</del></p><h2 style="font-weight: 600;">Steps</h2><ol style="padding-left: 2em;"><li>Clone the repo<ul><li>use <code>git clone</code></li><li>then cd</li></ul></li><li>Build it</li></ol><ul class="contains-task-list"><li class="task-list-item"><input type="checkbox" class="task-list-item-checkbox" disabled="" checked=""> Done thing</li><li class="task-list-item"><input type="checkbox" class="task-list-item-checkbox" disabled=""> Open thing</li></ul><blockquote style="border-left: 0.25em solid;"><p>Quoted <b>line</b></p></blockquote><hr><div class="highlight highlight-source-python notranslate position-relative overflow-auto"><pre><span class="pl-k">def</span> <span class="pl-en">f</span>(x):
    <span class="pl-k">return</span> x * 2</pre><div class="zeroclipboard-container"><clipboard-copy aria-label="Copy"><svg><path d="M0"></path></svg></clipboard-copy></div></div><table><thead><tr><th>Reg</th><th>Use</th></tr></thead><tbody><tr><td><code>$t0</code></td><td>temp | scratch</td></tr><tr><td>$s0</td><td><strong>saved</strong></td></tr></tbody></table>`;

const GOOGLE_DOCS = `<meta charset="utf-8"><b style="font-weight:normal;" id="docs-internal-guid-1a2b3c4d-7fff-0b1c-2d3e-4f5a6b7c8d9e"><h1 dir="ltr" style="line-height:1.38;margin-top:20pt;margin-bottom:6pt;"><span style="font-size:20pt;font-family:Arial,sans-serif;color:#000000;background-color:transparent;font-weight:400;font-style:normal;font-variant:normal;text-decoration:none;vertical-align:baseline;white-space:pre;white-space:pre-wrap;">Lab 3 Handout</span></h1><p dir="ltr" style="line-height:1.38;margin-top:0pt;margin-bottom:0pt;"><span style="font-size:11pt;font-family:Arial,sans-serif;color:#000000;background-color:transparent;font-weight:400;font-style:normal;font-variant:normal;text-decoration:none;vertical-align:baseline;white-space:pre;white-space:pre-wrap;">Plain then </span><span style="font-size:11pt;font-family:Arial,sans-serif;color:#000000;background-color:transparent;font-weight:700;font-style:normal;font-variant:normal;text-decoration:none;vertical-align:baseline;white-space:pre;white-space:pre-wrap;">bold</span><span style="font-size:11pt;font-family:Arial,sans-serif;color:#000000;font-weight:400;font-style:italic;text-decoration:none;white-space:pre-wrap;"> and italic</span><span style="font-size:11pt;font-family:Arial,sans-serif;font-weight:400;font-style:normal;text-decoration:line-through;white-space:pre-wrap;"> struck</span><span style="font-size:11pt;font-family:'Courier New',monospace;font-weight:400;white-space:pre-wrap;"> mov $t0, 1</span></p><br><ul style="margin-top:0;margin-bottom:0;padding-inline-start:48px;"><li dir="ltr" aria-level="1" style="list-style-type:disc;font-size:11pt;font-family:Arial,sans-serif;"><p dir="ltr" style="line-height:1.38;margin-top:0pt;margin-bottom:0pt;" role="presentation"><span style="font-size:11pt;font-weight:400;white-space:pre-wrap;">First</span></p></li><ul style="margin-top:0;margin-bottom:0;padding-inline-start:48px;"><li dir="ltr" aria-level="2" style="list-style-type:circle;"><p dir="ltr" role="presentation"><span style="font-weight:400;">Nested</span></p></li></ul><li dir="ltr" aria-level="1" style="list-style-type:disc;"><p dir="ltr" role="presentation"><span style="font-weight:400;">Second with </span><a href="https://www.google.com/url?q=https://example.edu/x&amp;sa=D&amp;source=editors" style="text-decoration:none;"><span style="color:#1155cc;font-weight:400;text-decoration:underline;">a link</span></a></p></li></ul><ul style="margin-top:0;margin-bottom:0;"><li dir="ltr" role="checkbox" aria-checked="true" aria-level="1" style="list-style-type:none;"><p dir="ltr" role="presentation"><span style="font-weight:400;text-decoration:line-through;">Checked task</span></p></li><li dir="ltr" role="checkbox" aria-checked="false" aria-level="1" style="list-style-type:none;"><p dir="ltr" role="presentation"><span style="font-weight:400;">Open task</span></p></li></ul><br><div dir="ltr" style="margin-left:0pt;" align="left"><table style="border:none;border-collapse:collapse;"><colgroup><col width="100"><col width="100"></colgroup><tbody><tr style="height:0pt"><td style="border-left:solid #000000 1pt;"><p dir="ltr"><span style="font-weight:700;">Op</span></p></td><td><p dir="ltr"><span style="font-weight:700;">Meaning</span></p></td></tr><tr style="height:0pt"><td><p dir="ltr"><span style="font-weight:400;">add</span></p></td><td><p dir="ltr"><span style="font-weight:400;">sum</span></p></td></tr></tbody></table></div></b>`;

const WORD = `<html xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:w="urn:schemas-microsoft-com:office:word"><head><meta name=ProgId content=Word.Document><style><!-- p.MsoNormal {margin:0in;} --></style></head><body lang=EN-US style='tab-interval:.5in'><!--StartFragment--><h1><a name="_Toc1"></a><span style='mso-bidi-font-weight:normal'>Introduction</span></h1><p class=MsoNormal>Some <b>bold</b>, <i>italic</i> and <b style='mso-bidi-font-weight:normal'><i>both</i></b>.<o:p></o:p></p><p class=MsoListParagraphCxSpFirst style='text-indent:-.25in;mso-list:l0 level1 lfo1'><![if !supportLists]><span style='font-family:Symbol;mso-fareast-font-family:Symbol'><span style='mso-list:Ignore'>·<span style='font:7.0pt "Times New Roman"'>&nbsp;&nbsp;&nbsp;&nbsp;&nbsp; </span></span></span><![endif]>Bullet one<o:p></o:p></p><p class=MsoListParagraphCxSpMiddle style='margin-left:1.0in;mso-add-space:auto;text-indent:-.25in;mso-list:l0 level2 lfo1'><![if !supportLists]><span style='font-family:"Courier New"'><span style='mso-list:Ignore'>o<span style='font:7.0pt "Times New Roman"'>&nbsp;&nbsp; </span></span></span><![endif]>Sub bullet<o:p></o:p></p><p class=MsoListParagraphCxSpLast style='text-indent:-.25in;mso-list:l0 level1 lfo1'><![if !supportLists]><span style='mso-list:Ignore'>·<span>&nbsp;&nbsp; </span></span><![endif]>Bullet two<o:p></o:p></p><p class=MsoNormal><o:p>&nbsp;</o:p></p><p class=MsoListParagraph style='mso-list:l1 level1 lfo2'><![if !supportLists]><span style='mso-list:Ignore'>1.<span>&nbsp;&nbsp; </span></span><![endif]>Step one<o:p></o:p></p><p class=MsoListParagraph style='mso-list:l1 level1 lfo2'><![if !supportLists]><span style='mso-list:Ignore'>2.<span>&nbsp;&nbsp; </span></span><![endif]>Step two<o:p></o:p></p><table class=MsoTableGrid border=1><tr><td><p class=MsoNormal><b>A</b></p></td><td><p class=MsoNormal><b>B</b></p></td></tr><tr><td><p class=MsoNormal>1</p></td><td><p class=MsoNormal>2</p></td></tr></table><!--EndFragment--></body></html>`;

/** A chat reply's copy: KaTeX inline and display. */
const KATEX = `<p>Energy is <span class="katex"><span class="katex-mathml"><math><semantics><mrow><mi>E</mi><mo>=</mo><mi>m</mi><msup><mi>c</mi><mn>2</mn></msup></mrow><annotation encoding="application/x-tex">E = mc^2</annotation></semantics></math></span><span class="katex-html" aria-hidden="true">E=mc2</span></span> and</p><span class="katex-display"><span class="katex"><span class="katex-mathml"><math display="block"><semantics><mrow></mrow><annotation encoding="application/x-tex">\\int_0^1 x\\,dx</annotation></semantics></math></span><span class="katex-html">∫</span></span></span>`;

describe("item 1115: a web page from Chrome", () => {
  const md = htmlToNoteMarkdown(CHROME_PAGE)!;
  it("keeps headings, emphasis, code, links and strike", () => {
    expect(md).toContain("# Lab 3: Assembly");
    expect(md).toContain("## Steps");
    expect(md).toContain("Read **every** step, *then* run `make test`. See [the handout](https://example.edu/lab3). ~~Old due date~~");
  });
  it("keeps numbered and nested lists and task boxes", () => {
    expect(md).toContain("1. Clone the repo\n   - use `git clone`\n   - then cd\n2. Build it");
    expect(md).toContain("- [x] Done thing\n- [ ] Open thing");
  });
  it("keeps quotes, rules, code blocks with language, tables", () => {
    expect(md).toContain("> Quoted **line**");
    expect(md).toContain("\n---\n");
    expect(md).toContain("```python\ndef f(x):\n    return x * 2\n```");
    expect(md).toContain("| Reg | Use |\n|---|---|\n| `$t0` | temp \\| scratch |\n| $s0 | **saved** |");
  });
});

describe("item 1115: Google Docs", () => {
  const md = htmlToNoteMarkdown(GOOGLE_DOCS)!;
  it("reads its styled spans, not its normal-weight wrapper", () => {
    expect(md).toContain("# Lab 3 Handout");
    expect(md).toContain("Plain then **bold** *and italic* ~~struck~~ `mov $t0, 1`");
    expect(md.startsWith("**")).toBe(false);
  });
  it("nests its sibling lists, unwraps its links, keeps checklists and tables", () => {
    expect(md).toContain("- First\n  - Nested\n- Second with [a link](https://example.edu/x)");
    expect(md).toContain("- [x] ~~Checked task~~\n- [ ] Open task");
    expect(md).toContain("| **Op** | **Meaning** |\n|---|---|\n| add | sum |");
  });
});

describe("item 1115: Word", () => {
  const md = htmlToNoteMarkdown(WORD)!;
  it("reads headings and emphasis, not its style sheet", () => {
    expect(md).toContain("# Introduction");
    expect(md).toContain("Some **bold**, *italic* and ***both***.");
    expect(md).not.toContain("MsoNormal");
  });
  it("turns mso-list paragraphs into lists, drawn markers dropped", () => {
    expect(md).toContain("- Bullet one\n  - Sub bullet\n- Bullet two");
    expect(md).toContain("1. Step one\n2. Step two");
    expect(md).not.toContain("·");
  });
  it("keeps its tables", () => {
    expect(md).toContain("| **A** | **B** |\n|---|---|\n| 1 | 2 |");
  });
});

describe("item 1115: math", () => {
  it("KaTeX from a chat reply as $…$ and $$…$$", () => {
    const md = htmlToNoteMarkdown(KATEX)!;
    expect(md).toContain("Energy is $E = mc^2$ and");
    expect(md).toContain("$$\\int_0^1 x\\,dx$$");
  });
  it("bare MathML as TeX", () => {
    const md = htmlToNoteMarkdown(`<p>Let <math><msup><mi>x</mi><mn>2</mn></msup></math> be</p>`)!;
    expect(md).toBe("Let $x^2$ be");
  });
});

describe("item 1115: what stays plain", () => {
  it("HTML of plain lines gives null (the clipboard's text goes in)", () => {
    expect(htmlToNoteMarkdown(`<meta charset="utf-8"><div>one</div><div>two</div>`)).toBeNull();
    expect(htmlToNoteMarkdown("")).toBeNull();
  });
  it("a link it cannot follow stays its words", () => {
    expect(cleanHref("javascript:alert(1)")).toBeNull();
    expect(cleanHref("/relative")).toBeNull();
    expect(cleanHref("https://a.b/c d")).toBe("https://a.b/c%20d");
  });
});

describe("item 1115: plain-text pastes", () => {
  it("a PDF's bullet glyphs become a list", () => {
    expect(plainBullets("Intro\n• one\n• two\n  ◦ sub")).toBe("Intro\n- one\n- two\n  - sub");
    expect(plainBullets("no bullets here")).toBeNull();
  });
  it("image addresses alone are images", () => {
    expect(imageUrls("https://x.y/a.png\nhttps://x.y/b.jpg?w=2")).toEqual(["https://x.y/a.png", "https://x.y/b.jpg?w=2"]);
    expect(imageUrls("see https://x.y/a.png")).toBeNull();
  });
  it("VS Code's language", () => {
    expect(vscodeMode(`{"version":1,"isFromEmptySelection":false,"multicursorText":null,"mode":"python"}`)).toBe("python");
    expect(vscodeMode("not json")).toBeNull();
  });
  it("raw Markdown in one <pre> is its source, not a code block", () => {
    const md = htmlToNoteMarkdown(`<pre># Title\n- a\n- b</pre>`)!;
    expect(bareFence(md)).toBe(true);
    expect(looksLikeMarkdown("# Title\n- a\n- b")).toBe(true);
    expect(looksLikeMarkdown("x = 1\ny = 2")).toBe(false);
    expect(bareFence("```py\nx\n```")).toBe(false);
  });
});

describe("item 1115: the note's paste plan", () => {
  it("formatting with no image is a plan with no images", () => {
    const p = planNoteMarkdownPaste("<h2>Hi</h2><p><b>x</b></p>", "labs/lab3.txt")!;
    expect(p.text).toBe("## Hi\n\n**x**");
    expect(p.images).toEqual([]);
  });
  it("images still save beside the note, inside the formatting", () => {
    const p = planNoteMarkdownPaste(`<h2>Fig</h2><p><img src="https://x.y/a.png" alt="ALU"></p>`, "labs/lab3.txt")!;
    expect(p.images.length).toBe(1);
    expect(p.text).toMatch(/^## Fig\n\n!\[ALU\]\(attachments\/lab3-01-alu\.png\)$/);
  });
  it("where the note cannot hold files, a web image stays a link to it", () => {
    const p = planNoteMarkdownPaste(`<p><b>x</b> <img src="https://x.y/a.png" alt="ALU"></p>`, "AGENTS.md", false)!;
    expect(p.text).toBe("**x** ![ALU](https://x.y/a.png)");
    expect(p.images).toEqual([]);
  });
  it("item 860's planNotePaste is unchanged: null without an image", () => {
    expect(planNotePaste("<h2>Hi</h2>", "a.md")).toBeNull();
  });
});
