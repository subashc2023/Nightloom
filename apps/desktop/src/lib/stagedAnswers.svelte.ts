/**
 * Item 1151 (his words: "add another option other than send that jus like adds it to my coming response but
 * doesn't send it"): a turn-end question's answer staged into his next message instead of sent.
 *
 * The question card's *Add to reply* (Shift+Enter) closes the card and puts an answer chip in the box the card
 * belongs to — the chat's box, or the aside's. The chip holds the question, his pick (and its comment, and the
 * words typed in Other) and a place in the box's text (`at`): the box's remembered caret when he staged it (the
 * end of his text in the usual case; item 1147's anchor rule for comments). Later edits of the box move the
 * place with the text (`shiftStaged`, called by `setDraftText`). Nothing goes until Send: then the message
 * carries, at that place, the question quoted and his answer under it (`stagedMessage`), and the answered
 * blocker is filed (the host's send path) — not at staging.
 *
 * × drops the chip and the card comes back; ⌘Z (focus outside a text box) puts the newest dropped chip back; a
 * click on the chip drops it and reopens the card with his pick selected, to change it.
 *
 * Kept in localStorage by box key, so a staged answer survives a reload and a quit (practices §7). Its own
 * store, beside the drafts, so the drafts' shape (and item 1147's work in it) is untouched.
 */

import { shiftAnchor } from "./passageComments";

/** One staged answer, as kept. */
export interface StagedAnswer {
  id: number;
  /** Whose question: the chat's id, or the aside's ask key (`asideAskKey`). */
  whose: string;
  /** The question's index in its transcript (the card's key). */
  index: number;
  question: string;
  options: string[];
  /** The answer's words, as the card's Send would send them (`answerText`). */
  answer: string;
  /** What the card held, to reopen it as it was. */
  picks: string[];
  other: string;
  notes: Record<string, string>;
  /** Files moved from the card into the box with it (their attachment ids). */
  files: number[];
  /** Its place in the box's text: a character offset; 0 or missing = before the text. */
  at?: number;
  /** When it was staged (ms), to order it against a comment saved at the same place (item 1147 + 1151). */
  made?: number;
  /** Where the answered blocker goes at send (the chat's project); null for an aside, or no project. */
  file?: { chat: string; name: string; project: string; projectName: string | null } | null;
}

export const STAGED_KEY = "nightloom.stagedAnswers.v1";
const UNDO_MAX = 10;

type Store = Pick<Storage, "getItem" | "setItem">;
function store(): Store | null {
  return typeof localStorage === "undefined" ? null : localStorage;
}

function readOne(v: unknown): StagedAnswer | null {
  if (v === null || typeof v !== "object") return null;
  const m = v as Record<string, unknown>;
  const str = (x: unknown): x is string => typeof x === "string";
  if (!str(m.whose) || !str(m.question) || !str(m.answer) || typeof m.index !== "number") return null;
  const strs = (x: unknown): string[] => (Array.isArray(x) ? x.filter(str) : []);
  const notes: Record<string, string> = {};
  if (m.notes && typeof m.notes === "object") for (const [k, n] of Object.entries(m.notes as Record<string, unknown>)) if (str(n)) notes[k] = n;
  const f = m.file as Record<string, unknown> | null | undefined;
  const file = f && str(f.chat) && str(f.project) ? { chat: f.chat, name: str(f.name) ? f.name : "", project: f.project, projectName: str(f.projectName) ? f.projectName : null } : null;
  return {
    id: typeof m.id === "number" ? m.id : 0,
    whose: m.whose,
    index: m.index,
    question: m.question,
    options: strs(m.options),
    answer: m.answer,
    picks: strs(m.picks),
    other: str(m.other) ? m.other : "",
    notes,
    // Attachment ids are per launch: after a reload the files are plain chips in the box.
    files: [],
    ...(typeof m.at === "number" && Number.isInteger(m.at) && m.at > 0 ? { at: m.at } : {}),
    ...(typeof m.made === "number" && Number.isFinite(m.made) && m.made > 0 ? { made: m.made } : {}),
    file,
  };
}

/** The store read back; a malformed entry costs only itself. Pure. */
export function readStaged(raw: string | null): Record<string, StagedAnswer[]> {
  const out: Record<string, StagedAnswer[]> = {};
  if (!raw) return out;
  let v: unknown;
  try {
    v = JSON.parse(raw);
  } catch {
    return out;
  }
  if (!v || typeof v !== "object" || Array.isArray(v)) return out;
  for (const [key, list] of Object.entries(v as Record<string, unknown>)) {
    if (!Array.isArray(list)) continue;
    const ok = list.map(readOne).filter((x): x is StagedAnswer => x !== null);
    if (ok.length) out[key] = ok;
  }
  return out;
}

function load(): Record<string, StagedAnswer[]> {
  try {
    return readStaged(store()?.getItem(STAGED_KEY) ?? null);
  } catch {
    return {};
  }
}

/** By box key (the drafts store's key of the box the chip sits in). Reactive. */
export const staged: Record<string, StagedAnswer[]> = $state(load());
let seq = Math.max(0, ...Object.values(staged).flatMap((l) => l.map((a) => a.id)));
for (const l of Object.values(staged)) for (const a of l) if (!a.id) a.id = ++seq;
/** Dropped chips, newest last, by box key — ⌘Z puts them back. In memory only. */
const dropped = new Map<string, { a: StagedAnswer; pos: number }[]>();

function save(): void {
  const s = store();
  if (!s) return;
  try {
    s.setItem(STAGED_KEY, JSON.stringify($state.snapshot(staged)));
  } catch {
    // Storage full or refused: the chip stays for this launch.
  }
}

/** The chips in box `key`, in the order staged. */
export function stagedIn(key: string): StagedAnswer[] {
  return staged[key] ?? [];
}

type QRef = Pick<StagedAnswer, "whose" | "index" | "question">;

/** One question, as a chip and a card know it. A card drawn inside a reply's box (item 1154's fallback) does not
 *  know the question's index in the log: it stages with index -1, and -1 on either side may match by words.
 *  Item 1160: but only when that is unambiguous — an exact index wins, and two chips of identical words stay
 *  two chips (a -1 never picks one of them by guess). Returns the position in `list`, or -1. Pure. */
export function findSame<T extends QRef>(list: readonly T[], q: QRef): number {
  const words = (x: QRef) => x.whose === q.whose && x.question === q.question;
  const exact = list.findIndex((x) => words(x) && x.index === q.index);
  if (exact >= 0) return exact;
  const loose = list.flatMap((x, i) => (words(x) && (x.index < 0 || q.index < 0) ? [i] : []));
  return loose.length === 1 ? loose[0]! : -1;
}

/** The chip staged for question `index` of `whose` (-1: any index, by its words), in any box; null if none. */
export function stagedFor(whose: string | null, index: number, question: string): { key: string; a: StagedAnswer } | null {
  if (!whose) return null;
  for (const [key, list] of Object.entries(staged)) {
    const at = findSame(list, { whose, index, question });
    if (at >= 0) return { key, a: list[at]! };
  }
  return null;
}

/** Stage an answer into box `key` at its caret (`at`, the box's remembered spot). Returns its id. A second
 *  staging of the same question replaces the first in place (its spot kept). */
export function stageAnswer(key: string, a: Omit<StagedAnswer, "id">): number {
  const list = staged[key] ?? [];
  const same = findSame(list, a);
  const next: StagedAnswer = { made: Date.now(), ...a, id: ++seq };
  if (!next.at) delete next.at;
  if (same >= 0) {
    // Its spot and its turn among the comments there are kept.
    const kept = list[same]!;
    const was = { ...(kept.at ? { at: kept.at } : {}), ...(kept.made ? { made: kept.made } : {}) };
    staged[key] = list.map((x, i) => (i === same ? { ...next, ...was } : x));
  } else staged[key] = [...list, next];
  save();
  return next.id;
}

/** × on a chip: out of the box, onto the ⌘Z stack (a click that reopens its card: not, `undoable` false). Returns what left. */
export function unstage(key: string, id: number, undoable = true): StagedAnswer | null {
  const list = staged[key];
  if (!list) return null;
  const pos = list.findIndex((x) => x.id === id);
  if (pos < 0) return null;
  const a = $state.snapshot(list[pos]!) as StagedAnswer;
  if (undoable) {
    const stack = dropped.get(key) ?? [];
    stack.push({ a, pos });
    while (stack.length > UNDO_MAX) stack.shift();
    dropped.set(key, stack);
  }
  const rest = list.filter((x) => x.id !== id);
  if (rest.length) staged[key] = rest;
  else delete staged[key];
  save();
  return a;
}

/** Whether box `key` has a dropped chip ⌘Z can put back. */
export function hasDroppedStaged(key: string): boolean {
  return (dropped.get(key)?.length ?? 0) > 0;
}

/** ⌘Z: the newest dropped chip back where it was (unless its question has a chip again). Returns it. */
export function undoUnstage(key: string): StagedAnswer | null {
  const stack = dropped.get(key);
  const top = stack?.pop();
  if (!top) return null;
  const list = staged[key] ?? [];
  if (findSame(list, top.a) >= 0) return null;
  const back = { ...top.a, id: ++seq };
  const at = Math.min(top.pos, list.length);
  staged[key] = [...list.slice(0, at), back, ...list.slice(at)];
  save();
  return back;
}

/** Send: the box's chips leave it (the caller compiles them into the message). */
export function takeStaged(key: string): StagedAnswer[] {
  const list = staged[key];
  if (!list?.length) return [];
  const out = $state.snapshot(list) as StagedAnswer[];
  delete staged[key];
  dropped.delete(key);
  save();
  return out;
}

/** Item 1160: answers whose message failed to go. They are filed (as answered blocker) when the message that
 *  carries them goes — the resend — not before. In memory: a quit loses the debt, as it loses the failed turn. */
const owed = new Map<string, StagedAnswer[]>();
export function oweStaged(key: string, list: StagedAnswer[]): void {
  if (list.length) owed.set(key, [...(owed.get(key) ?? []), ...list]);
}
export function takeOwed(key: string): StagedAnswer[] {
  const out = owed.get(key) ?? [];
  owed.delete(key);
  return out;
}
/** Item 1314b: box `from`'s owed answers now belong to box `to` (a pending chat's draft became the made chat's). */
export function moveOwed(from: string, to: string): void {
  if (from !== to) oweStaged(to, takeOwed(from));
}

/** What one edit of the box did, and a place moved by it: item 1147's helpers, shared (one rule for comments
 *  and staged answers). Re-exported under the names 1151 first gave them. */
export { textEdit, shiftAnchor as shiftAt } from "./passageComments";

/** Box `key`'s text changed from `old` to `next` (`setDraftText`): every chip's place moves with it. */
export function shiftStaged(key: string, old: string, next: string, hint?: number): void {
  const list = staged[key];
  if (!list?.length || old === next) return;
  let changed = false;
  for (const a of list) {
    if (!a.at) continue;
    const at = shiftAnchor(a.at, old, next, hint);
    if (at === a.at) continue;
    changed = true;
    if (at > 0) a.at = at;
    else delete a.at;
  }
  if (changed) save();
}

/** One answer as it goes in the message: the question quoted, his answer under it. Pure. */
export function answerBlock(a: Pick<StagedAnswer, "question" | "answer">): string {
  const q = a.question
    .trim()
    .split("\n")
    .map((l) => (l.trim() ? `> ${l}` : ">"))
    .join("\n");
  return `${q}\n\n${a.answer.trim()}`;
}

/** A thing placed in the message at a spot in his text: its spot, when it was made, the order it came in. */
interface Spot {
  at: number;
  made: number;
  i: number;
}
/** `a` goes before `b` at one spot: the earlier made, then the order given. */
function before(a: Spot, b: Spot): boolean {
  return a.at < b.at || (a.at === b.at && (a.made < b.made || (a.made === b.made && a.i < b.i)));
}

/**
 * Items 1147 + 1151, one compile: the message's text with each staged answer at its place (its own paragraph
 * there: the text cut at the place, a blank line either side), and the comments' places carried into that text,
 * so `commentsMessage` puts each comment where he saved it — before or after an answer at the same spot by which
 * he made first. Neither shifts the other: a comment's place is read in his typed text, never in the text with
 * the answers in. Answers at one place go in the order made. No answers: `typed` and the comments unchanged. Pure;
 * the inputs are not changed.
 */
export function placeStaged<C extends { at?: number; made?: number }>(
  list: readonly StagedAnswer[],
  typed: string,
  comments: readonly C[] = [],
): { words: string; comments: C[] } {
  if (list.length === 0) return { words: typed, comments: comments.map((c) => ({ ...c })) };
  const clamp = (n: number | undefined): number => Math.max(0, Math.min(n ?? 0, typed.length));
  const placed = list
    .map((a, i) => ({ a, s: { at: clamp(a.at), made: a.made ?? 0, i } }))
    .sort((x, y) => (before(x.s, y.s) ? -1 : before(y.s, x.s) ? 1 : 0));
  let words = "";
  const add = (part: string): number => {
    const start = words ? words.length + 2 : 0;
    words = words ? `${words}

${part}` : part;
    return start;
  };
  // Segment k is his text between answer k-1 and answer k: where it starts in `typed`, how much of its lead was
  // dropped, its kept length, and where it starts in `words` (or, dropped as blank, where it would have been).
  const segs: { from: number; drop: number; len: number; start: number }[] = [];
  const text = (from: number, to: number): void => {
    // A cut mid-line drops the spaces at it; a cut at a line end keeps the next line's indent.
    const seg = typed.slice(from, to);
    const lead = /^\s*/.exec(seg)![0];
    const nl = lead.lastIndexOf("\n");
    const drop = nl >= 0 ? nl + 1 : lead.length;
    const t = seg.slice(drop).trimEnd();
    if (t.trim()) segs.push({ from, drop, len: t.length, start: add(t) });
    else segs.push({ from, drop: 0, len: 0, start: words.length });
  };
  let from = 0;
  for (const p of placed) {
    text(from, p.s.at);
    from = p.s.at;
    add(answerBlock(p.a));
  }
  text(from, typed.length);
  const out = comments.map((c, ci) => {
    const at = clamp(c.at);
    const me: Spot = { at, made: c.made ?? 0, i: -1 - ci };
    // How many answers go before it: its segment.
    let k = 0;
    while (k < placed.length && before(placed[k]!.s, me)) k++;
    const g = segs[k]!;
    const pos = g.start + Math.max(0, Math.min(at - g.from - g.drop, g.len));
    const next = { ...c };
    if (pos > 0) next.at = pos;
    else delete next.at;
    return next;
  });
  return { words, comments: out };
}

/** The message's text with each staged answer at its place (`placeStaged`, no comments). Pure. */
export function stagedMessage(list: readonly StagedAnswer[], typed: string): string {
  return placeStaged(list, typed).words;
}

/** The chip's first line: the question, one line, cut. Pure. */
export function stagedLabel(s: string, max = 44): string {
  const one = s.replace(/\s+/g, " ").trim();
  return one.length > max ? `${one.slice(0, max).trimEnd()}…` : one;
}

/** Test hook: forget every chip and the ⌘Z stacks. */
export function resetStagedForTest(): void {
  for (const k of Object.keys(staged)) delete staged[k];
  dropped.clear();
  owed.clear();
}
