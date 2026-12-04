/**
 * Item 1127 in the CodeMirror boxes (the formatted message box and edit box, `LiveBox`; the note editor): the typed
 * key lands as CodeMirror's typing, then the swap follows as a transaction of its own in the history
 * (`isolateHistory` "full"), so one ⌘Z gives back the `->` / `* ` he typed. Rules: typedSwap.ts.
 */
import { isolateHistory } from "@codemirror/commands";
import type { Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { typedSwap } from "./typedSwap";

/** The text around `pos` the rules read: the whole text up to the line's end (fences above count). */
function upTo(view: EditorView, pos: number): string {
  return view.state.doc.sliceString(0, view.state.doc.lineAt(pos).to);
}

export function typedSwapExtension(): Extension {
  return EditorView.inputHandler.of((view, from, to, text) => {
    if (view.composing || from !== to || (text !== ">" && text !== " ")) return false;
    // Cheap first look on the line, so the common space costs nothing.
    const line = view.state.doc.lineAt(from);
    const head = line.text.slice(0, from - line.from) + text;
    if (text === ">" ? !head.endsWith("->") : !/^[ \t]*\* $/.test(head)) return false;
    view.dispatch({
      changes: { from, to, insert: text },
      selection: { anchor: from + text.length },
      userEvent: "input.type",
      scrollIntoView: true,
    });
    const caret = from + text.length;
    const s = typedSwap(upTo(view, caret), caret);
    if (s) {
      view.dispatch({
        changes: { from: s.from, to: s.to, insert: s.insert },
        selection: { anchor: s.from + s.insert.length },
        userEvent: "input.autoformat",
        annotations: isolateHistory.of("full"),
      });
    }
    return true;
  });
}
