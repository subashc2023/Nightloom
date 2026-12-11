/**
 * Item 1135 in the CodeMirror boxes (the formatted message box and edit box, `LiveBox`; the note editor) — the same
 * boxes as 1127's `typedSwapExtension`. A sum ending in `=` at the caret (`sumAnswer.ts`) shows its answer as a dim
 * widget after the caret; Tab, or → at the line's end, puts it in (its own undo step); any other key hides it until
 * the text changes. Off when the "math" switch is (`sumPrefs.svelte.ts`).
 */
import { Prec, StateEffect, StateField, type EditorState, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, WidgetType, keymap, type DecorationSet } from "@codemirror/view";
import { sumGhostAt } from "./sumAnswer";
import { sumAnswers, sumShown } from "./sumPrefs.svelte";

/** `back`: item 1256 — the answer goes that many characters before the caret (inside a formula's closing `$`). */
type Ghost = { text: string; at: number; back: number; hidden: boolean } | null;

const hideSumEffect = StateEffect.define<null>();

function compute(state: EditorState): { text: string; at: number; back: number } | null {
  if (!sumAnswers.on) return null;
  const sel = state.selection.main;
  if (!sel.empty) return null;
  const line = state.doc.lineAt(sel.head);
  const g = sumGhostAt(line.text, sel.head - line.from);
  return g ? { text: g.text, at: sel.head, back: g.back } : null;
}

class SumWidget extends WidgetType {
  constructor(readonly text: string) {
    super();
  }
  eq(o: SumWidget): boolean {
    return o.text === this.text;
  }
  toDOM(): HTMLElement {
    const el = document.createElement("span");
    el.className = "cm-sum-ghost";
    el.setAttribute("aria-hidden", "true");
    el.textContent = this.text;
    const key = document.createElement("span");
    key.className = "cm-sum-ghost-key";
    key.textContent = "Tab";
    el.append(key);
    return el;
  }
  ignoreEvent(): boolean {
    return true;
  }
}

export const sumGhostField = StateField.define<Ghost>({
  create: (state) => {
    const g = compute(state);
    return g ? { ...g, hidden: false } : null;
  },
  update(value, tr) {
    if (tr.effects.some((e) => e.is(hideSumEffect))) return value ? { ...value, hidden: true } : null;
    if (!tr.docChanged && !tr.selection) return value;
    const g = compute(tr.state);
    if (!g) return null;
    // A caret move with the text unchanged keeps a hidden ghost hidden.
    const hidden = !tr.docChanged && !!value?.hidden && value.text === g.text && value.at === g.at;
    return { ...g, hidden };
  },
  provide: (f) =>
    EditorView.decorations.from(f, (g): DecorationSet =>
      g && !g.hidden ? Decoration.set([Decoration.widget({ widget: new SumWidget(g.text), side: 1 }).range(g.at)]) : Decoration.none,
    ),
});

/** Put the shown answer in at the caret. */
export function acceptSumCm(view: EditorView): boolean {
  const g = view.state.field(sumGhostField, false);
  if (!g || g.hidden || view.state.selection.main.head !== g.at) return false;
  view.dispatch({
    changes: { from: g.at - g.back, insert: g.text },
    selection: { anchor: g.at + g.text.length },
    userEvent: "input.complete",
    scrollIntoView: true,
  });
  return true;
}

const MODIFIERS = new Set(["Shift", "Meta", "Control", "Alt", "CapsLock", "Fn"]);

/** Tells the composer whether this box's answer is on screen (`sumShown`), so the maths bar can come back. */
const publishShown = ViewPlugin.fromClass(
  class {
    constructor(readonly view: EditorView) {
      this.publish();
    }
    update(): void {
      this.publish();
    }
    publish(): void {
      const g = this.view.state.field(sumGhostField, false);
      const box = this.view.contentDOM;
      if (g && !g.hidden) {
        if (sumShown.box !== box) sumShown.box = box;
      } else if (sumShown.box === box) sumShown.box = null;
    }
    destroy(): void {
      if (sumShown.box === this.view.contentDOM) sumShown.box = null;
    }
  },
);

export function sumGhostExtension(): Extension {
  return [
    sumGhostField,
    publishShown,
    Prec.highest(
      keymap.of([
        { key: "Tab", run: acceptSumCm },
        {
          key: "ArrowRight",
          run: (view) => {
            const head = view.state.selection.main.head;
            const line = view.state.doc.lineAt(head);
            return view.state.doc.sliceString(head, line.to).trim() === "" && acceptSumCm(view);
          },
        },
      ]),
    ),
    Prec.highest(
      EditorView.domEventHandlers({
        keydown(e, view) {
          const g = view.state.field(sumGhostField, false);
          if (!g || g.hidden || MODIFIERS.has(e.key) || e.key === "Tab" || e.key === "ArrowRight") return false;
          view.dispatch({ effects: hideSumEffect.of(null) });
          // Escape is the answer's own dismiss, taken (review 2, finding 8): not also the maths bar's or the card's.
          if (e.key === "Escape" && !e.isComposing) {
            e.preventDefault();
            e.stopPropagation();
            return true;
          }
          // Any other key leaves it; the key does what it does.
          return false;
        },
      }),
    ),
    EditorView.baseTheme({
      ".cm-sum-ghost": { opacity: "0.6", pointerEvents: "none", whiteSpace: "pre" },
      ".cm-sum-ghost-key": {
        marginLeft: "6px",
        fontSize: "10px",
        padding: "0 4px",
        border: "1px solid rgba(128,128,128,.4)",
        borderRadius: "4px",
        verticalAlign: "middle",
      },
    }),
  ];
}
