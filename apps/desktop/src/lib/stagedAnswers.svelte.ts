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

/** The chip staged for question `index` of `whose`, in any box; null if none. */
export function stagedFor(whose: string | null, index: number, question: string): { key: string; a: StagedAnswer } | null {
  if (!whose) return null;
  for (const [key, list] of Object.entries(staged)) {
    const a = list.find((x) => x.whose === whose && x.index === index && x.question === question);
    if (a) return { key, a };
  }
  return null;
}

/** Stage an answer into box `key` at its caret (`at`, the box's remembered spot). Returns its id. A second
 *  staging of the same question replaces the first in place (its spot kept). */
export function stageAnswer(key: string, a: Omit<StagedAnswer, "id">): number {
  const list = staged[key] ?? [];
  const same = list.findIndex((x) => x.whose === a.whose && x.index === a.index && x.question === a.question);
  const next: StagedAnswer = { ...a, id: ++seq };
  if (!next.at) delete next.at;
  if (same >= 0) {
    const kept = list[same]!.at;
    staged[key] = list.map((x, i) => (i === same ? { ...next, ...(kept ? { at: kept } : {}) } : x));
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
  if (list.some((x) => x.whose === top.a.whose && x.index === top.a.index && x.question === top.a.question)) return null;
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

/** A send refused before anything went: the chips are back as they were. */
export function restoreStaged(key: string, list: StagedAnswer[]): void {
  if (!list.length) return;
  staged[key] = [...list, ...(staged[key] ?? [])];
  save();
}

/** What one edit of the box did — `old[start, oldEnd)` became `next[start, newEnd)`; `hint` is the caret
 *  before the edit (where typing begins). Pure. (Item 1147 builds the same for comments.) */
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

/** A place after the text went from `old` to `next`: before the edit it stays (words typed at it go after
 *  the chip); after it, it moves with the text; inside text taken out, it goes to where that text was. Pure. */
export function shiftAt(at: number, old: string, next: string, hint?: number): number {
  if (old === next) return at;
  const e = textEdit(old, next, hint);
  if (at <= e.start) return at;
  if (at >= e.oldEnd) return at + (e.newEnd - e.oldEnd);
  return e.start;
}

/** Box `key`'s text changed from `old` to `next` (`setDraftText`): every chip's place moves with it. */
export function shiftStaged(key: string, old: string, next: string, hint?: number): void {
  const list = staged[key];
  if (!list?.length || old === next) return;
  let changed = false;
  for (const a of list) {
    if (!a.at) continue;
    const at = shiftAt(a.at, old, next, hint);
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

/**
 * The message's text with each staged answer at its place: its own paragraph there (the text cut at the place,
 * a blank line either side), answers at one place in the order staged. No answers: `typed` unchanged. Pure.
 */
export function stagedMessage(list: readonly StagedAnswer[], typed: string): string {
  if (list.length === 0) return typed;
  const placed = list.map((a, i) => ({ a, i, at: Math.max(0, Math.min(a.at ?? 0, typed.length)) })).sort((x, y) => x.at - y.at || x.i - y.i);
  const parts: string[] = [];
  const text = (seg: string): void => {
    // A cut mid-line drops the spaces at it; a cut at a line end keeps the next line's indent.
    const lead = /^\s*/.exec(seg)![0];
    const nl = lead.lastIndexOf("\n");
    const t = (nl >= 0 ? seg.slice(nl + 1) : seg.slice(lead.length)).trimEnd();
    if (t.trim()) parts.push(t);
  };
  let from = 0;
  for (const p of placed) {
    text(typed.slice(from, p.at));
    from = p.at;
    parts.push(answerBlock(p.a));
  }
  text(typed.slice(from));
  return parts.join("\n\n");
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
}
