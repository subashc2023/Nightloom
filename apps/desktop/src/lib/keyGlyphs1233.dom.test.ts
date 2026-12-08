// @vitest-environment happy-dom
/*
 * Item 1233 (his shot 2026-12-08: arrow keys in a table cell filled it with "□□□□□□□"): macOS function-key
 * glyphs (U+F700–U+F747) never enter the composer — not from a cell's input, not from any edit, not from a
 * draft saved with them — and an arrow in a cell is the cell's own caret move (default prevented).
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { EditorView } from "@codemirror/view";
import { boxDrawing, composerState, composerStateFor, composerTheme } from "./composerEditor";
import { stripKeyGlyphs } from "./keyGlyphs";

vi.hoisted(() => {
  if (!("ResizeObserver" in globalThis)) {
    (globalThis as { ResizeObserver?: unknown }).ResizeObserver = class {
      observe() {}
      unobserve() {}
      disconnect() {}
    };
  }
});

const UP = "";
const RIGHT = "";
const TABLE = ["| Vertex | distTo[] | edgeTo[] |", "|---|---|---|", "| 3 | inf | 1 |"].join("\n");

let view: EditorView | null = null;
afterEach(() => {
  view?.destroy();
  view = null;
  document.body.replaceChildren();
});

function mount(text: string): HTMLTextAreaElement[] {
  const parent = document.createElement("div");
  document.body.appendChild(parent);
  view = new EditorView({ state: composerState(text, [composerTheme, boxDrawing.of("plain")], 0, false), parent });
  return Array.from(view.contentDOM.querySelectorAll<HTMLTextAreaElement>("textarea.cm-cgrid-cell"));
}

function key(ta: HTMLTextAreaElement, k: string, mods: KeyboardEventInit = {}): KeyboardEvent {
  const e = new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...mods });
  ta.dispatchEvent(e);
  return e;
}

describe("item 1233: arrow keys in a table cell move its caret and never type a glyph", () => {
  it("← → ↑ ↓ in a cell are handled (default prevented) and move the caret within it", () => {
    const cells = mount(TABLE);
    const ta = cells.find((c) => c.value === "inf")!;
    ta.focus();
    ta.setSelectionRange(1, 1);
    expect(key(ta, "ArrowRight").defaultPrevented).toBe(true);
    expect([ta.selectionStart, ta.selectionEnd]).toEqual([2, 2]);
    expect(key(ta, "ArrowLeft").defaultPrevented).toBe(true);
    expect(ta.selectionStart).toBe(1);
    expect(key(ta, "ArrowRight", { shiftKey: true }).defaultPrevented).toBe(true);
    expect([ta.selectionStart, ta.selectionEnd]).toEqual([1, 2]);
    ta.setSelectionRange(1, 1);
    expect(key(ta, "ArrowDown").defaultPrevented).toBe(true);
    expect(ta.selectionStart).toBe(3);
    expect(key(ta, "ArrowUp").defaultPrevented).toBe(true);
    expect(ta.selectionStart).toBe(0);
    expect(key(ta, "ArrowRight", { metaKey: true }).defaultPrevented).toBe(true);
    expect(ta.selectionStart).toBe(3);
    expect(ta.value).toBe("inf");
    expect(view!.state.doc.toString()).toBe(TABLE);
  });

  it("a glyph that reaches a cell as input is taken out of the cell and never written to the text", () => {
    const cells = mount(TABLE);
    const ta = cells.find((c) => c.value === "1")!;
    ta.focus();
    ta.value = "1" + RIGHT + RIGHT + "2";
    ta.setSelectionRange(3, 3);
    ta.dispatchEvent(new Event("input", { bubbles: true }));
    expect(ta.value).toBe("12");
    expect(ta.selectionStart).toBe(1);
    expect(view!.state.doc.toString()).toContain("| 3 | inf | 12 |");
    expect(view!.state.doc.toString()).not.toMatch(/[-]/);
  });

  it("no edit of the box's text can insert one (typed, pasted, any transaction)", () => {
    mount("hello");
    view!.dispatch({ changes: { from: 5, insert: ` a${UP}b${RIGHT}` }, userEvent: "input.type" });
    expect(view!.state.doc.toString()).toBe("hello ab");
  });

  it("a draft saved with them loads without them (both ways the box loads a draft)", () => {
    const saved = TABLE.replace("| 1 |", `| ${RIGHT.repeat(7)} |`);
    expect(composerState(saved).doc.toString()).toBe(TABLE.replace("| 1 |", "|  |"));
    expect(composerStateFor(null, saved).doc.toString()).not.toMatch(/[-]/);
    expect(stripKeyGlyphs("Apple  kept")).toBe("Apple  kept");
  });
});
