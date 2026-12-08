/**
 * The message box with its formatting drawn in place (nightshift item 276,
 * his pick "option 1, Notion-style", 2026-10-01): a finished `$$\hat{p}$$`
 * shows as the typeset equation inside the composer, `**bold**`, `*italic*`
 * and `# headings` show styled with their marks hidden, and wherever the
 * cursor or the selection is, the source comes back — the shape the note
 * editor (`noteEditor.ts`, backlog 150) already has, cut down to what a
 * message needs and sized for a message box rather than a page.
 *
 * The text is the message. Nothing here writes to it: every decoration is
 * drawn over the document, and the keymap is the plain one a textarea has
 * (no list continuation, no indentation, no comment toggles), so what he
 * types, what the draft store keeps and what Send sends are the same string
 * the plain box would have produced. `composerState` and its test pin it.
 *
 * Off (the default), the composer is the textarea it always was; this file
 * is not loaded into the box at all.
 */
import { EditorSelection, EditorState, Facet, Prec, StateEffect, StateField, Transaction, type Extension, type Range } from "@codemirror/state";
import { typedSwapExtension } from "./typedSwapCm";
import { sumGhostExtension } from "./sumGhostCm";
import { Decoration, EditorView, RectangleMarker, WidgetType, drawSelection, keymap, layer, type DecorationSet } from "@codemirror/view";
import { LanguageSupport, ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import { markdownLanguage } from "@codemirror/lang-markdown";
import { history, historyKeymap, insertNewline, isolateHistory, standardKeymap } from "@codemirror/commands";
import { findFences } from "./codeDetect";
import { keptEditorState } from "./editorHistory";
import { LANGUAGES, segments } from "./codeHighlight";
import { findMath, typedMathOk, type MathSpan } from "./math";
import { renderMathHtml, renderReply } from "./markdown";
import { quoteLine, quoteNeedsRender, quoteRuns } from "./replyQuote.svelte";
import { crossesLine } from "./emphasisLines";
import { findBoxLinks, openHint } from "./boxLinks";
import { KEY_GLYPHS, hasKeyGlyphs, stripKeyGlyphs } from "./keyGlyphs";
import { GridBackWidget, TableGridWidget, focusGridAt, gridEdit, showGridSource, sourceShown, tableBlocks, tableGridSupport, tablePicked } from "./tableGrid";

/**
 * What the box draws (item 689): "all" with the Format switch on; "plain"
 * for the plain box while it holds a table — the grid, and quote lines and
 * code blocks as the plain box's layer (`BoxLayer.svelte`) draws them, the
 * text round them left plain.
 */
export type BoxDrawing = "all" | "plain";
export const boxDrawing = Facet.define<BoxDrawing, BoxDrawing>({ combine: (v) => v[v.length - 1] ?? "all" });
const PLAIN_KINDS = new Set<LiveKind>(["table", "quote", "quote-render", "codeblock", "link"]);

/** Node types whose content is code: nothing inside is math or emphasis. */
const CODE_NODES = new Set(["InlineCode", "FencedCode", "CodeBlock", "HTMLBlock", "CommentBlock"]);

/**
 * Whether the box has the keyboard focus. Unfocused, nothing is open: the
 * whole draft is drawn, so a formula he finished and clicked away from — or
 * a box he came back to — reads typeset. Set by `focusChange` below; a state
 * made without it (the suite) counts as focused.
 */
export const setFocused = StateEffect.define<boolean>();
const focusField = StateField.define<boolean>({
  create: () => false,
  update(value, tr) {
    for (const e of tr.effects) if (e.is(setFocused)) return e.value;
    return value;
  },
});
const focusChange = EditorView.focusChangeEffect.of((_state, focusing) => setFocused.of(focusing));

function focused(state: EditorState): boolean {
  return state.field(focusField, false) ?? true;
}

/**
 * Is a span `[from, to)` open — the cursor in it, or the selection over
 * it? The end is excluded: the caret just past a closing `$$` or `**`, which
 * is where it is the moment he finishes typing one, leaves it drawn. Arrow
 * keys still step in — ← from past the end crosses the drawn span and lands
 * inside the source, or just before it, which opens it.
 */
function touches(state: EditorState, from: number, to: number): boolean {
  if (!focused(state)) return false;
  for (const r of state.selection.ranges) {
    if (r.empty ? r.head >= from && r.head < to : r.from < to && r.to > from) return true;
  }
  return false;
}

/**
 * A formula's open rule (fix pass, 2026-10-01): open only with the caret
 * strictly inside it or a selection over it. The caret just before a
 * formula is a place he puts it to type in front of one (Home, a click at
 * the row's start, ← off the source), so the formula stays drawn there, as
 * it does with the caret just past it. ← and → still step into the source
 * one character at a time from either side, and a click on it opens it.
 */
function inside(state: EditorState, from: number, to: number): boolean {
  if (!focused(state)) return false;
  for (const r of state.selection.ranges) {
    if (r.empty ? r.head > from && r.head < to : r.from < to && r.to > from) return true;
  }
  return false;
}

/** Is the cursor (any range) on one of the lines `[from, to]` covers, ends included? */
function onLines(state: EditorState, from: number, to: number): boolean {
  if (!focused(state)) return false;
  const a = state.doc.lineAt(from).from;
  const b = state.doc.lineAt(to).to;
  for (const r of state.selection.ranges) if (r.from <= b && r.to >= a) return true;
  return false;
}

/**
 * The composer's extra rule over the replies' `$…$` guards (`math.ts`): a
 * one-dollar span whose closing `$` runs straight into a word, or whose
 * opening one follows a word, is shell, not math — `$HOME/bin:$PATH`,
 * `echo $USER$HOST`, `a$b$c`. The replies' renderer keeps its own rules;
 * a message being typed meets far more shell than a reply does. Since item
 * 837 the rule lives in `math.ts` (`typedMathOk`), where his sent message
 * reads it too.
 */
export function composerMathOk(text: string, m: MathSpan): boolean {
  return typedMathOk(text, m);
}

/** What a stretch of the box is drawn as — the testable shape of the decorations. */
export type LiveKind = "math" | "math-block" | "heading" | "strong" | "em" | "strike" | "code" | "codeblock" | "quote" | "quote-render" | "table" | "link";
export interface LiveSpan {
  kind: LiveKind;
  from: number;
  to: number;
  /** The heading's level, 1–6. */
  level?: number;
  /** The source is showing because the cursor or selection is in it. */
  open: boolean;
  /** Item 696: where a link opens. */
  href?: string;
}

/**
 * Where an emphasis run made of `*` sits inside a word on either side —
 * `2*3*4`, `a*b*c`. CommonMark makes those emphasis; in a chat message they
 * are arithmetic and globs far more often, so they stay text. `_` already
 * stays text inside a word (`snake_case_names`) by CommonMark's own rule.
 */
function intrawordStar(doc: string, from: number, to: number): boolean {
  if (doc[from] !== "*") return false;
  const before = from > 0 ? doc[from - 1] : "";
  const after = to < doc.length ? doc[to] : "";
  return /[A-Za-z0-9]/.test(before) || /[A-Za-z0-9]/.test(after);
}

/**
 * An emphasis run with its own mark character just outside it — `**bold*`
 * is `*` then `*bold*` to CommonMark, `*a**` is `*a*` then `*` — is a run
 * half typed (or half deleted), not the one he means: drawn, `**bold*`
 * would flash italic for one keystroke before `**bold**` turns bold. A mark
 * outside that belongs to an enclosing run (`***a***`) does not count.
 */
interface TreeNode {
  readonly from: number;
  readonly to: number;
  readonly name: string;
  readonly parent: TreeNode | null;
}
function strayMark(node: TreeNode, text: string): boolean {
  const ch = text[node.from];
  const parent = node.parent;
  const nested = (side: "from" | "to") =>
    parent !== null &&
    /Emphasis|Strikethrough/.test(parent.name) &&
    (side === "from" ? parent.from < node.from : parent.to > node.to);
  if (node.from > 0 && text[node.from - 1] === ch && !nested("from")) return true;
  if (node.to < text.length && text[node.to] === ch && !nested("to")) return true;
  return false;
}

/**
 * Every formatted stretch of the box, in document order, from the state as
 * it stands. Pure over the state, so the suite reads it without a DOM; the
 * decorations below are drawn from exactly this list.
 */
export function liveSpans(state: EditorState): LiveSpan[] {
  const doc = state.doc;
  const text = doc.toString();
  const tree = ensureSyntaxTree(state, doc.length, 100) ?? syntaxTree(state);
  const out: LiveSpan[] = [];
  const code: [number, number][] = [];

  tree.iterate({
    enter(node) {
      if (CODE_NODES.has(node.name)) code.push([node.from, node.to]);
    },
  });
  const inCode = (from: number, to: number) => code.some(([a, b]) => from < b && to > a);

  // Item 689: a table is a grid unless he asked for its source; nothing
  // inside a grid is drawn on its own.
  const tables = tableBlocks(state).map((t) => ({ ...t, open: sourceShown(state, t.from) }));
  const inGrid = (from: number, to: number) => tables.some((t) => !t.open && from < t.to && to > t.from);
  for (const t of tables) out.push({ kind: "table", from: t.from, to: t.to, open: t.open });

  // Item 470 follow-up (2026-11-02): a quote with maths or Markdown is drawn
  // whole, typeset, as the plain box's layer draws it (`BoxLayer.svelte`),
  // and shows its source — every line with its bar — while the caret is on
  // one of its lines. Before, a `$$…$$` over several quote lines was one
  // formula holding the `> ` markers (typeset as ">" signs, no bar), and a
  // quote line with `$a$` in it lost its bar. Nothing inside such a quote is
  // drawn on its own.
  const rendered = quoteRuns(text)
    .filter((r) => quoteNeedsRender(r.src) && !inCode(r.start, r.start + 1))
    .map((r) => ({ ...r, open: onLines(state, r.start, r.end) }));
  const inRendered = (from: number, to: number) => rendered.some((r) => from < r.end && to > r.start);
  for (const r of rendered) out.push({ kind: "quote-render", from: r.start, to: r.end, open: r.open });

  // Math first: what a formula holds (`$a*b*c$` parses as emphasis) is the
  // formula's, so nothing else is drawn over one.
  const maths = findMath(text).filter(
    (m) => !inCode(m.from, m.to) && !inRendered(m.from, m.to) && composerMathOk(text, m),
  );
  const inMath = (from: number, to: number) => maths.some((m) => from < m.to && to > m.from);
  for (const m of maths) {
    const first = doc.lineAt(m.from);
    const last = doc.lineAt(m.to);
    const alone =
      m.display &&
      doc.sliceString(first.from, m.from).trim() === "" &&
      doc.sliceString(m.to, last.to).trim() === "";
    // Open by the formula's own span, never its whole row: the rest of
    // the row is his to click into (his second bug, 2026-10-01).
    const open = inside(state, m.from, m.to);
    if (alone && (m.block || first.number !== last.number)) {
      out.push({ kind: "math-block", from: m.from, to: m.to, open });
    } else {
      out.push({ kind: "math", from: m.from, to: m.to, open });
    }
  }

  tree.iterate({
    enter(node) {
      const { from, to, name } = node;
      if (maths.some((m) => from >= m.from && to <= m.to)) return false;
      if (rendered.some((r) => from >= r.start && to <= r.end)) return false;
      const heading = /^ATXHeading(\d)$/.exec(name);
      if (heading) {
        // A bare `#` (typing toward `#hashtag`) is an empty heading to
        // CommonMark; drawn as one it would jump in size for a keystroke.
        const mark = node.node.getChild("HeaderMark");
        const body = doc.sliceString(mark ? mark.to : from, to).replace(/#+\s*$/, "").trim();
        if (!body) return false;
        out.push({ kind: "heading", from, to, level: Number(heading[1]), open: onLines(state, from, to) });
        return;
      }
      switch (name) {
        case "Emphasis":
        case "StrongEmphasis":
        case "Strikethrough": {
          if (inMath(from, to)) return false;
          if (name !== "Strikethrough" && intrawordStar(text, from, to)) return;
          if (strayMark(node.node, text)) return;
          // Item 670: a run never crosses a line break (`emphasisLines.ts`).
          if (crossesLine(text, from, to)) return;
          const kind = name === "Emphasis" ? "em" : name === "StrongEmphasis" ? "strong" : "strike";
          out.push({ kind, from, to, open: touches(state, from, to) });
          return;
        }
        case "InlineCode":
          if (inMath(from, to)) return false;
          out.push({ kind: "code", from, to, open: touches(state, from, to) });
          return false;
        case "FencedCode":
          out.push({ kind: "codeblock", from, to, open: onLines(state, from, to) });
          return false;
      }
    },
  });

  // Item 696: links (a bare URL, a `[text](url)`), in the link colour,
  // Format on and off; never inside code (`boxLinks.ts`), a formula or a
  // typeset quote. Drawn over the source, which stays as typed.
  for (const l of findBoxLinks(text)) {
    if (inMath(l.from, l.to) || inRendered(l.from, l.to)) continue;
    out.push({ kind: "link", from: l.from, to: l.to, href: l.href, open: false });
  }

  // Quote lines as the plain box's layer draws them (item 223): the same
  // per-line rule, so a quote looks the same with the toggle on or off.
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    // A drawn quote's lines are under its block; an open one's keep their bar.
    if (rendered.some((r) => !r.open && line.from >= r.start && line.to <= r.end)) continue;
    if (quoteLine(line.text) && !inMath(line.from, line.to) && !inCode(line.from, line.to)) {
      out.push({ kind: "quote", from: line.from, to: line.to, open: false });
    }
  }

  return out.filter((s) => s.kind === "table" || !inGrid(s.from, s.to)).sort((a, b) => a.from - b.from || a.to - b.to);
}

/**
 * A formula drawn in the box: an inline element as wide as the formula. A
 * click on it opens the source with the caret just inside the opening
 * delimiter; a click anywhere else is CodeMirror's, so it places the caret.
 */
class ComposerMathWidget extends WidgetType {
  constructor(
    readonly tex: string,
    readonly display: boolean,
    readonly openLen: number,
  ) {
    super();
  }
  eq(other: ComposerMathWidget): boolean {
    return other.tex === this.tex && other.display === this.display && other.openLen === this.openLen;
  }
  toDOM(view: EditorView): HTMLElement {
    const el = document.createElement("span");
    el.className = this.display ? "cm-nmath cm-cmath-display" : "cm-nmath";
    el.innerHTML = renderMathHtml(this.tex, this.display);
    el.dataset.tip = "Click to edit the formula";
    el.addEventListener("mousedown", (e: MouseEvent) => {
      if (e.button !== 0 || e.shiftKey) return;
      e.preventDefault();
      // Read from the DOM, not kept on the widget: an equal widget is
      // reused after an edit that moved it.
      const at = view.posAtDOM(el);
      view.dispatch({ selection: EditorSelection.cursor(Math.min(view.state.doc.length, at + this.openLen)) });
      view.focus();
    });
    return el;
  }
  ignoreEvent(e: Event): boolean {
    // Its own mousedown handles a plain click; a shift-click extends the
    // selection as it would over text.
    return !(e instanceof MouseEvent && e.shiftKey);
  }
}

/**
 * A quote with maths or Markdown, drawn typeset with its bar (item 470
 * follow-up), as a block over its lines. A click opens its source with the
 * caret after the first line's `> `; the text sent is the source, unchanged.
 */
class QuoteRenderWidget extends WidgetType {
  constructor(
    readonly src: string,
    readonly markerLen: number,
  ) {
    super();
  }
  eq(other: QuoteRenderWidget): boolean {
    return other.src === this.src && other.markerLen === this.markerLen;
  }
  toDOM(view: EditorView): HTMLElement {
    const el = document.createElement("div");
    el.className = "cm-cqrender markdown";
    el.dataset.quoteRender = "";
    el.innerHTML = renderReply(this.src);
    el.addEventListener("mousedown", (e: MouseEvent) => {
      if (e.button !== 0 || e.shiftKey) return;
      e.preventDefault();
      const at = view.posAtDOM(el);
      view.dispatch({ selection: EditorSelection.cursor(Math.min(view.state.doc.length, at + this.markerLen)) });
      view.focus();
    });
    return el;
  }
  ignoreEvent(e: Event): boolean {
    return !(e instanceof MouseEvent && e.shiftKey);
  }
}

const hide = Decoration.replace({});
/** A mark shown because the cursor is in its span: there, dimmed. */
const shown = Decoration.mark({ class: "cm-cmark" });
/** A formula's source while it is open: set as code, so it reads as TeX. */
const source = Decoration.mark({ class: "cm-cmathsrc" });

/**
 * A code block's language label (item 315), at the end of its opening
 * fence line: a pick rewrites only the fence's info string — the change a
 * keystroke would make, so it is in the box's undo like one.
 */
class CodeLangWidget extends WidgetType {
  constructor(
    readonly info: string,
    readonly lang: string | null,
  ) {
    super();
  }
  eq(o: CodeLangWidget): boolean {
    return o.info === this.info && o.lang === this.lang;
  }
  toDOM(view: EditorView): HTMLElement {
    const sel = document.createElement("select");
    sel.className = "cm-ccodelang";
    sel.setAttribute("aria-label", "Code block language");
    const opts = this.lang ? [] : [{ id: this.info, label: this.info || "code" }];
    for (const o of [...opts, ...LANGUAGES]) {
      const el = document.createElement("option");
      el.value = o.id;
      el.textContent = o.label;
      sel.append(el);
    }
    sel.value = this.lang ?? this.info;
    sel.addEventListener("mousedown", (e) => e.stopPropagation());
    sel.addEventListener("change", () => {
      const at = view.posAtDOM(sel);
      const line = view.state.doc.lineAt(at);
      const f = findFences(view.state.doc.toString()).find((x) => x.start === line.from);
      if (f) view.dispatch({ changes: { from: f.infoFrom, to: f.infoTo, insert: sel.value }, userEvent: "input" });
    });
    return sel;
  }
  ignoreEvent(): boolean {
    return true;
  }
}

/** Item 315: each fenced block's body coloured and its label on the fence. */
function codeDecorations(state: EditorState, out: Range<Decoration>[]): void {
  const text = state.doc.toString();
  for (const f of findFences(text)) {
    const firstLine = state.doc.lineAt(f.start);
    out.push(Decoration.widget({ widget: new CodeLangWidget(f.info, f.lang), side: 1 }).range(firstLine.to));
    let at = f.bodyFrom;
    for (const sg of segments(text.slice(f.bodyFrom, f.bodyTo), f.info)) {
      if (sg.cls) out.push(Decoration.mark({ class: sg.cls }).range(at, at + sg.text.length));
      at += sg.text.length;
    }
  }
}

/** The decorations for the state as it stands, drawn from `liveSpans`. */
export function composerDecorations(state: EditorState): DecorationSet {
  const doc = state.doc;
  const tree = syntaxTree(state);
  const out: Range<Decoration>[] = [];
  const marks = (from: number, to: number, names: string[]): { from: number; to: number }[] => {
    const found: { from: number; to: number }[] = [];
    tree.iterate({
      from,
      to,
      enter(n) {
        if (n.from < from || n.to > to) return;
        if (names.includes(n.name)) found.push({ from: n.from, to: n.to });
      },
    });
    return found;
  };

  const plain = state.facet(boxDrawing) === "plain";
  for (const s of liveSpans(state)) {
    if (plain && !PLAIN_KINDS.has(s.kind)) continue;
    switch (s.kind) {
      case "table": {
        if (s.open) {
          out.push(Decoration.widget({ widget: new GridBackWidget(s.from), side: 1 }).range(doc.lineAt(s.from).to));
          break;
        }
        const widget = new TableGridWidget(doc.sliceString(s.from, s.to), tablePicked(state, s));
        out.push(Decoration.replace({ widget, block: true }).range(s.from, s.to));
        break;
      }
      case "math": {
        if (s.open) {
          out.push(source.range(s.from, s.to));
          break;
        }
        const m = findMath(doc.sliceString(s.from, s.to))[0];
        if (!m) break;
        out.push(
          // A `$$…$$` among words is set in text style: a display block
          // would split the line it stands in.
          Decoration.replace({ widget: new ComposerMathWidget(m.tex, false, m.openLen) }).range(s.from, s.to),
        );
        break;
      }
      case "math-block": {
        if (s.open) {
          out.push(source.range(s.from, s.to));
          break;
        }
        const m = findMath(doc.sliceString(s.from, s.to))[0];
        if (!m) break;
        // Set display-style, but as an inline widget over the formula's own
        // span — never a block over its rows. Pass 1 drew a block widget over
        // the whole row: it filled the box's width, took every click on the
        // row, and left no caret position before or after it (his second
        // bug). Inline, the widget is as wide as the formula, a click beside
        // it places the caret, and Home / End / ← / → reach both sides. A
        // multi-line `$$ … $$` is one inline widget over its line breaks.
        out.push(Decoration.replace({ widget: new ComposerMathWidget(m.tex, true, m.openLen) }).range(s.from, s.to));
        break;
      }
      case "heading": {
        out.push(Decoration.line({ class: `cm-ch cm-ch${s.level}` }).range(doc.lineAt(s.from).from));
        const hm = marks(s.from, s.to, ["HeaderMark"]);
        if (s.open) {
          for (const m of hm) out.push(shown.range(m.from, m.to));
          break;
        }
        // The leading `#`s and the space after them; a closing run
        // (`## Title ##`) when there is one.
        const lead = hm[0];
        if (lead) {
          const after = doc.sliceString(lead.to, lead.to + 1) === " " ? lead.to + 1 : lead.to;
          out.push(hide.range(lead.from, after));
        }
        if (hm.length > 1) {
          const tail = hm[hm.length - 1];
          out.push(hide.range(tail.from, tail.to));
        }
        break;
      }
      case "strong":
      case "em":
      case "strike": {
        const cls = s.kind === "em" ? "cm-cem" : s.kind === "strong" ? "cm-cstrong" : "cm-cstrike";
        out.push(Decoration.mark({ class: cls }).range(s.from, s.to));
        const name = s.kind === "strike" ? "StrikethroughMark" : "EmphasisMark";
        // Only this span's own marks: a nested `***a***` is two spans, each
        // hiding its own.
        const own = marks(s.from, s.to, [name]).filter((m) => m.from === s.from || m.to === s.to);
        for (const m of own) out.push((s.open ? shown : hide).range(m.from, m.to));
        break;
      }
      case "code": {
        out.push(Decoration.mark({ class: "cm-ccode" }).range(s.from, s.to));
        if (s.open) break;
        for (const m of marks(s.from, s.to, ["CodeMark"])) out.push(hide.range(m.from, m.to));
        break;
      }
      case "codeblock": {
        for (let n = doc.lineAt(s.from).number, end = doc.lineAt(s.to).number; n <= end; n++) {
          const line = doc.line(n);
          const fence = n === doc.lineAt(s.from).number || (n === end && /^\s*(```|~~~)/.test(line.text));
          out.push(Decoration.line({ class: fence ? "cm-ccodeblock cm-cfence" : "cm-ccodeblock" }).range(line.from));
        }
        break;
      }
      case "quote-render": {
        if (s.open) break;
        const src = quoteRuns(doc.sliceString(s.from, s.to))[0]?.src;
        if (src === undefined) break;
        const q = quoteLine(doc.lineAt(s.from).text);
        out.push(
          Decoration.replace({ widget: new QuoteRenderWidget(src, q ? q.marker.length : 0), block: true }).range(
            s.from,
            s.to,
          ),
        );
        break;
      }
      case "link": {
        out.push(Decoration.mark({ class: "cm-clink", attributes: { "data-href": s.href ?? "" } }).range(s.from, s.to));
        break;
      }
      case "quote": {
        out.push(Decoration.line({ class: "cm-cquote" }).range(s.from));
        const q = quoteLine(doc.sliceString(s.from, s.to));
        if (q) out.push(Decoration.mark({ class: "cm-cqm" }).range(s.from, s.from + q.marker.length));
        break;
      }
    }
  }
  codeDecorations(state, out);
  return Decoration.set(out, true);
}

const livePreview = StateField.define<DecorationSet>({
  create: (state) => composerDecorations(state),
  update(value, tr) {
    const refocus = tr.effects.some((e) => e.is(setFocused) || e.is(showGridSource));
    return tr.docChanged || tr.selection || refocus || tr.reconfigured ? composerDecorations(tr.state) : value;
  },
  provide: (f) => EditorView.decorations.from(f),
});

/**
 * Item 652 (his bug 2026-11-11: a double-clicked word in a code block showed
 * no highlight). CodeMirror draws the selection in a layer *under* the text
 * (`z-index: -1`), so a ground painted on the lines themselves — the code
 * block's and inline code's `var(--well)` — covered it: the word was
 * selected but nothing showed. The grounds are drawn here instead, as their
 * own layer under the selection's (layers listed later sit lower), measured
 * from the decorated elements so they keep the look they had on the lines.
 */
export const codeGrounds: Parameters<typeof layer>[0] = {
  above: false,
  class: "cm-ccodegrounds",
  markers(view) {
    const out: RectangleMarker[] = [];
    const sc = view.scrollDOM;
    const r0 = sc.getBoundingClientRect();
    const left0 = r0.left - sc.scrollLeft * view.scaleX;
    const top0 = r0.top - sc.scrollTop * view.scaleY;
    for (const el of view.contentDOM.querySelectorAll(".cm-ccodeblock, .cm-ccode")) {
      const cls = el.classList.contains("cm-ccodeblock") ? "cm-ccodeground" : "cm-ccodeground cm-ccodeground-inline";
      for (const r of el.getClientRects()) {
        if (r.width <= 0 || r.height <= 0) continue;
        out.push(new RectangleMarker(cls, (r.left - left0) / view.scaleX, (r.top - top0) / view.scaleY, r.width / view.scaleX, r.height / view.scaleY));
      }
    }
    return out;
  },
  update: (u) => u.docChanged || u.selectionSet || u.viewportChanged || u.geometryChanged || u.heightChanged,
};
export const codeGroundLayer = layer(codeGrounds);

/**
 * The box's state for `text`, cursor at the end. The line separator is
 * CodeMirror's default — `\r\n`, `\r` and `\n` all read as a line break and
 * the text comes back joined with `\n` — which is what a textarea does to
 * a pasted or programmatically set value, so the two boxes agree.
 */
export function composerState(
  text: string,
  extensions: Extension[] = [],
  cursor = text.length,
  hasFocus: boolean | null = null,
): EditorState {
  // Item 1233: a function key's glyph saved in a draft before the fix is dropped when the box loads it.
  text = stripKeyGlyphs(text);
  const state0 = EditorState.create({ doc: text });
  const at = Math.max(0, Math.min(cursor, state0.doc.length));
  return EditorState.create({
    doc: text,
    selection: EditorSelection.cursor(at),
    extensions: composerStateExtensions(extensions, hasFocus),
  });
}

/**
 * Item 1233: no function-key glyph (U+F700–U+F747, `keyGlyphs.ts`) ever lands in the box's text, from any
 * edit — typed, pasted, or a table cell's text written back. The edit goes through and the glyphs it
 * inserted are taken out in the same step.
 */
const noKeyGlyphs = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged) return tr;
  const dels: { from: number; to: number }[] = [];
  tr.changes.iterChanges((_fa, _ta, fromB, _tb, ins) => {
    const s = ins.toString();
    if (!hasKeyGlyphs(s)) return;
    for (const m of s.matchAll(KEY_GLYPHS)) dels.push({ from: fromB + m.index, to: fromB + m.index + m[0].length });
  });
  return dels.length ? [tr, { changes: dels, sequential: true }] : tr;
});

/** `composerState`'s extensions: the box's own round the caller's. */
function composerStateExtensions(extensions: Extension[], hasFocus: boolean | null): Extension[] {
  return [
    noKeyGlyphs,
    new LanguageSupport(markdownLanguage),
    ...(hasFocus === null ? [] : [focusField.init(() => hasFocus), focusChange]),
    tableGridSupport(),
    livePreview,
    ...extensions,
    // After the caller's `drawSelection` (in `composerKeymap`): a later
    // layer sits lower, so the selection is drawn over the code grounds.
    codeGroundLayer,
  ];
}

/**
 * Item 934: the box's state for draft `key` — the one kept when a box last
 * left that draft (`keepEditorHistory`), its undo history with it, when the
 * draft's text is still what that box held; else `composerState`'s fresh
 * one. `cursor` null keeps the kept caret.
 */
export function composerStateFor(
  key: string | null,
  text: string,
  extensions: Extension[] = [],
  cursor: number | null = null,
  hasFocus: boolean | null = null,
): EditorState {
  text = stripKeyGlyphs(text);
  const doc = text.replace(/\r\n?/g, "\n");
  const back = key === null ? null : keptEditorState(key, doc, composerStateExtensions(extensions, hasFocus));
  if (!back) return composerState(text, extensions, cursor ?? text.length, hasFocus);
  if (cursor === null) return back;
  const at = Math.max(0, Math.min(cursor, back.doc.length));
  return back.update({ selection: EditorSelection.cursor(at), annotations: Transaction.addToHistory.of(false) }).state;
}

/**
 * The keys a textarea has and nothing more: cursor motion, selection,
 * deletion, select-all, undo and redo, and Enter / Shift-Enter as a bare
 * newline (no list continuation, no indentation). Everything the composer
 * itself does with a key — Enter to send, ↑ to take back, the menus — runs
 * first, from the composer's own handler.
 *
 * The selection is drawn by CodeMirror (`drawSelection`), not the browser
 * (item 386, his bug 2026-10-18): CodeMirror keeps only the rows in view in
 * the page, so the browser's own highlight after ⌘A over a 600-line paste
 * covered the ~18 rows that were there (1,815 of 60,491 characters,
 * measured in WebKit) though the whole text was selected. A drawn selection
 * covers every row he scrolls to. `composerTheme` gives it the textarea's
 * colours.
 */
export function composerKeymap(): Extension {
  return [
    drawSelection(),
    Prec.high(
      keymap.of([
        { key: "Enter", run: insertNewline, shift: insertNewline },
      ]),
    ),
    keymap.of([...standardKeymap.filter((b) => b.key !== "Enter"), ...historyKeymap]),
    history(),
    // Item 1127: `->` to →, `* ` at a line's start to a bullet, as typed.
    typedSwapExtension(),
    // Item 1135: a sum ending in = shows its answer (Tab takes it).
    sumGhostExtension(),
  ];
}

/**
 * Item 696: ⌘-click (Ctrl elsewhere) on a drawn link opens it through
 * `open` (the app's link route); a plain click is CodeMirror's and places
 * the caret (blocker 1994). Over a link the box says how to open it; with
 * ⌘ held it shows the pointer. Before CodeMirror's own mousedown, which
 * would take ⌘-click as "add a cursor".
 */
export function boxLinkClicks(open: (href: string) => void, mac: boolean): Extension {
  let over: HTMLElement | null = null;
  const linkOf = (t: EventTarget | null) => (t instanceof Element ? t.closest<HTMLElement>(".cm-clink[data-href]") : null);
  const mark = (view: EditorView, mod: boolean) => {
    for (const el of view.dom.querySelectorAll(".cm-clink-hot")) el.classList.remove("cm-clink-hot");
    const href = over?.dataset.href;
    if (href && mod) {
      for (const el of view.dom.querySelectorAll<HTMLElement>(".cm-clink[data-href]")) {
        if (el.dataset.href === href) el.classList.add("cm-clink-hot");
      }
    }
    view.dom.classList.toggle("cm-modlink", !!href && mod);
    if (href) view.dom.setAttribute("title", openHint(mac));
    else view.dom.removeAttribute("title");
  };
  const modOf = (e: MouseEvent | KeyboardEvent) => (mac ? e.metaKey : e.ctrlKey);
  return Prec.highest(
    EditorView.domEventHandlers({
      mousedown(e) {
        if (e.button !== 0 || !modOf(e)) return false;
        const href = linkOf(e.target)?.dataset.href;
        if (!href) return false;
        e.preventDefault();
        open(href);
        return true;
      },
      mousemove(e, view) {
        over = linkOf(e.target);
        mark(view, modOf(e));
        return false;
      },
      mouseleave(_e, view) {
        over = null;
        mark(view, false);
        return false;
      },
      keydown(e, view) {
        if (over && (e.key === "Meta" || e.key === "Control")) mark(view, true);
        return false;
      },
      keyup(e, view) {
        if (over && (e.key === "Meta" || e.key === "Control")) mark(view, false);
        return false;
      },
    }),
  );
}

/** The theme: the plain box's face, size and padding, and modest headings. */
export const composerTheme = EditorView.theme({
  "&": {
    color: "var(--ink)",
    backgroundColor: "transparent",
    fontSize: "15px",
  },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": {
    fontFamily: "inherit",
    lineHeight: "1.5",
    overflowX: "hidden",
    overflowY: "auto",
  },
  ".cm-content": {
    // 2px more at the foot than the textarea: KaTeX's invisible struts
    // (\sum's limits, \left( … \right)) reach a pixel under the last line
    // and would otherwise draw a scroll bar in a one-line box (gallery).
    padding: "2px 0 4px 10px",
    caretColor: "var(--ink)",
    minHeight: "auto",
    // Never wider than the box: a formula that does not fit scrolls inside
    // its own block instead of stretching the text column.
    flex: "1 1 0",
    minWidth: "0",
  },
  ".cm-line": { padding: "0" },
  "&.cm-focused .cm-cursor": { borderLeftColor: "var(--ink)" },
  // Item 386: the drawn selection in the textarea's colour (the system
  // highlight), and none while the box is unfocused, as a textarea shows
  // none. Selectors as specific as CodeMirror's light-theme defaults, which
  // would otherwise paint a pale lilac / grey block in the dark palette.
  "& > .cm-scroller > .cm-selectionLayer .cm-selectionBackground": { background: "transparent" },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground": { background: "Highlight" },
  ".cm-placeholder": { color: "var(--dim)" },
  // Headings sized for a message, not a page (his ask: nothing that "looks
  // weird within the box"): 1.25× body at most, no margins, so a heading
  // line costs about one line and a half and never a gap.
  ".cm-ch": { fontWeight: "620", lineHeight: "1.4" },
  ".cm-ch1": { fontSize: "1.25em" },
  ".cm-ch2": { fontSize: "1.15em" },
  ".cm-ch3": { fontSize: "1.07em" },
  ".cm-ch4, .cm-ch5": { fontSize: "1em" },
  ".cm-ch6": { fontSize: "1em", color: "var(--dim)" },
  // Item 696: a link, as the plain box's layer draws one (`BoxLayer.svelte`
  // `.lk`); with ⌘ held over it, the pointer and a full underline.
  ".cm-clink": {
    color: "var(--accent)",
    textDecoration: "underline",
    textDecorationColor: "color-mix(in srgb, var(--accent) 35%, transparent)",
    textUnderlineOffset: "2px",
  },
  "&.cm-modlink .cm-clink-hot": { cursor: "pointer", textDecorationColor: "var(--accent)" },
  "&.cm-modlink .cm-content": { cursor: "pointer" },
  ".cm-cem": { fontStyle: "italic" },
  ".cm-cstrong": { fontWeight: "650" },
  ".cm-cstrike": { textDecoration: "line-through" },
  // Item 652: the code grounds are drawn by `codeGroundLayer`, under the
  // selection, not as these elements' own backgrounds, which covered it.
  ".cm-ccode": {
    fontFamily: "var(--mono)",
    fontSize: "0.88em",
    borderRadius: "4px",
    padding: "0.05em 0.25em",
  },
  ".cm-ccodeblock": {
    fontFamily: "var(--mono)",
    fontSize: "0.86em",
  },
  "& > .cm-scroller > .cm-ccodegrounds .cm-ccodeground": { background: "var(--well)" },
  "& > .cm-scroller > .cm-ccodegrounds .cm-ccodeground-inline": { borderRadius: "4px" },
  ".cm-cfence": { color: "var(--dim)" },
  ".cm-ccodelang": {
    float: "right",
    height: "1.35rem",
    margin: "0.05rem 6px 0 0",
    padding: "0 0.3rem",
    border: "1px solid var(--line2)",
    borderRadius: "6px",
    background: "var(--sheet)",
    color: "var(--ink2)",
    fontFamily: "var(--mono)",
    fontSize: "0.7rem",
    cursor: "pointer",
  },
  // The quote line as the plain box's layer draws it (item 223).
  ".cm-cquote": {
    marginLeft: "-10px",
    paddingLeft: "10px !important",
    boxShadow: "inset 3px 0 0 var(--accent)",
    color: "var(--dim)",
  },
  ".cm-cqm": { opacity: "0.45" },
  // Item 470 follow-up: a drawn quote, the plain box's `.q-render` look.
  ".cm-cqrender": {
    marginLeft: "-10px",
    paddingLeft: "10px",
    boxShadow: "inset 3px 0 0 var(--accent)",
    color: "var(--dim)",
    whiteSpace: "normal",
    cursor: "text",
    // Item 1232: a rendered quote's own margins (a list, a heading inside)
    // stay inside its box; one collapsing out of it is space CodeMirror does
    // not measure, and clicks under it land a line off.
    display: "flow-root",
  },
  ".cm-cqrender p": { margin: "0" },
  ".cm-cqrender .katex-display": { margin: "0", padding: "0" },
  // Item 689: a table drawn as a grid of cells (`tableGrid.ts`), the
  // reply's table look (`.markdown th/td` in app.css) on the box's tokens.
  // Item 1232: no margin on the widget — CodeMirror measures a block
  // widget's border box, so a margin shifted every click below the grid.
  // The room round the grid is the widget's padding; the frame inside it
  // draws the grid's edge.
  ".cm-cgrid": { padding: "4px 10px 4px 0", whiteSpace: "normal" },
  ".cm-cgrid-frame": {
    border: "1px solid var(--line2)",
    borderRadius: "8px",
    // Item 689 check: `clip`, not `hidden` — `hidden` made the grid a scroll
    // container, and the bar's `sticky` below would stick to it, not the box.
    overflow: "clip",
    background: "color-mix(in srgb, var(--sheet) 55%, transparent)",
    whiteSpace: "normal",
  },
  ".cm-cgrid.cm-cgrid-picked > .cm-cgrid-frame": { outline: "2px solid var(--accent)", outlineOffset: "1px" },
  ".cm-cgrid-scroll": { overflowX: "auto" },
  // Separate borders at no spacing look the same (each cell draws only its
  // right and bottom edge); collapsed ones made the table 1px wider than its
  // scroll area, which drew a 10px scroll bar under every grid (689 check).
  ".cm-cgrid-table": { width: "100%", borderCollapse: "separate", borderSpacing: "0", tableLayout: "fixed" },
  ".cm-cgrid-table th, .cm-cgrid-table td": {
    padding: "0",
    verticalAlign: "top",
    borderRight: "1px solid var(--line)",
    borderBottom: "1px solid var(--line)",
  },
  ".cm-cgrid-table th:last-child, .cm-cgrid-table td:last-child": { borderRight: "none" },
  ".cm-cgrid-table th": { background: "var(--panel)" },
  ".cm-cgrid-cell": {
    display: "block",
    width: "100%",
    boxSizing: "border-box",
    margin: "0",
    padding: "5px 8px",
    border: "0",
    outline: "none",
    resize: "none",
    overflow: "hidden",
    background: "transparent",
    color: "var(--ink)",
    font: "inherit",
    fontSize: "0.9em",
    lineHeight: "1.4",
    whiteSpace: "pre-wrap",
    overflowWrap: "break-word",
    caretColor: "var(--ink)",
    // A cell scrolled into view (`focusCell`, Tab, a click) lands above the
    // pinned bar (~25px), not under it (689 check).
    scrollMarginBottom: "28px",
  },
  "th .cm-cgrid-cell": { fontWeight: "620" },
  // Item 814: a cell's maths rendered over its textarea while he is not in it (`cellMathHtml`); the
  // textarea's own text goes clear under it, and clicking in shows the source again.
  ".cm-cgrid-hasmath": { position: "relative" },
  ".cm-cgrid-hasmath .cm-cgrid-cell:not(:focus)": { color: "transparent" },
  ".cm-cgrid-math": {
    position: "absolute",
    inset: "0",
    padding: "5px 8px",
    fontSize: "0.9em",
    lineHeight: "1.4",
    color: "var(--ink)",
    pointerEvents: "none",
    overflow: "hidden",
    whiteSpace: "pre-wrap",
    overflowWrap: "break-word",
  },
  "th .cm-cgrid-math": { fontWeight: "620" },
  ".cm-cgrid-hasmath:focus-within .cm-cgrid-math": { display: "none" },
  ".cm-cgrid-cell:focus": {
    background: "color-mix(in srgb, var(--accent) 9%, transparent)",
    boxShadow: "inset 0 0 0 1.5px color-mix(in srgb, var(--accent) 70%, transparent)",
  },
  // Item 689 check: the bar is pinned to the box's foot while any of the grid
  // is in view, so a grid taller than the box (or one not scrolled to its
  // end) never hides + Row / Markdown / Delete table under the edge. Opaque
  // (the header's fill) so the rows scroll under it; the dimming moved to the
  // buttons, as the bar's own opacity would let the rows show through.
  ".cm-cgrid-bar": {
    position: "sticky",
    bottom: "0",
    zIndex: "1",
    display: "flex",
    gap: "2px",
    padding: "2px 4px",
    background: "var(--panel)",
    boxShadow: "0 -1px 0 var(--line)",
  },
  ".cm-cgrid-bar > *": { opacity: "0.75" },
  ".cm-cgrid:hover .cm-cgrid-bar > *, .cm-cgrid:focus-within .cm-cgrid-bar > *": { opacity: "1" },
  ".cm-cgrid-btn, .cm-cgrid-back": {
    padding: "1px 7px",
    border: "1px solid transparent",
    borderRadius: "6px",
    background: "transparent",
    color: "var(--dim)",
    font: "inherit",
    fontSize: "0.72rem",
    lineHeight: "1.5",
    cursor: "pointer",
  },
  ".cm-cgrid-btn:hover, .cm-cgrid-back:hover": { color: "var(--ink)", borderColor: "var(--line2)" },
  ".cm-cgrid-back": { marginLeft: "8px", borderColor: "var(--line2)" },
  ".cm-cmark": { color: "var(--dim)" },
  ".cm-cmathsrc": { fontFamily: "var(--mono)", fontSize: "0.9em", color: "var(--ink2)" },
  ".cm-nmath": { cursor: "pointer" },
  // KaTeX's 1.21em is a document's; beside 15px message text it reads big.
  ".cm-nmath .katex": { fontSize: "1.05em" },
  // A display formula alone on its lines: an inline box as wide as the
  // formula (never the row), left where the text starts, scrolling sideways
  // inside itself when wider than the box — never widening the box.
  ".cm-cmath-display": {
    display: "inline-block",
    maxWidth: "100%",
    // No vertical padding: the row must not grow when the closing `$$` is
    // typed (measured: 0.15em made the row ~5px taller the moment it drew).
    // A little room at the sides, taken back by the margin: KaTeX's accents
    // and italic corrections reach ~2px past the formula's box, which made
    // `\hat{p}` scroll sideways and drew a 6px scroll bar under it.
    padding: "0 0.25em",
    margin: "0 -0.25em",
    overflowX: "auto",
    overflowY: "hidden",
    verticalAlign: "middle",
  },
  // A block inside the inline box, so the box is exactly the formula's
  // height: an inline-block here sat on its own line box and made the row
  // 6px taller than a text row the moment `$$\hat{p}$$` closed (measured).
  ".cm-cmath-display .katex-display": { margin: "0", textAlign: "left", display: "block" },
  ".cm-cmath-display .katex-display > .katex": { textAlign: "left" },
  ".cm-cmath-display::-webkit-scrollbar": { height: "6px" },
  ".cm-cmath-display::-webkit-scrollbar-thumb": { background: "transparent", borderRadius: "3px" },
  ".cm-cmath-display:hover::-webkit-scrollbar-thumb": { background: "var(--border)" },
  ".cm-nmath .katex-error, .cm-nmath .math-error": {
    fontFamily: "var(--mono)",
    fontSize: "0.85em",
    color: "var(--error)",
  },
  ".cm-nmath:hover": {
    outline: "1px dashed color-mix(in srgb, var(--accent) 50%, transparent)",
    borderRadius: "4px",
  },
});

/**
 * The composer's view of either box. The plain `<textarea>` already is
 * one; `LiveBoxHandle` makes the formatted editor one, so the composer's
 * caret moves, focus calls, auto-grow and height drag run unchanged
 * against whichever box is showing.
 */
export interface ComposerBox {
  focus(): void;
  selectionStart: number;
  selectionEnd: number;
  readonly value: string;
  readonly style: CSSStyleDeclaration;
  readonly scrollHeight: number;
  readonly offsetHeight: number;
  readonly clientWidth: number;
  readonly clientHeight: number;
  scrollTop: number;
  closest(selector: string): Element | null;
  getBoundingClientRect(): DOMRect;
}

/** The formatted editor seen as a textarea, for the composer. */
export class LiveBoxHandle implements ComposerBox {
  constructor(readonly view: EditorView) {}
  /** The element sized, measured and animated: the editor's outer box. */
  get element(): HTMLElement {
    return this.view.dom;
  }
  focus(): void {
    this.view.focus();
  }
  get value(): string {
    return this.view.state.doc.toString();
  }
  get selectionStart(): number {
    return this.view.state.selection.main.from;
  }
  set selectionStart(v: number) {
    const end = Math.max(v, this.selectionEnd);
    this.select(v, end);
  }
  get selectionEnd(): number {
    return this.view.state.selection.main.to;
  }
  set selectionEnd(v: number) {
    const start = Math.min(v, this.selectionStart);
    this.select(start, v);
  }
  private select(a: number, b: number): void {
    const len = this.view.state.doc.length;
    const from = Math.max(0, Math.min(a, len));
    const to = Math.max(from, Math.min(b, len));
    this.view.dispatch({ selection: EditorSelection.range(from, to), scrollIntoView: true });
  }
  get style(): CSSStyleDeclaration {
    return this.view.dom.style;
  }
  get scrollHeight(): number {
    return this.view.dom.scrollHeight;
  }
  get offsetHeight(): number {
    return this.view.dom.offsetHeight;
  }
  get clientWidth(): number {
    return this.view.dom.clientWidth;
  }
  get clientHeight(): number {
    return this.view.dom.clientHeight;
  }
  /** Item 827: the element that scrolls — CodeMirror's scroller, inside
   *  `element` — where the box's scroll-bar rule is set. */
  get scroller(): HTMLElement {
    return this.view.scrollDOM;
  }
  get scrollTop(): number {
    return this.view.scrollDOM.scrollTop;
  }
  set scrollTop(v: number) {
    this.view.scrollDOM.scrollTop = v;
  }
  closest(selector: string): Element | null {
    return this.view.dom.closest(selector);
  }
  /**
   * Item 315: a code paste as two undo steps — the paste as it came, then
   * `wrap`'s fenced form of it (given the text either side) — so ⌘Z right
   * after gives back the raw paste.
   */
  pasteAsCode(raw: string, wrap: (before: string, after: string) => string): void {
    const { from, to } = this.view.state.selection.main;
    this.view.dispatch({
      changes: { from, to, insert: raw },
      selection: EditorSelection.cursor(from + raw.length),
      userEvent: "input.paste",
      annotations: isolateHistory.of("full"),
      scrollIntoView: true,
    });
    const doc = this.view.state.doc;
    const block = wrap(doc.sliceString(0, from), doc.sliceString(from + raw.length));
    this.view.dispatch({
      changes: { from, to: from + raw.length, insert: block },
      selection: EditorSelection.cursor(from + block.length),
      userEvent: "input",
      annotations: isolateHistory.of("full"),
      scrollIntoView: true,
    });
  }
  /** Backlog 355: scroll the box so position `pos` is in view, the
   *  selection untouched (a kept caret not yet put back). */
  revealAt(pos: number): void {
    const at = Math.max(0, Math.min(pos, this.view.state.doc.length));
    this.view.dispatch({ effects: EditorView.scrollIntoView(at, { y: "nearest" }) });
  }
  /** Item 348: text in place of the selection, as a paste — one undo step. */
  pasteText(raw: string): void {
    const { from, to } = this.view.state.selection.main;
    this.view.dispatch({
      changes: { from, to, insert: raw },
      selection: EditorSelection.cursor(from + raw.length),
      userEvent: "input.paste",
      scrollIntoView: true,
    });
  }
  /** Replace `[from, to)` as one undoable edit, the caret kept where it was. */
  replaceRange(from: number, to: number, insert: string): void {
    this.view.dispatch({ changes: { from, to, insert }, userEvent: "input" });
  }
  /** Item 456: several ranges replaced as one undo step (the typed-maths
   *  offer), the caret mapped through the change. Ranges in order, not
   *  overlapping, offsets into the text as it stands. */
  replaceRanges(changes: { from: number; to: number; insert: string }[]): void {
    this.view.dispatch({ changes, userEvent: "input", annotations: isolateHistory.of("full"), scrollIntoView: true });
  }
  /** Item 648: a code-block key's edit (`codeBlockKeys.ts`) — the change
   *  and the selection after it, as typing, so it joins the box's undo
   *  the way the keystroke would have. */
  applyEdit(ed: { from: number; to: number; insert: string; anchor: number; head: number }): void {
    const len = this.view.state.doc.length;
    const from = Math.max(0, Math.min(ed.from, len));
    const to = Math.max(from, Math.min(ed.to, len));
    const after = len - (to - from) + ed.insert.length;
    const clamp = (p: number) => Math.max(0, Math.min(p, after));
    this.view.dispatch({
      changes: from === to && ed.insert === "" ? [] : { from, to, insert: ed.insert },
      selection: EditorSelection.range(clamp(ed.anchor), clamp(ed.head)),
      userEvent: ed.insert === "" && to > from ? "delete.backward" : "input.type",
      scrollIntoView: true,
    });
  }
  /** Item 890: a slash insert as one undo step of its own, past the grid's
   *  input filter (it is a whole block, not typing against a table); a
   *  table's first cell focused once its grid is drawn. */
  insertBlock(ed: { from: number; to: number; insert: string; anchor: number; head: number; tableAt?: number }): void {
    const len = this.view.state.doc.length;
    const from = Math.max(0, Math.min(ed.from, len));
    const to = Math.max(from, Math.min(ed.to, len));
    const after = len - (to - from) + ed.insert.length;
    const clamp = (p: number) => Math.max(0, Math.min(p, after));
    this.view.focus();
    this.view.dispatch({
      changes: { from, to, insert: ed.insert },
      selection: EditorSelection.range(clamp(ed.anchor), clamp(ed.head)),
      userEvent: "input",
      annotations: [isolateHistory.of("full"), gridEdit.of(true)],
      scrollIntoView: true,
    });
    const at = ed.tableAt;
    if (at === undefined) return;
    if (!focusGridAt(this.view, at)) requestAnimationFrame(() => focusGridAt(this.view, at));
  }
  getBoundingClientRect(): DOMRect {
    return this.view.dom.getBoundingClientRect();
  }
}

/** The element behind either box, for `getComputedStyle` and the send motion. */
export function boxElement(b: ComposerBox | null): HTMLElement | null {
  if (!b) return null;
  return b instanceof LiveBoxHandle ? b.element : (b as unknown as HTMLElement);
}
