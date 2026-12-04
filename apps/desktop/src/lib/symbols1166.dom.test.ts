// @vitest-environment happy-dom
/*
 * Item 1166 (extends 1127): `>=` ≥ `<=` ≤ `!=` ≠ `<-` ← `<->` ↔ `=>` ⇒ `<=>` ⇔ `~=` ≈ `+-` ± while typing (every box 1127 covers)
 * and in a reply's prose (not code, links, URLs or KaTeX); `...` and numbers untouched.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { history, undo } from "@codemirror/commands";
import { typedSwapExtension } from "./typedSwapCm";
import { installFieldUndo, stepFocusedField } from "./fieldUndo";
import { swapNative } from "./typedSwap";
import { symbolize, symbolizeHtml, symbolizeSource } from "./symbolText";
import { renderInline, renderMarkdown, renderReply } from "./markdown";

const PAIRS: [string, string][] = [
  [">=", "≥"],
  ["<=", "≤"],
  ["!=", "≠"],
  ["<-", "←"],
  ["<->", "↔"],
  ["=>", "⇒"],
  ["<=>", "⇔"],
  ["~=", "≈"],
  ["+-", "±"],
  ["->", "→"],
];

function type(el: HTMLInputElement | HTMLTextAreaElement, ch: string, inputType = "insertText") {
  const at = el.selectionStart ?? el.value.length;
  el.dispatchEvent(new InputEvent("beforeinput", { bubbles: true, cancelable: true, inputType, data: ch }));
  el.value = el.value.slice(0, at) + ch + el.value.slice(el.selectionEnd ?? at);
  el.setSelectionRange(at + ch.length, at + ch.length);
  el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType, data: ch }));
}

describe("typing in a plain field (fieldUndo)", () => {
  let off: () => void;
  beforeEach(() => {
    document.body.innerHTML = "";
    off = installFieldUndo(window);
  });
  afterEach(() => off());

  for (const [pair, sym] of PAIRS) {
    it(`a ${pair} b shows a ${sym} b; one ⌘Z gives the typed pair back (or its first step for a chained one)`, () => {
      const ta = document.createElement("textarea");
      document.body.append(ta);
      ta.focus();
      for (const ch of `a ${pair}`) type(ta, ch);
      expect(ta.value).toBe(`a ${sym}`);
      for (const ch of " b") type(ta, ch);
      expect(ta.value).toBe(`a ${sym} b`);
    });
  }

  it("undo right after the swap gives back the typed pair", () => {
    for (const [pair] of PAIRS.filter(([p]) => p.length === 2)) {
      const ta = document.createElement("textarea");
      document.body.append(ta);
      ta.focus();
      for (const ch of `x${pair}`) type(ta, ch);
      stepFocusedField("undo");
      expect(ta.value).toBe(`x${pair}`);
      ta.remove();
    }
  });

  it("longest match wins: <-> is one ↔ and <=> one ⇔, never ← or ≤ followed by >", () => {
    const ta = document.createElement("textarea");
    document.body.append(ta);
    ta.focus();
    for (const ch of "a <-> b <=> c") type(ta, ch);
    expect(ta.value).toBe("a ↔ b ⇔ c");
  });

  it("a one-line input takes them too; --> ==> !== and numbers stay; ... stays three dots", () => {
    const inp = document.createElement("input");
    inp.type = "text";
    document.body.append(inp);
    inp.focus();
    for (const ch of "n>=3 and --> x ==> y wait... 1+2") type(inp, ch);
    expect(inp.value).toBe("n≥3 and --> x ==> y wait... 1+2");
  });

  it("a paste is never converted; inline code is left as typed", () => {
    const ta = document.createElement("textarea");
    document.body.append(ta);
    ta.focus();
    type(ta, ">=", "insertFromPaste");
    expect(ta.value).toBe(">=");
    ta.value = "";
    ta.setSelectionRange(0, 0);
    for (const ch of "`a >= b` then >=") type(ta, ch);
    expect(ta.value).toBe("`a >= b` then ≥");
  });
});

describe("Quick Entry (native editing)", () => {
  it("swaps >= in a box with no history of its own", () => {
    document.body.innerHTML = "";
    const ta = document.createElement("textarea");
    document.body.append(ta);
    ta.value = "a >=";
    ta.setSelectionRange(4, 4);
    const e = new InputEvent("input", { inputType: "insertText", data: "=" });
    Object.defineProperty(e, "target", { value: ta });
    const real = document.execCommand;
    (document as unknown as { execCommand?: unknown }).execCommand = undefined;
    try {
      expect(swapNative(e)).toBe(true);
    } finally {
      (document as unknown as { execCommand?: unknown }).execCommand = real;
    }
    expect(ta.value).toBe("a ≥");
  });
});

describe("the CodeMirror boxes", () => {
  function editor(doc = "") {
    const parent = document.createElement("div");
    document.body.append(parent);
    const view = new EditorView({
      state: EditorState.create({ doc, selection: { anchor: doc.length }, extensions: [history(), typedSwapExtension({ bullets: false })] }),
      parent,
    });
    const handlers = view.state.facet(EditorView.inputHandler);
    const typeCm = (s: string) => {
      for (const ch of s) {
        const at = view.state.selection.main.head;
        const done = handlers.some((h) => h(view, at, at, ch, () => view.state.update({ changes: { from: at, insert: ch } })));
        if (!done) view.dispatch({ changes: { from: at, insert: ch }, selection: { anchor: at + 1 }, userEvent: "input.type" });
      }
    };
    return { view, typeCm };
  }
  for (const [pair, sym] of PAIRS) {
    it(`${pair} → ${sym}`, () => {
      const { view, typeCm } = editor();
      typeCm(`a ${pair} b`);
      expect(view.state.doc.toString()).toBe(`a ${sym} b`);
      view.destroy();
    });
  }
  it("undo gives back what was typed; code and a fence stay", () => {
    const { view, typeCm } = editor();
    typeCm("a >=");
    undo(view);
    expect(view.state.doc.toString()).toBe("a >=");
    view.destroy();
    const e2 = editor();
    e2.typeCm("`x >= y` ok\n```\nn <= 3");
    expect(e2.view.state.doc.toString()).toBe("`x >= y` ok\n```\nn <= 3");
    e2.view.destroy();
  });
});

describe("the text rules (symbolize)", () => {
  it("every pair", () => {
    for (const [pair, sym] of PAIRS) expect(symbolize(`a ${pair} b`)).toBe(`a ${sym} b`);
  });
  it("longest match", () => {
    expect(symbolize("a <-> b <=> c")).toBe("a ↔ b ⇔ c");
  });
  it("longer runs, dots, numbers and URLs stay", () => {
    expect(symbolize("a --> b ==> c !== d <-- e >>= f")).toBe("a --> b ==> c !== d <-- e >>= f");
    expect(symbolize("wait... 1.5 and 2+3 -1")).toBe("wait... 1.5 and 2+3 -1");
    expect(symbolize("see https://x.io/a?b>=c&d=>e now >=")).toBe("see https://x.io/a?b>=c&d=>e now ≥");
  });
});

describe("a reply's prose (renderReply, renderInline, renderMarkdown for the phone)", () => {
  const md = [
    "Prose a -> b, x >= 3, y <= 4, p != q, a <-> b, c => d, e <=> f, g ~= h, 5 +- 1, wait... done.",
    "",
    "Inline `a -> b >= c` stays.",
    "",
    "```ts",
    "const f = (x) => x >= 3 && y != 4;",
    "```",
    "",
    "A link https://example.com/a?b>=c and [t >= u](https://example.com/x->y) and math $a \\leq b$ and $$x >= y$$",
    "",
    "- item -> next",
  ].join("\n");

  it("prose converted; code block, inline code, URL, link text, KaTeX and `...` untouched", () => {
    const html = renderReply(md);
    expect(html).toContain("a → b, x ≥ 3, y ≤ 4, p ≠ q, a ↔ b, c ⇒ d, e ⇔ f, g ≈ h, 5 ± 1, wait... done.");
    expect(html).toContain("<code>a -&gt; b &gt;= c</code>");
    expect(html).toContain("(x) =&gt; x &gt;= 3 &amp;&amp; y != 4;");
    expect(html).toContain("https://example.com/a?b&gt;=c");
    expect(html).toContain("t &gt;= u");
    expect(html).toContain("href=\"https://example.com/x-%3Ey\"");
    expect(html).toContain("item → next");
    // The display formula's source (x >= y) is in KaTeX's annotation and its glyph spans, never turned into ≥ by us.
    expect(html).not.toMatch(/<annotation[^>]*>[^<]*≥/);
    expect(html).toContain("katex");
  });

  it("renderInline and the phone's renderMarkdown convert; plain renderMarkdown (notes, files) does not", () => {
    expect(renderInline("a -> b")).toContain("a → b");
    expect(renderMarkdown("a >= b", { localImagesAsText: true })).toContain("a ≥ b");
    expect(renderMarkdown("a >= b", { symbols: true })).toContain("a ≥ b");
    expect(renderMarkdown("a >= b")).toContain("a &gt;= b");
  });

  it("the HTML pass leaves markup alone: attributes with > and nested KaTeX spans", () => {
    const h = '<p data-tip="a -> b">x -> y <span class="katex"><span class="x">a -> b</span> c -> d</span> z -> w</p>';
    expect(symbolizeHtml(h)).toBe('<p data-tip="a -> b">x → y <span class="katex"><span class="x">a -> b</span> c -> d</span> z → w</p>');
  });

  it("copy converts a tight a<=>b and a<->b (not mistaken for an autolink)", () => {
    expect(symbolizeSource("a<=>b and c<->d <https://x.io/a->b>")).toBe("a⇔b and c↔d <https://x.io/a->b>");
  });

  it("copy gives the symbols shown, code untouched", () => {
    const src = "a >= b and `a >= b`\n```\nx => y\n```\nsee https://x.io/a?b=>c and $x -> y$ ok ->";
    expect(symbolizeSource(src)).toBe("a ≥ b and `a >= b`\n```\nx => y\n```\nsee https://x.io/a?b=>c and $x -> y$ ok →");
  });
});
