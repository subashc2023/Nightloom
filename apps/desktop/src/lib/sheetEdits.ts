/**
 * Item 1321 (blocker 2728, his answer 2026-12-16): cells he edits in a sheet card (`SheetCard.svelte`) go to the
 * model as one proposed change it can accept in one step — "an approval card the other way round". The card never
 * writes his file: the model does (make_sheet with `replace`, its own tools, or the Sheets connector). His addition
 * (1:11 PM): "or it can like revise and make the right change if my chagne would scferw things up directly" — so
 * the message asks the model to make the right change where an edit taken literally would break something, and to
 * say per cell what it did.
 *
 * Pure: the draft (kept per card in localStorage, offered back), the message, and its parse for the change card
 * his sent message shows (`UserWords.svelte`, every surface that draws his message: Mac chat + asides, phone).
 */
import { colLetter } from "./sheetCard";

/** One edited cell. `r` is the body row (0 = the row under the header), `c` the column, both in the card's grid. */
export interface SheetEdit {
  tab: number;
  r: number;
  c: number;
  /** The cell as the card drew it when he edited it. */
  old: string;
  new: string;
}

/** A half-typed cell (the input still open when he left): offered back on return (practices §7). */
export interface SheetTyping {
  tab: number;
  r: number;
  c: number;
  text: string;
}

export interface SheetDraft {
  edits: SheetEdit[];
  typing: SheetTyping | null;
}

export const DRAFT_PREFIX = "nightloom.sheetEdits.";
export const emptyDraft = (): SheetDraft => ({ edits: [], typing: null });

const isEdit = (e: unknown): e is SheetEdit => {
  const m = e as Record<string, unknown> | null;
  return !!m && [m.tab, m.r, m.c].every((n) => Number.isInteger(n) && (n as number) >= 0) && typeof m.old === "string" && typeof m.new === "string";
};

/** A stored draft read back; anything malformed costs only itself. */
export function readDraft(raw: string | null): SheetDraft {
  if (!raw) return emptyDraft();
  try {
    const v = JSON.parse(raw) as Record<string, unknown>;
    const edits = Array.isArray(v.edits) ? v.edits.filter(isEdit) : [];
    const t = v.typing as Record<string, unknown> | null;
    const typing =
      t && [t.tab, t.r, t.c].every((n) => Number.isInteger(n) && (n as number) >= 0) && typeof t.text === "string"
        ? { tab: t.tab as number, r: t.r as number, c: t.c as number, text: t.text }
        : null;
    return { edits, typing };
  } catch {
    return emptyDraft();
  }
}

/** The draft with cell (tab, r, c) set to `value`: a value back to the original drops the edit (undo by retyping). */
export function setCell(d: SheetDraft, tab: number, r: number, c: number, old: string, value: string): SheetDraft {
  const at = d.edits.findIndex((e) => e.tab === tab && e.r === r && e.c === c);
  const orig = at >= 0 ? d.edits[at].old : old;
  const rest = d.edits.filter((_, i) => i !== at);
  if (value === orig) return { ...d, edits: rest };
  const e = { tab, r, c, old: orig, new: value };
  return { ...d, edits: at >= 0 ? d.edits.map((x, i) => (i === at ? e : x)) : [...d.edits, e] };
}

/** Undo one cell. */
export function undoCell(d: SheetDraft, tab: number, r: number, c: number): SheetDraft {
  return { ...d, edits: d.edits.filter((e) => !(e.tab === tab && e.r === r && e.c === c)) };
}

export function editAt(d: SheetDraft, tab: number, r: number, c: number): SheetEdit | null {
  return d.edits.find((e) => e.tab === tab && e.r === r && e.c === c) ?? null;
}

/** An edit whose cell no longer reads as it did when he edited it (the sheet changed since: a Google Sheet a later
 *  call wrote, say): kept, shown stale, and the message says what the cell reads now. */
export function staleOf(e: SheetEdit, now: string | undefined): boolean {
  return (now ?? "") !== e.old;
}

/** A1 address of a body cell; `origin` is where the drawn grid's header sits in the real sheet (0-based). */
export function cellName(r: number, c: number, origin: { row: number; col: number } = { row: 0, col: 0 }): string {
  return `${colLetter(c + origin.col)}${r + 2 + origin.row}`;
}

/** What the message names. */
export interface ProposalFile {
  name: string;
  kind: "csv" | "xlsx" | "gsheet";
  /** A Google Sheet's link, or the sent file's path (the model's own file is the one it made under that name). */
  where: string;
}

export interface ProposalCell {
  tab: string;
  cell: string;
  /** The column's header, for the card and the model. */
  head: string;
  old: string;
  new: string;
  /** What the cell reads now, when it changed since he edited it. */
  now?: string;
}

export const FENCE = "sheet-edits";
export const HEAD = "Proposed sheet edits";

/** The instruction line: one step, the model writes the file, and it revises an edit that would break something. */
export function instruction(kind: ProposalFile["kind"]): string {
  const how =
    kind === "gsheet"
      ? "write them to the Google Sheet through the Sheets connector"
      : "write the file yourself (make_sheet with replace: true for a sheet you made, or your own tools) — keep its formatting and formulas";
  return (
    `Apply these in one step and ${how}. ` +
    "If an edit taken literally would break something — a formula, a reference, a total, a number stored as text, a format — make the right change instead. " +
    'Then say per cell what you did: "applied", or "revised: what you did and why".'
  );
}

const q = (s: string) => JSON.stringify(s);

/** The message Propose sends: a head line, the instruction, then the cells in a fenced block (JSON-quoted values, so
 *  an arrow or quote inside a cell cannot be misread), then his note if any. */
export function proposalText(f: ProposalFile, cells: ProposalCell[], note = ""): string {
  const lines = cells.map((x) => {
    const now = x.now !== undefined ? ` (reads ${q(x.now)} now)` : "";
    return `${x.tab}!${x.cell} ${q(x.head)}: ${q(x.old)} → ${q(x.new)}${now}`;
  });
  const n = cells.length;
  const body = [
    `${HEAD} — ${f.name} (${n} cell${n === 1 ? "" : "s"}). ${instruction(f.kind)}`,
    "```" + FENCE,
    `file: ${q(f.name)}`,
    `kind: ${f.kind}`,
    `where: ${q(f.where)}`,
    ...lines,
    "```",
  ].join("\n");
  return note.trim() ? `${body}\n\n${note.trim()}` : body;
}

export interface ParsedProposal {
  file: ProposalFile;
  cells: ProposalCell[];
  /** His words after the block. */
  note: string;
}

const LINE = /^(.+)!([A-Z]+\d+) ("(?:[^"\\]|\\.)*"): ("(?:[^"\\]|\\.)*") → ("(?:[^"\\]|\\.)*")(?: \(reads ("(?:[^"\\]|\\.)*") now\))?$/;

/** A sent message that is a proposal (exactly the shape `proposalText` makes), or null: then it reads as typed. */
export function parseProposal(text: string): ParsedProposal | null {
  if (!text.startsWith(HEAD)) return null;
  const open = text.indexOf("\n```" + FENCE + "\n");
  if (open < 0 || text.slice(0, open).includes("\n")) return null;
  const from = open + 4 + FENCE.length + 1;
  const close = text.indexOf("\n```", from - 1);
  if (close < 0) return null;
  const rows = text.slice(from, close).split("\n");
  const after = text.slice(close + 4);
  if (after && !after.startsWith("\n")) return null;
  try {
    const kv = (k: string, line: string | undefined) => (line?.startsWith(`${k}: `) ? line.slice(k.length + 2) : null);
    const name = kv("file", rows[0]);
    const kind = kv("kind", rows[1]);
    const where = kv("where", rows[2]);
    if (name === null || where === null || (kind !== "csv" && kind !== "xlsx" && kind !== "gsheet")) return null;
    const cells: ProposalCell[] = [];
    for (const l of rows.slice(3)) {
      const m = LINE.exec(l);
      if (!m) return null;
      const cell: ProposalCell = { tab: m[1], cell: m[2], head: JSON.parse(m[3]), old: JSON.parse(m[4]), new: JSON.parse(m[5]) };
      if (m[6] !== undefined) cell.now = JSON.parse(m[6]);
      cells.push(cell);
    }
    if (!cells.length) return null;
    return { file: { name: JSON.parse(name), kind, where: JSON.parse(where) }, cells, note: after.trim() };
  } catch {
    return null;
  }
}

/** The DOM event Propose sends from the card: the transcript that can send his next message takes it
 *  (`preventDefault`) and sends `text` — the open chat's, or an aside's follow-up. A pane, or the phone page, takes
 *  none. Asked first at mount (`SHEET_PROPOSE_QUERY`) so a card nobody can send from shows no editing. */
export const SHEET_PROPOSE_EVENT = "nl-sheet-propose";
export const SHEET_PROPOSE_QUERY = "nl-sheet-propose-query";
export interface SheetProposeDetail {
  text: string;
  /** Set by the taker when the send was refused (a toast said why): the card keeps the draft. */
  failed?: boolean;
}
