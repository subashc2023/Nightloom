// @vitest-environment happy-dom
/*
 * Item 1127: `->` becomes → and `* ` at a line's start becomes a bullet as he types, in every text box — plain
 * fields (fieldUndo's history), the message box and edit box textareas (their own history), the CodeMirror boxes
 * (formatted message box, note editor), the Quick Entry panel (native editing). Never in code, never on a paste,
 * never numbered lists; one ⌘Z right after gives back what he typed; the text sent is the text shown.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { history, undo } from "@codemirror/commands";
import { ARROW, BULLET, applySwap, inCode, swapInField, swapNative, typedSwap } from "./typedSwap";
import { typedSwapExtension } from "./typedSwapCm";
import { installFieldUndo, stepFocusedField } from "./fieldUndo";

const after = (before: string, typed: string) => {
  const text = before + typed;
  const s = typedSwap(text, text.length);
  return s ? applySwap(text, s).text : text;
};

describe("the rules (typedSwap)", () => {
  it("-> becomes →", () => {
    expect(after("a -", ">")).toBe(`a ${ARROW}`);
    expect(after("-", ">")).toBe(ARROW);
  });
  it("--> stays as typed; a raw <-> (the ← step not taken) stays too (1166 widens ← and ≤ instead)", () => {
    expect(after("a --", ">")).toBe("a -->");
    expect(after("a <-", ">")).toBe("a <->");
  });
  it("* at a line's start becomes a bullet; indented too; not mid-line; not ** (bold)", () => {
    expect(after("*", " ")).toBe(BULLET);
    expect(after("first\n  *", " ")).toBe(`first\n  ${BULLET}`);
    expect(after("a *", " ")).toBe("a * ");
    expect(after("**", " ")).toBe("** ");
  });
  it("no numbered lists: 1. stays", () => {
    expect(after("1.", " ")).toBe("1. ");
    expect(after("x\n2)", " ")).toBe("x\n2) ");
  });
  it("one-line fields take arrows, not bullets", () => {
    expect(typedSwap("* ", 2, false)).toBeNull();
    expect(typedSwap("->", 2, false)).not.toBeNull();
  });
  it("inside code nothing changes: inline backticks, a fenced block, the fence line", () => {
    expect(after("`a -", ">")).toBe("`a ->");
    expect(after("`x` then -", ">")).toBe(`\`x\` then ${ARROW}`);
    expect(after("```\nfn -", ">")).toBe("```\nfn ->");
    expect(after("```\ncode\n*", " ")).toBe("```\ncode\n* ");
    expect(after("```\ncode\n```\nnow -", ">")).toBe(`\`\`\`\ncode\n\`\`\`\nnow ${ARROW}`);
    expect(after("~~~ -", ">")).toBe("~~~ ->");
    expect(inCode("plain", 3)).toBe(false);
  });
});

function type(el: HTMLInputElement | HTMLTextAreaElement, ch: string, inputType = "insertText") {
  const at = el.selectionStart ?? el.value.length;
  el.dispatchEvent(new InputEvent("beforeinput", { bubbles: true, cancelable: true, inputType, data: ch }));
  el.value = el.value.slice(0, at) + ch + el.value.slice(el.selectionEnd ?? at);
  el.setSelectionRange(at + ch.length, at + ch.length);
  el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType, data: ch }));
}

describe("a plain field (notes' fields, rename, every <input>/<textarea> fieldUndo answers for)", () => {
  let off: () => void;
  beforeEach(() => {
    document.body.innerHTML = "";
    off = installFieldUndo(window);
  });
  afterEach(() => off());

  it("typing a -> b shows a → b; one ⌘Z gives back a ->; the binding reads the swapped text", () => {
    const ta = document.createElement("textarea");
    document.body.append(ta);
    ta.focus();
    let seen = "";
    ta.addEventListener("input", () => (seen = ta.value));
    for (const ch of "a ->") type(ta, ch);
    expect(ta.value).toBe(`a ${ARROW}`);
    expect(seen).toBe(`a ${ARROW}`);
    stepFocusedField("undo");
    expect(ta.value).toBe("a ->");
    for (const ch of " b") type(ta, ch);
    expect(ta.value).toBe("a -> b");
  });

  it("* item becomes • item in a textarea; a one-line rename field keeps * but takes →", () => {
    const ta = document.createElement("textarea");
    document.body.append(ta);
    ta.focus();
    for (const ch of "* item") type(ta, ch);
    expect(ta.value).toBe(`${BULLET}item`);
    const name = document.createElement("input");
    name.type = "text";
    document.body.append(name);
    name.focus();
    for (const ch of "* x ->") type(name, ch);
    expect(name.value).toBe(`* x ${ARROW}`);
  });

  it("a paste is never converted", () => {
    const ta = document.createElement("textarea");
    document.body.append(ta);
    ta.focus();
    type(ta, "a ->", "insertFromPaste");
    expect(ta.value).toBe("a ->");
  });

  it("search, url and password fields, and data-no-swap, are left as typed", () => {
    for (const t of ["search", "url", "password"]) {
      const f = document.createElement("input");
      f.type = t;
      document.body.append(f);
      f.value = "->";
      f.setSelectionRange(2, 2);
      expect(swapInField(new InputEvent("input", { inputType: "insertText", data: ">" }))).toBeNull();
      const e = new InputEvent("input", { inputType: "insertText", data: ">" });
      Object.defineProperty(e, "target", { value: f });
      expect(swapInField(e)).toBeNull();
    }
    const ta = document.createElement("textarea");
    ta.setAttribute("data-no-swap", "");
    document.body.append(ta);
    ta.focus();
    for (const ch of "a ->") type(ta, ch);
    expect(ta.value).toBe("a ->");
  });
});

describe("a box with no history of its own (Quick Entry): the browser's editing", () => {
  it("swaps (directly where the DOM has no editing command)", () => {
    document.body.innerHTML = "";
    const ta = document.createElement("textarea");
    document.body.append(ta);
    ta.value = "a ->";
    ta.setSelectionRange(4, 4);
    const e = new InputEvent("input", { inputType: "insertText", data: ">" });
    Object.defineProperty(e, "target", { value: ta });
    const realExec = document.execCommand;
    (document as unknown as { execCommand?: unknown }).execCommand = undefined;
    try {
      expect(swapNative(e)).toBe(true);
    } finally {
      (document as unknown as { execCommand?: unknown }).execCommand = realExec;
    }
    expect(ta.value).toBe(`a ${ARROW}`);
  });
});

describe("the CodeMirror boxes (formatted message box, edit box, note editor)", () => {
  function editor(doc = "", opts: { bullets?: boolean } = {}) {
    const parent = document.createElement("div");
    document.body.append(parent);
    const view = new EditorView({
      state: EditorState.create({ doc, selection: { anchor: doc.length }, extensions: [history(), typedSwapExtension(opts)] }),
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

  it("a -> b shows a → b; one undo gives back a ->", () => {
    const { view, typeCm } = editor();
    typeCm("a ->");
    expect(view.state.doc.toString()).toBe(`a ${ARROW}`);
    undo(view);
    expect(view.state.doc.toString()).toBe("a ->");
    view.destroy();
  });

  it("* item becomes • item; 1. stays; inside a fence nothing changes", () => {
    const { view, typeCm } = editor();
    typeCm("* item\n1. one\n```\nx ->");
    expect(view.state.doc.toString()).toBe(`${BULLET}item\n1. one\n\`\`\`\nx ->`);
    view.destroy();
  });
  it("the note editor's way (bullets off): * item stays a markdown list mark, the arrow still swaps", () => {
    const { view, typeCm } = editor("", { bullets: false });
    typeCm("* a\n* b ->");
    expect(view.state.doc.toString()).toBe(`* a\n* b ${ARROW}`);
    view.destroy();
  });
});

import composerEditorSrc from "./composerEditor.ts?raw";
import noteEditorSrc from "./noteEditor.ts?raw";
import quickSrc from "../quick/main.ts?raw";

describe("every box is wired", () => {
  it("the CodeMirror boxes carry the extension; Quick Entry listens", () => {
    expect(composerEditorSrc).toContain("typedSwapExtension(),");
    expect(noteEditorSrc).toContain("typedSwapExtension({ bullets: false }),");
    expect(quickSrc).toContain("swapNative(e)");
  });
});
