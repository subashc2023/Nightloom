/*
 * Comments on passages, sent together (item 754; 736 synthesis row 8).
 *
 * He reads a long reply or a plan, highlights a passage and clicks the
 * selection pill's *Comment*: the passage becomes a chip over the message
 * box with a line for his comment under it. He goes on reading and
 * comments on more passages; each is a chip. Send sends one message: each
 * passage as a Markdown quote with his comment under it, in the order he
 * made them, then whatever he typed in the box itself (item 1147: each
 * comment at the place in his text where he saved it). The sent bubble
 * draws the quotes as quotes (`splitQuotes`).
 *
 * The comments are part of the box's draft (`Draft.comments` in
 * `drafts.svelte.ts`): written to the drafts store as he types, so a chat
 * switch, a reload and a quit keep them (practices §7). Only Send, or ×
 * on a chip after its confirm, drops one.
 *
 * This file is the pure part: the shape, reading it back from storage,
 * the chip's words and the message that goes.
 */
import { quoteSummary } from "./asideQuote";
import { mathParts } from "./userMath";
import { quoteBlock } from "./replyQuote.svelte";

/** Where the passage came from: a reply, his own message, the plan card,
 *  or a diff in a tool card. */
export type CommentSource = "reply" | "message" | "plan" | "diff";

export interface PassageComment {
  /** Unique among the comments on screen (per launch, like chip ids). */
  id: number;
  /** The passage as it is quoted (`selectionText`: maths as its source). */
  quote: string;
  source: CommentSource;
  /** Its 1-based place among the chat's replies or his messages; 0 when not known. */
  ordinal: number;
  /** What he wrote about it; may be empty (the quote alone goes then). */
  note: string;
  /** Item 1147: where in the box's text it goes when sent — a character
   *  offset, the box's caret when he saved it (Enter); moved with later
   *  edits (`shiftAnchor`). Missing = 0 = before his text (the old place). */
  at?: number;
  /** Item 1147 + 1151: when it was saved (ms), to order it against an answer
   *  staged at the same place (earlier goes first). Missing = before any. */
  made?: number;
}

const SOURCES: readonly CommentSource[] = ["reply", "message", "plan", "diff"];

/** Comments read back from storage; a malformed one costs only itself. Pure. */
export function readComments(v: unknown): PassageComment[] {
  if (!Array.isArray(v)) return [];
  const out: PassageComment[] = [];
  for (const c of v) {
    if (c === null || typeof c !== "object") continue;
    const m = c as Record<string, unknown>;
    if (typeof m.quote !== "string" || m.quote.trim() === "") continue;
    out.push({
      id: typeof m.id === "number" && Number.isInteger(m.id) ? m.id : 0,
      quote: m.quote,
      source: SOURCES.includes(m.source as CommentSource) ? (m.source as CommentSource) : "reply",
      ordinal: typeof m.ordinal === "number" && Number.isInteger(m.ordinal) && m.ordinal > 0 ? m.ordinal : 0,
      note: typeof m.note === "string" ? m.note : "",
      ...(typeof m.at === "number" && Number.isInteger(m.at) && m.at > 0 ? { at: m.at } : {}),
      ...(typeof m.made === "number" && Number.isFinite(m.made) && m.made > 0 ? { made: m.made } : {}),
    });
  }
  return out;
}

/** A plain copy for storage. Pure. */
export function copyComments(list: readonly PassageComment[] | undefined): PassageComment[] {
  return (list ?? []).map((c) => ({ id: c.id, quote: c.quote, source: c.source, ordinal: c.ordinal, note: c.note, ...(c.at ? { at: c.at } : {}), ...(c.made ? { made: c.made } : {}) }));
}

/** Item 1147: what one edit of the box did — `old[start, oldEnd)` became
 *  `next[start, newEnd)`. `hint` is the caret before the edit (where typing
 *  and a paste begin); it settles which of a run of equal characters was
 *  typed or deleted, else the longest common prefix decides. Pure. */
export function textEdit(old: string, next: string, hint?: number): { start: number; oldEnd: number; newEnd: number } {
  const suffix = (p: number): number => {
    let k = 0;
    const max = Math.min(old.length, next.length) - p;
    while (k < max && old[old.length - 1 - k] === next[next.length - 1 - k]) k++;
    return k;
  };
  if (hint !== undefined && hint >= 0 && hint <= old.length && hint <= next.length && old.slice(0, hint) === next.slice(0, hint)) {
    const k = suffix(hint);
    return { start: hint, oldEnd: old.length - k, newEnd: next.length - k };
  }
  let p = 0;
  const max = Math.min(old.length, next.length);
  while (p < max && old[p] === next[p]) p++;
  const k = suffix(p);
  return { start: p, oldEnd: old.length - k, newEnd: next.length - k };
}

/** Item 1147: an anchor after the box's text went from `old` to `next`:
 *  before the edit it stays (text typed at it goes after the comment);
 *  after it, it moves with the text; inside text taken out, it goes to
 *  where that text was. Pure. */
export function shiftAnchor(at: number, old: string, next: string, hint?: number): number {
  if (old === next) return at;
  const e = textEdit(old, next, hint);
  if (at <= e.start) return at;
  if (at >= e.oldEnd) return at + (e.newEnd - e.oldEnd);
  return e.start;
}

/** Item 1147: every comment's anchor after that edit (in place). */
export function shiftAnchors(list: PassageComment[] | undefined, old: string, next: string, hint?: number): void {
  if (!list || old === next) return;
  for (const c of list) {
    if (!c.at) continue;
    const at = shiftAnchor(c.at, old, next, hint);
    if (at > 0) c.at = at;
    else delete c.at;
  }
}

/** Item 1147: every comment's anchor moved by `by` (its text now comes
 *  after `by` characters of other text: a move, a carry, a take-back). */
export function offsetAnchors(list: PassageComment[] | undefined, by: number): PassageComment[] {
  if (!list || by <= 0) return list ?? [];
  return list.map((c) => ({ ...c, at: (c.at ?? 0) + by }));
}

function nth(n: number): string {
  const s = n % 100 >= 11 && n % 100 <= 13 ? "th" : n % 10 === 1 ? "st" : n % 10 === 2 ? "nd" : n % 10 === 3 ? "rd" : "th";
  return `${n}${s}`;
}

/** Where the passage is from, for the chip's hover: "its 3rd reply". Pure. */
export function commentWhere(c: Pick<PassageComment, "source" | "ordinal">): string {
  const at = c.ordinal > 0 ? ` ${nth(c.ordinal)}` : "";
  switch (c.source) {
    case "message":
      return `your${at} message`;
    case "plan":
      return "the plan";
    case "diff":
      return "a diff";
    default:
      return `its${at} reply`;
  }
}

/** The chip's words: the passage's first ~`max` characters on one line. Pure. */
export const COMMENT_CHARS = 48;
export function commentLabel(quote: string, max = COMMENT_CHARS): string {
  const one = quote.replace(/\s+/g, " ").trim();
  return one.length > max ? `${one.slice(0, max).trimEnd()}…` : one;
}

/** Item 1332 (his "why isnt my latex formatting"): his comment's words on its chip, with his formulas kept
 *  as `$…$` for `MathText` and the cut never inside one — as his sent message typesets them. Display only;
 *  the note in the draft (what the model receives) stays as he typed it. Pure. */
export function noteLabel(note: string, max = 28): string {
  return quoteSummary(note, max, { math: true });
}

/** Item 1332: his comment holds a formula his sent message would typeset (`userMath.ts`). Pure. */
export function noteHasMath(note: string): boolean {
  return mathParts(note).some((p) => p.kind === "math");
}

/** The chip's words for a comment: a diff's path header is skipped, so
 *  the chip shows the lines he picked. Pure. */
export function chipLabel(c: Pick<PassageComment, "quote" | "source">, max = COMMENT_CHARS, opts: { math?: boolean } = {}): string {
  if (c.source === "diff") return commentLabel(shownQuote(c).replace(/\n/g, " "), max);
  // Item 814: a quoted table or formula reads as the held passage's chip does.
  // Item 880: `math` keeps formulas as `$…$` for the chip's `MathText` (a diff is never maths).
  return quoteSummary(c.quote, max, opts);
}

/** Item 1144: every chip's words, in order. Two chips whose words would be
 *  the same (two comments on parts of one table: "Table · Bits, Value,
 *  Meaning · 3 rows" twice) name each one's first quoted row instead, so
 *  they read apart. Pure. */
export function chipLabels(list: readonly Pick<PassageComment, "quote" | "source">[], max = COMMENT_CHARS, opts: { math?: boolean } = {}): string[] {
  const base = list.map((c) => chipLabel(c, max, opts));
  return base.map((l, i) =>
    base.indexOf(l) === base.lastIndexOf(l) || list[i].source === "diff" ? l : quoteSummary(list[i].quote, max, { ...opts, tableFrom: true }),
  );
}

/** The passage as the open comment line shows it: a diff without its
 *  path header (the model still gets the header). Pure. */
export function shownQuote(c: Pick<PassageComment, "quote" | "source">): string {
  if (c.source !== "diff") return c.quote;
  return c.quote
    .split("\n")
    .filter((l) => !/^(---|\+\+\+) /.test(l))
    .join("\n");
}

/** A diff passage as the model should read it: a fenced block keeps its
 *  `+`/`-` columns from reading as Markdown lists. Pure. */
function quotedPassage(c: PassageComment): string {
  if (c.source !== "diff") return quoteBlock(c.quote);
  const body = c.quote.replace(/\r\n?/g, "\n").replace(/^\n+|\s+$/g, "");
  return quoteBlock("```diff\n" + body + "\n```");
}

const squash = (q: string): string => q.replace(/\s+/g, " ").trim();

/** Item 1146: the same or an overlapping passage: one quote holds the other
 *  (whitespace aside), from the same kind of place. Pure. */
export function samePassage(a: Pick<PassageComment, "quote" | "source" | "ordinal">, b: Pick<PassageComment, "quote" | "source" | "ordinal">): boolean {
  if (a.source !== b.source) return false;
  if (a.ordinal > 0 && b.ordinal > 0 && a.ordinal !== b.ordinal) return false;
  const x = squash(a.quote);
  const y = squash(b.quote);
  if (!x || !y) return false;
  return x.includes(y) || y.includes(x);
}

/**
 * Item 1146: the comments that go, as they go. Comments on the same or an
 * overlapping passage become one: the wider passage quoted once with their
 * notes in the order he made them (a bare quote merged with a noted one adds
 * nothing). A saved comment with no words still goes as a bare quote; a card
 * opened and never saved is removed by the composer before this (Escape or
 * any way out). Pure; the input is not changed.
 */
export function sendableComments(comments: readonly PassageComment[] | undefined): PassageComment[] {
  const out: PassageComment[] = [];
  for (const c of comments ?? []) {
    if (c.quote.trim() === "") continue;
    const note = c.note.trim();
    const at = out.findIndex((o) => samePassage(o, c));
    if (at < 0) {
      out.push({ ...c, note });
      continue;
    }
    const o = out[at]!;
    out[at] = {
      ...o,
      quote: squash(c.quote).length > squash(o.quote).length ? c.quote : o.quote,
      ordinal: o.ordinal > 0 ? o.ordinal : c.ordinal,
      note: o.note && note ? `${o.note}\n\n${note}` : o.note || note,
    };
  }
  return out;
}

/**
 * The one message Send sends: each comment as its passage quoted, his
 * comment under it, at the place in the box's text where he saved it
 * (item 1147, `at`) — its own paragraph there; comments at one place in
 * the order he made them, a blank line between. A comment with no place
 * (saved over an empty box, or from before 1147) goes before the text, as
 * all did before. With no comments it is `typed` unchanged — a plain send
 * is not touched. Comments on one passage are one quote, at the first's
 * place (`sendableComments`). Pure.
 */
export function commentsMessage(comments: readonly PassageComment[] | undefined, typed: string): string {
  const list = sendableComments(comments);
  if (list.length === 0) return typed;
  const placed = list
    .map((c, i) => ({ c, i, at: Math.max(0, Math.min(c.at ?? 0, typed.length)) }))
    .sort((a, b) => a.at - b.at || a.i - b.i);
  const parts: string[] = [];
  const text = (seg: string): void => {
    // A cut mid-line drops the spaces at it; a cut at a line end keeps the
    // next line's indent (code stays code).
    const lead = /^\s*/.exec(seg)![0];
    const nl = lead.lastIndexOf("\n");
    const t = (nl >= 0 ? seg.slice(nl + 1) : seg.slice(lead.length)).trimEnd();
    if (t.trim()) parts.push(t);
  };
  let from = 0;
  for (const p of placed) {
    text(typed.slice(from, p.at));
    from = p.at;
    parts.push(p.c.note ? `${quotedPassage(p.c)}\n\n${p.c.note}` : quotedPassage(p.c));
  }
  text(typed.slice(from));
  return parts.join("\n\n");
}
