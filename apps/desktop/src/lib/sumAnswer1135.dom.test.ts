// @vitest-environment happy-dom
/*
 * Item 1135 (his words: "if i do sum like this it should suggest the answer … something i can turn off in the set of
 * options below the thing"; "remove the thinking option … replace that w this"): a sum ending in `=` shows its answer
 * as ghost text; Tab or → at the end takes it; any other key leaves it; never inserted by itself; a "math" switch.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { EditorState } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { history, undo } from "@codemirror/commands";
import { evalSum, formatSum, sumGhost } from "./sumAnswer";
import { hideSum, installSumGhost, shownSum } from "./sumGhostField";
import { sumGhostExtension, sumGhostField } from "./sumGhostCm";
import { loadSumAnswers, saveSumAnswers, sumAnswers, sumShown, toggleSumAnswers } from "./sumPrefs.svelte";

describe("the parser", () => {
  it("his sum: 30 + 20 + 200 + 600 + 150 + 35 = shows 1035", () => {
    expect(sumGhost("30 + 20 + 200 + 600 + 150 + 35 =")).toBe(" 1035");
    expect(sumGhost("30 + 20 + 200 + 600 + 150 + 35 = ")).toBe("1035");
  });
  it("follows his spacing (item 1148): no space before the = means none after it", () => {
    expect(sumGhost("that's 16*4=")).toBe("64");
    expect(sumGhost("16 * 4 =")).toBe(" 64");
    expect(sumGhost("16*4 =")).toBe(" 64");
  });
  it("+ − × ÷ * /, parentheses, precedence, unary minus, decimals", () => {
    expect(evalSum("2 + 3 * 4")).toBe(14);
    expect(evalSum("(2 + 3) × 4")).toBe(20);
    expect(evalSum("10 ÷ 4")).toBe(2.5);
    expect(evalSum("7 − 10")).toBe(-3);
    expect(evalSum("2 * -3")).toBe(-6);
    expect(evalSum("-(1 + 2) / 3")).toBe(-1);
    expect(sumGhost("0.1 + 0.2 =")).toBe(" 0.3");
    expect(sumGhost(".5 + .25 =")).toBe(" 0.75");
  });
  it("thousands commas read, and the answer keeps them", () => {
    expect(sumGhost("1,000 + 2,500 =")).toBe(" 3,500");
    expect(formatSum(1234567.5, true)).toBe("1,234,567.5");
    expect(formatSum(-1000, true)).toBe("-1,000");
  });
  it("a sum after words on the line: only the sum is read", () => {
    expect(sumGhost("the total is 30 + 20 =")).toBe(" 50");
    expect(sumGhost("values, 1 + 2 =")).toBe(" 3");
    expect(sumGhost("first line\n4 * 5 =")).toBe(" 20");
  });
  it("a sentence's period ends the text before the sum (his report 2026-12-10)", () => {
    expect(sumGhost("z is 1.645. SE = 30 / 5 → 6. 6 * 1.645=")).toBe("9.87");
    expect(sumGhost("done. 2 + 3 =")).toBe(" 5");
    expect(sumGhost("x 6.6 * 2 =")).toBe(" 13.2");
    expect(sumGhost("ends. 5 =")).toBeNull();
  });
  it("bad input is no suggestion: letters, a lone number, a dangling operator, 1,2, ÷ 0, unclosed (, code", () => {
    for (const t of ["5 =", "-5 =", "1 + =", "= ", "1,2 + 3 =", "1 / 0 =", "(1 + 2 =", "1 + 2) =", "a1 + 2 =", "x = 3 =", "a + b =", "if (a == b) =", "1 + 2 <=", "1 + 2 == ", "abc"]) {
      expect(sumGhost(t), t).toBeNull();
    }
    expect(evalSum("2 ** 3")).toBeNull();
    expect(evalSum("alert(1)")).toBeNull();
    expect(evalSum("")).toBeNull();
  });
  it("big numbers print exactly; past the safe range, no answer (review 2, finding 2)", () => {
    expect(sumGhost("1234567890123 + 1 =")).toBe(" 1234567890124");
    expect(sumGhost("99999999999999 + 0 =")).toBe(" 99999999999999");
    expect(sumGhost("9007199254740990 + 1 =")).toBe(" 9007199254740991");
    expect(sumGhost("0.1 + 0.2 =")).toBe(" 0.3");
    expect(sumGhost("1 / 3 =")).toBe(" 0.333333333333333");
    expect(sumGhost("9007199254740991 + 1 =")).toBeNull();
    expect(sumGhost("99999999999999999 - 99999999999999998 =")).toBeNull();
    expect(formatSum(2 ** 60)).toBeNull();
  });
  it("a list mark before the sum is not a minus (review 2, finding 3)", () => {
    expect(sumGhost("- 3 + 4 =")).toBe(" 7");
    expect(sumGhost("  - 3 + 4 =")).toBe(" 7");
    expect(sumGhost("+ 3 + 4 =")).toBe(" 7");
    expect(sumGhost("* 3 + 4 =")).toBe(" 7");
    expect(sumGhost("• 3 + 4 =")).toBe(" 7");
    expect(sumGhost("notes\n- 10 * 2 =")).toBe(" 20");
    // A minus glued to its number stays unary.
    expect(sumGhost("-3 + 4 =")).toBe(" 1");
  });
  it("only at the caret, with nothing after it on the line", () => {
    expect(sumGhost("1 + 2 = 3")).toBeNull();
    expect(sumGhost("1 + 2 = tail", 7)).toBeNull();
    expect(sumGhost("1 + 2 =\nnext", 7)).toBe(" 3");
    expect(sumGhost("1 + 2 =", 3)).toBeNull();
  });
});

describe("a plain text box (every box 1127's swap covers)", () => {
  let off: () => void;
  beforeEach(() => {
    document.body.innerHTML = "";
    sumAnswers.on = true;
    off = installSumGhost(window);
  });
  afterEach(() => {
    off();
    hideSum();
  });
  function box(tag: "textarea" | "input" = "textarea", attrs: Record<string, string> = {}) {
    const el = document.createElement(tag) as HTMLTextAreaElement | HTMLInputElement;
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    document.body.append(el);
    el.focus();
    return el;
  }
  function type(el: HTMLTextAreaElement | HTMLInputElement, s: string) {
    el.value += s;
    el.setSelectionRange(el.value.length, el.value.length);
    el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: s }));
  }
  const key = (el: Element, k: string, init: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...init });
    el.dispatchEvent(e);
    return e;
  };

  it("shows the answer and never inserts it by itself", () => {
    const ta = box();
    type(ta, "30 + 20 + 200 + 600 + 150 + 35 =");
    expect(shownSum()?.ghost).toBe(" 1035");
    expect(document.querySelector(".sum-ghost")?.textContent).toContain("1035");
    expect(ta.value).toBe("30 + 20 + 200 + 600 + 150 + 35 =");
  });
  it("Tab takes it, and Tab does nothing else", () => {
    const ta = box();
    type(ta, "1 + 1 =");
    const e = key(ta, "Tab");
    expect(e.defaultPrevented).toBe(true);
    expect(ta.value).toBe("1 + 1 = 2");
    expect(shownSum()).toBeNull();
    expect(document.querySelector(".sum-ghost")).toBeNull();
  });
  it("→ at the end takes it", () => {
    const ta = box("input");
    type(ta, "6 * 7 = ");
    key(ta, "ArrowRight");
    expect(ta.value).toBe("6 * 7 = 42");
  });
  it("any other key leaves it: hidden, text unchanged, the key not taken", () => {
    const ta = box();
    type(ta, "1 + 1 =");
    const e = key(ta, "a");
    expect(e.defaultPrevented).toBe(false);
    expect(shownSum()).toBeNull();
    expect(ta.value).toBe("1 + 1 =");
    // Shift alone (on the way to a capital) does not.
    type(ta, "");
    expect(shownSum()).not.toBeNull();
    key(ta, "Shift");
    expect(shownSum()).not.toBeNull();
    // Shift+Tab is focus-back, not take.
    key(ta, "Tab", { shiftKey: true });
    expect(ta.value).toBe("1 + 1 =");
  });
  it("Escape, a click or leaving the box hides it", () => {
    const ta = box();
    type(ta, "1 + 1 =");
    // Escape is the answer's own: taken, so it does not also dismiss the maths bar or a card (review 2, finding 8).
    expect(key(ta, "Escape").defaultPrevented).toBe(true);
    expect(shownSum()).toBeNull();
    // With no answer showing, Escape is not taken.
    expect(key(ta, "Escape").defaultPrevented).toBe(false);
    type(ta, "");
    window.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    expect(shownSum()).toBeNull();
  });
  it("a scroll elsewhere (the transcript following a reply) leaves it; scrolling the box or its holder hides it (review 2, finding 4)", () => {
    const holder = document.createElement("div");
    const transcript = document.createElement("div");
    document.body.append(transcript, holder);
    const ta = document.createElement("textarea");
    holder.append(ta);
    ta.focus();
    type(ta, "30 + 20 =");
    transcript.dispatchEvent(new Event("scroll"));
    expect(shownSum()?.ghost).toBe(" 50");
    ta.dispatchEvent(new Event("scroll"));
    expect(shownSum()).toBeNull();
    type(ta, "");
    expect(shownSum()).not.toBeNull();
    holder.dispatchEvent(new Event("scroll"));
    expect(shownSum()).toBeNull();
    type(ta, "");
    document.dispatchEvent(new Event("scroll"));
    expect(shownSum()).toBeNull();
  });
  it("not in search, password or data-no-swap boxes", () => {
    type(box("input", { type: "search" }), "1 + 1 =");
    expect(shownSum()).toBeNull();
    type(box("input", { type: "password" }), "1 + 1 =");
    expect(shownSum()).toBeNull();
    type(box("textarea", { "data-no-swap": "" }), "1 + 1 =");
    expect(shownSum()).toBeNull();
  });
  it("the math switch off: no answer", () => {
    sumAnswers.on = false;
    const ta = box();
    type(ta, "1 + 1 =");
    expect(shownSum()).toBeNull();
    key(ta, "Tab");
    expect(ta.value).toBe("1 + 1 =");
  });
});

describe("the CodeMirror boxes (formatted message box, edit box, note editor)", () => {
  beforeEach(() => {
    sumAnswers.on = true;
  });
  function editor(doc: string) {
    const parent = document.createElement("div");
    document.body.append(parent);
    return new EditorView({
      state: EditorState.create({ doc, selection: { anchor: doc.length }, extensions: [history(), sumGhostExtension()] }),
      parent,
    });
  }
  const press = (view: EditorView, k: string) =>
    runScopeHandlers(view, new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }), "editor");

  it("shows the answer as a widget; Tab takes it; one undo takes it back", () => {
    const view = editor("30 + 20 + 200 + 600 + 150 + 35 =");
    expect(view.state.field(sumGhostField)?.text).toBe(" 1035");
    expect(view.dom.querySelector(".cm-sum-ghost")?.textContent).toContain("1035");
    expect(view.state.doc.toString()).toBe("30 + 20 + 200 + 600 + 150 + 35 =");
    expect(press(view, "Tab")).toBe(true);
    expect(view.state.doc.toString()).toBe("30 + 20 + 200 + 600 + 150 + 35 = 1035");
    undo(view);
    expect(view.state.doc.toString()).toBe("30 + 20 + 200 + 600 + 150 + 35 =");
    view.destroy();
  });
  it("→ at the end takes it; no sum, Tab is not taken", () => {
    const view = editor("2 * 21 =");
    expect(press(view, "ArrowRight")).toBe(true);
    expect(view.state.doc.toString()).toBe("2 * 21 = 42");
    const plain = editor("hello");
    expect(press(plain, "Tab")).toBe(false);
    view.destroy();
    plain.destroy();
  });
  it("tells the composer while its answer shows; Escape hides it, taken (review 2, finding 8)", () => {
    const view = editor("1 + 1 =");
    expect(sumShown.box).toBe(view.contentDOM);
    const e = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
    view.contentDOM.dispatchEvent(e);
    expect(e.defaultPrevented).toBe(true);
    expect(view.state.field(sumGhostField)?.hidden).toBe(true);
    expect(sumShown.box).toBeNull();
    view.destroy();
  });
  it("switch off: nothing", () => {
    sumAnswers.on = false;
    const view = editor("1 + 1 =");
    expect(view.state.field(sumGhostField)).toBeNull();
    view.destroy();
  });
});

describe("the math switch (where thinking stood)", () => {
  it("on by default, remembered off and on", () => {
    const store = new Map<string, string>();
    const s = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) };
    expect(loadSumAnswers(s)).toBe(true);
    saveSumAnswers(false, s);
    expect(loadSumAnswers(s)).toBe(false);
    saveSumAnswers(true, s);
    expect(loadSumAnswers(s)).toBe(true);
  });
  it("the toggle flips it and keeps it", () => {
    sumAnswers.on = true;
    toggleSumAnswers();
    expect(sumAnswers.on).toBe(false);
    expect(loadSumAnswers()).toBe(false);
    toggleSumAnswers();
    expect(sumAnswers.on).toBe(true);
    expect(loadSumAnswers()).toBe(true);
  });
});
