// An aside about a highlighted passage (nightshift backlog 107).
//
// The aside (backlog 081) is one question sent as one string to
// `ask_aside`; the backend knows nothing of selections. So the passage he
// highlighted travels inside that string, framed so the model reads it as
// a selection from the transcript rather than as something he typed: a
// line saying where it came from, the passage between triple quotes,
// exactly as selected, then his question. The model's own reply is in its
// context, so an exact quote is what lets it place the passage; the
// ordinal ("your 3rd reply") is a second handle for the same thing.

import { wholeTableEnds } from "./mathCopy";
import { quoteText } from "./mathPaste";
import { mathParts } from "./userMath";

/** What he highlighted, and where. */
export interface AsideQuote {
  /** The selected text, as the selection read it (whitespace as is). */
  text: string;
  /** Whose message it came from. */
  role: "assistant" | "user";
  /** The message's 1-based place among the live messages of that role —
   *  the third reply, the second message of his — counted as the
   *  transcript draws them (a run of the model's messages is one reply,
   *  backlog 121). Rewound and removed messages are not counted: the
   *  CLI's history no longer has them. */
  ordinal: number;
  /** Item 1220: selected in an aside's own exchanges (an aside of an aside), not the chat's transcript — `ordinal`
   *  then counts that aside's answers (or his questions there). Absent: the chat's transcript. */
  in?: "aside";
}

/**
 * Where the passage came from, for the model ("your 3rd reply", "the
 * user's 1st message") or for the card he reads ("its 3rd reply", "your
 * 1st message") — the same place, the pronouns turned round.
 */
export function quoteLabel(q: AsideQuote, reader: "model" | "card" = "model"): string {
  const n = q.ordinal;
  const suffix =
    n % 100 >= 11 && n % 100 <= 13 ? "th" : n % 10 === 1 ? "st" : n % 10 === 2 ? "nd" : n % 10 === 3 ? "rd" : "th";
  const nth = `${n}${suffix}`;
  // Item 1220: a passage of an aside's own exchange (an aside asked from inside an aside).
  if (q.in === "aside") {
    if (reader === "card") return q.role === "assistant" ? `the aside's ${nth} answer` : `your ${nth} question in the aside`;
    return q.role === "assistant" ? `your ${nth} answer in the earlier side conversation` : `the user's ${nth} question in the earlier side conversation`;
  }
  if (reader === "card") return q.role === "assistant" ? `its ${nth} reply` : `your ${nth} message`;
  return q.role === "assistant" ? `your ${nth} reply` : `the user's ${nth} message`;
}

/**
 * The one string the aside sends. `typed` is what he wrote in the card's
 * box; empty, the question defaults to "Explain this." — the box waits
 * for him, so this only guards a stray Enter on nothing.
 */
export function asideQuestion(q: AsideQuote, typed: string): string {
  const question = typed.trim() || "Explain this.";
  const passage = q.text.replace(/\s+$/, "").replace(/^\n+/, "");
  return [
    `The user selected this passage in the transcript, from ${quoteLabel(q)}, quoted exactly:`,
    "",
    '"""',
    passage,
    '"""',
    "",
    question,
  ].join("\n");
}

/** One earlier exchange of the aside, for a follow-up's framing. */
export interface AsidePrior {
  question: string;
  /** The answer as he saw it — the whole of it, or what had arrived when
   *  he stopped it. */
  answer: string;
}

/**
 * The string a follow-up sends (nightshift backlog 130). The CLI's aside
 * is single-shot — a fresh throwaway fork of the chat each time, with no
 * memory of the last aside — so the side conversation so far travels
 * inside the question, quoted the way the passage does: each earlier
 * question and answer between triple quotes, the passage first when there
 * is one, then what he typed now. The chat's own context is the fork's;
 * nothing here is written anywhere. The quote grows with the thread; the
 * cost of that is measured in the 130 report.
 */
const FENCE = '"""';
export function asideFollowUp(q: AsideQuote | null, prior: AsidePrior[], typed: string): string {
  const question = typed.trim() || "Go on.";
  const fence = (text: string) => [FENCE, text.replace(/\s+$/, "").replace(/^\n+/, ""), FENCE];
  const out: string[] = ["This is a side conversation beside the chat, not part of it."];
  if (q) {
    out.push(`It is about this passage the user selected in the transcript, from ${quoteLabel(q)}, quoted exactly:`, "", ...fence(q.text), "");
  }
  prior.forEach((p, i) => {
    out.push(i === 0 ? "Earlier in the side conversation, the user asked:" : "Then the user asked:", "", ...fence(p.question), "", "and you answered:", "", ...fence(p.answer), "");
  });
  out.push("Now the user asks:", "", question);
  return out.join("\n");
}

/*
 * Item 1220 (his "Asking asides in an aside doesnt work", 2026-12-06): an aside asked from inside an aside — the box's
 * Ask aside there, or Ask aside on a passage of its reply. The CLI's aside is a fresh fork of the chat each time
 * (`asideFollowUp` above), so the aside it branches from travels inside the question the same way a follow-up
 * carries its own thread: the parent's passage and exchanges first (and the parent's own parents', oldest first, at
 * any depth), then this aside's passage and exchanges, then what he asks now. The chat's context is the fork's.
 */

/** One aside of the line a branched aside comes from, as it stood when the branch was asked. */
export interface AsideCarry {
  /** What the aside is called (`asideLabel`), for the branch's title line. */
  label: string;
  quote: AsideQuote | null;
  turns: AsidePrior[];
}

/** Where a branched aside came from (item 1220): the asides it branches from, oldest first — the last is its
 *  parent — and the parent's drafts-store name (`uid`), so its title can name the parent while it is open. */
export interface AsideParent {
  uid?: string;
  label: string;
  chain: AsideCarry[];
}

/** The string a branched aside's question sends (item 1220). `q` is its own passage, `prior` its own exchanges. */
export function asideBranch(chain: readonly AsideCarry[], q: AsideQuote | null, prior: AsidePrior[], typed: string): string {
  const question = typed.trim() || (q && prior.length === 0 ? "Explain this." : "Go on.");
  const fence = (text: string) => [FENCE, text.replace(/\s+$/, "").replace(/^\n+/, ""), FENCE];
  const many = chain.length > 1;
  const where = (quote: AsideQuote, before: string) =>
    quote.in === "aside" ? `in ${before}, from ${quoteLabel(quote).replace(/ in the earlier side conversation$/, " there")}` : `in the transcript, from ${quoteLabel(quote)}`;
  const out: string[] = [
    "This is a side conversation beside the chat, not part of it.",
    many
      ? `It branches from a line of ${chain.length} earlier side conversations the user held beside the chat, each branched from the one before; what was said in them comes first.`
      : "It branches from an earlier side conversation the user held beside the chat; what was said there comes first.",
    "",
  ];
  chain.forEach((c, k) => {
    const name = many ? `side conversation ${k + 1}` : "the earlier side conversation";
    const cap = name[0]!.toUpperCase() + name.slice(1);
    if (c.quote) out.push(`${cap} is about this passage the user selected ${where(c.quote, `side conversation ${k}`)}, quoted exactly:`, "", ...fence(c.quote.text), "");
    c.turns.forEach((p, i) => {
      out.push(i === 0 ? `In ${name}, the user asked:` : "Then the user asked:", "", ...fence(p.question), "", "and you answered:", "", ...fence(p.answer), "");
    });
  });
  if (q) {
    const last = many ? `side conversation ${chain.length}` : "the earlier side conversation";
    out.push(`This side conversation is about this passage the user selected ${where(q, last)}, quoted exactly:`, "", ...fence(q.text), "");
  }
  prior.forEach((p, i) => {
    out.push(i === 0 ? "Earlier in this side conversation, the user asked:" : "Then the user asked:", "", ...fence(p.question), "", "and you answered:", "", ...fence(p.answer), "");
  });
  out.push("Now the user asks:", "", question);
  return out.join("\n");
}

/** What a question of thread `a` sends with `prior` (its own answered exchanges): a branched aside's framing when it
 *  came from an aside (item 1220), else the follow-up's — the one choice every sender makes. */
export function asideCarryText(a: { quote: AsideQuote | null; parent?: AsideParent | null }, prior: AsidePrior[], typed: string): string {
  return a.parent && a.parent.chain.length > 0 ? asideBranch(a.parent.chain, a.quote, prior, typed) : asideFollowUp(a.quote, prior, typed);
}

/**
 * Whether a selection's two ends make a passage: both inside a prose
 * block of the same turn. `a` and `b` are the ends as the transcript
 * resolved them — the turn's log index and the prose element each end
 * sits in — or null for an end outside any prose. Two ends in different
 * turns, or one in a reply's words and the other in its tool result, are
 * not a passage; the pill stays hidden.
 */
export interface SelectionEnd {
  turn: number;
  /** An identity for the prose element, so two ends can be compared. */
  prose: unknown;
}

export function samePassage(a: SelectionEnd | null, b: SelectionEnd | null): boolean {
  return a !== null && b !== null && a.turn === b.turn && a.prose === b.prose;
}

// --- The selection as text the model can read -------------------------------
//
// `Selection.toString()` reads the rendered DOM, and a rendered equation is
// KaTeX's layout: subscripts, fraction rows and the hidden MathML each on
// their own line — `y=2·1[x / 1 / x / 2` for y = 2·1[x₁, x₂] (his report,
// 2026-09-17). The model then receives that, not the equation. KaTeX keeps
// the source in an `<annotation encoding="application/x-tex">` the
// sanitizer preserves (`markdown.ts`), so every equation the selection
// touches is replaced by its `$…$` source, and a selection that starts or
// ends inside one is widened to the whole equation — half a formula has
// no source to quote.

const BLOCKS = new Set(["P", "DIV", "LI", "PRE", "BLOCKQUOTE", "H1", "H2", "H3", "H4", "H5", "H6", "TR", "UL", "OL"]);

function katexOf(node: Node | null): Element | null {
  let el: Element | null = node instanceof Element ? node : (node?.parentElement ?? null);
  while (el) {
    if (el.classList.contains("katex-display")) return el;
    if (el.classList.contains("katex") && !el.parentElement?.classList.contains("katex-display")) return el;
    el = el.parentElement;
  }
  return null;
}

function texOf(katex: Element): string | null {
  const ann = katex.querySelector('annotation[encoding="application/x-tex"]');
  const tex = ann?.textContent?.trim();
  if (!tex) return null;
  return katex.classList.contains("katex-display") ? `$$${tex}$$` : `$${tex}$`;
}

function walk(node: Node, out: string[]): void {
  if (node.nodeType === Node.TEXT_NODE) {
    out.push((node as Text).data);
    return;
  }
  if (!(node instanceof Element)) {
    for (const c of Array.from(node.childNodes)) walk(c, out);
    return;
  }
  if (node.classList.contains("katex-display") || node.classList.contains("katex")) {
    const tex = texOf(node);
    // A partial clone (the range cut through it) has no annotation; the
    // widening below makes that rare, and falling back to its text is
    // still better than dropping it.
    if (tex) {
      out.push(tex);
      return;
    }
  }
  if (node.tagName === "BR") {
    out.push("\n");
    return;
  }
  const block = BLOCKS.has(node.tagName);
  if (block) out.push("\n");
  for (const c of Array.from(node.childNodes)) walk(c, out);
  if (block) out.push("\n");
}

/**
 * Item 814: the passage's HTML when it holds a table or a list — the walk below writes a table as
 * loose lines (his `$z$ .00 .05 −1.5 0.0668 …`, 2026-11-17) and drops list markers. A selection
 * inside one table (one row to another) is that table cut to the rows it takes, its header row
 * kept, as the copy does (item 684). Empty for any other passage, which the walk reads as before.
 */
function structuredHtml(r: Range): string {
  const anc = r.commonAncestorContainer;
  const at = anc instanceof Element ? anc : anc.parentElement;
  if (!at || at.closest("td, th, li")) return "";
  const inTable = at.closest("table");
  if (inTable) {
    const t = document.createElement("table");
    Array.from(inTable.rows)
      .filter((row, i) => i === 0 || r.intersectsNode(row))
      .forEach((row) => t.appendChild(row.cloneNode(true)));
    return t.outerHTML;
  }
  const frag = r.cloneContents();
  if (!frag.querySelector("table, tr, li")) return "";
  const box = document.createElement("div");
  box.appendChild(frag);
  wholeTableEnds(box, r);
  return box.innerHTML;
}

/** The selected passage with every equation as its LaTeX source. */
export function selectionText(range: Range): string {
  const r = range.cloneRange();
  const startEq = katexOf(r.startContainer);
  const endEq = katexOf(r.endContainer);
  if (startEq) r.setStartBefore(startEq);
  if (endEq) r.setEndAfter(endEq);
  const structured = structuredHtml(r);
  const asText = structured ? quoteText(structured) : null;
  if (asText !== null) return asText;
  const out: string[] = [];
  walk(r.cloneContents(), out);
  return out
    .join("")
    .split("\n")
    .map((l) => l.replace(/[ \t]+/g, " ").trim())
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

// --- A quoted passage as a chip's one line (item 814) -------------------------

/** A Markdown table row's cells, `\|` kept as a pipe. */
function rowCells(line: string): string[] {
  return line
    .trim()
    .replace(/^\|/, "")
    .replace(/\|$/, "")
    .split(/(?<!\\)\|/)
    .map((c) => c.replace(/\\\|/g, "|").trim());
}

/** `$x$` and `$$x$$` as their TeX alone: a chip shows no dollar signs. */
function unfence(s: string): string {
  return s.replace(/\$\$([^$]+)\$\$|\$([^$\n]+)\$/g, (_m, a: string | undefined, b: string | undefined) => (a ?? b ?? "").trim());
}

const RULE = /^\s*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?\s*$/;

/**
 * Item 814 (his "wtf is this whole \"about: \" section", 2026-11-17): a quoted passage as one short
 * line for a chip or a tip — each Markdown table in it as "Table · its first headers · N rows"
 * rather than its cells run together, maths without its `$…$`, whitespace as single spaces, cut to
 * `max` characters with an ellipsis. Pure. Item 880: `math: true` keeps each formula as inline
 * `$…$` (never cut inside) for a chip that typesets it with `MathText`; tips and dialogs stay plain.
 */
export function quoteSummary(text: string, max: number, opts: { math?: boolean; tableFrom?: boolean } = {}): string {
  const plain = opts.math ? (s: string) => s : unfence;
  const lines = (opts.math ? inlineFence(text) : text).split("\n");
  const out: string[] = [];
  for (let i = 0; i < lines.length; i++) {
    if (/^\s*\|/.test(lines[i]) && i + 1 < lines.length && RULE.test(lines[i + 1])) {
      const heads = rowCells(lines[i]).map(unfence).filter(Boolean);
      let j = i + 2;
      while (j < lines.length && /^\s*\|/.test(lines[j])) j++;
      const rows = j - i - 2;
      const shown = heads.length > 4 ? [...heads.slice(0, 3), "…"] : heads;
      // Item 1144: `tableFrom` names the first quoted row's first cell in place of the headers, so two
      // chips on parts of one table read apart ("Table · from “01” · 2 rows").
      const first = rows > 0 ? (rowCells(lines[i + 2]).map(unfence).find(Boolean) ?? "") : "";
      const what = opts.tableFrom && first ? [`from “${first.length > 16 ? `${first.slice(0, 16).trimEnd()}…` : first}”`] : shown.length ? [shown.join(", ")] : [];
      out.push(["Table", ...what, `${rows} ${rows === 1 ? "row" : "rows"}`].join(" · "));
      i = j - 1;
      continue;
    }
    out.push(plain(lines[i]));
  }
  const one = out.join(" ").replace(/\s+/g, " ").trim();
  // Item 880: formulas kept for `MathText`; the cut never splits one.
  if (opts.math) return cutOutsideMath(one, max);
  return one.length > max ? `${one.slice(0, max).trimEnd()}…` : one;
}

/** Item 880: every formula as inline `$x$` on one line — `$$x$$`, `\[x\]`
 *  and `\(x\)`, across lines too — since a chip has one line. */
function inlineFence(s: string): string {
  // Item 1332 (review 3): a backtick code span stays as typed, as his sent message keeps it (`userMath.ts`).
  return s
    .split(/(`[^`\n]*`)/)
    .map((seg, i) =>
      i % 2 === 1
        ? seg
        : seg.replace(
            /\$\$([\s\S]+?)\$\$|\\\[([\s\S]+?)\\\]|\\\(([\s\S]+?)\\\)/g,
            (_m, a: string | undefined, b: string | undefined, c: string | undefined) => `$${(a ?? b ?? c ?? "").replace(/\s+/g, " ").trim()}$`,
          ),
    )
    .join("");
}

/** `one` cut to `max` characters, never inside a formula: a cut that
 *  would land in one cuts before it (after it, when it opens the line).
 *  Item 1332 (review 1, 2): the formulas are the ones `MathText` draws (`mathParts`:
 *  `typedMathOk`'s `$…$`, so a price's `$` opens none, and bare LaTeX such as `\frac{1}{2}`). */
function cutOutsideMath(one: string, max: number): string {
  if (one.length <= max) return one;
  let at = max;
  let from = 0;
  for (const p of mathParts(one)) {
    const to = from + (p.kind === "math" ? p.src.length : p.text.length);
    if (p.kind === "math" && from < at && at < to) {
      at = from > 0 ? from : to;
      break;
    }
    from = to;
  }
  return at >= one.length ? one : `${one.slice(0, at).trimEnd()}…`;
}
