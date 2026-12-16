/**
 * Item 1308 (phase 2 of 1263): a Google Sheet a reply made or read, drawn inline as the sheet card (`SheetCard.svelte`,
 * his pick S2 "Instrument") with "Open in Google Sheets" in amber in place of Open / Reveal / Save (the 1263 design
 * round's rule for a Google Sheet, `1285-1263-design-report-2026-12-15.md`).
 *
 * Where the cells come from: the Google Sheets connector's calls in the reply, read out of the recorded turn — so the
 * card comes back on reload and in the history with nothing else stored, as `send_file`'s chip does. A call that
 * writes (`update_values`, `append_values`) gives its own input; a read (`get_values`) gives its result; the reply's
 * calls on one spreadsheet build one grid per tab, in order (a later write over the same cells wins). The card shows
 * what the reply wrote and read, which may be part of the sheet; "Open in Google Sheets" is the whole sheet.
 *
 * Nothing in a call is trusted: the link is built here from the spreadsheet id, which must look like one (letters,
 * digits, `-`, `_`), so a call can never point the button anywhere but `https://docs.google.com/spreadsheets/d/<id>`.
 */
import type { SheetData, SheetTab } from "./sheetRead";
import { MAX_COLS, MAX_ROWS } from "./sheetRead";

/** The Sheets connector's calls the card reads, on the CLI engine (`mcp__claude_ai_Google_Sheets__get_values`) or a
 *  host that numbers its connectors (`…Google_Sheets_2__…`). Another server's tools of the same verb are not read. */
const TOOL = /^mcp__(?:[A-Za-z0-9-]+_)*Google_Sheets(?:_[A-Za-z0-9-]+)?__(update_values|append_values|get_values|get_spreadsheet)$/;

export type SheetsVerb = "update_values" | "append_values" | "get_values" | "get_spreadsheet";

/** The verb of a Sheets connector call, or null for any other tool. */
export function sheetsVerb(name: string): SheetsVerb | null {
  const m = TOOL.exec(name);
  return m ? (m[1] as SheetsVerb) : null;
}

/** A spreadsheet id as Google makes them; anything else is not read. */
const ID = /^[A-Za-z0-9_-]{10,128}$/;

/** The sheet's own page. */
export function sheetLink(id: string): string {
  return `https://docs.google.com/spreadsheets/d/${id}/edit`;
}

/** One Google Sheet a reply touched: what its card draws. */
export interface GoogleSheet {
  /** The spreadsheet id. */
  id: string;
  /** Its title when a call read it (`get_spreadsheet`), else null. */
  title: string | null;
  link: string;
  data: SheetData;
}

/** A call as either transcript holds it — the part this module reads. */
export interface SheetsCallLike {
  name: string;
  input?: unknown;
  result: { content: string; is_error: boolean } | null;
}

/** A1 range → its tab (null: the first) and its top-left cell, 0-based. "'My tab'!B3:D9" → My tab, (2, 1). */
export function parseRange(range: unknown): { tab: string | null; row: number; col: number } {
  if (typeof range !== "string") return { tab: null, row: 0, col: 0 };
  let tab: string | null = null;
  let cells = range;
  const bang = range.lastIndexOf("!");
  if (bang >= 0) {
    tab = range.slice(0, bang).replace(/^'(.*)'$/, "$1").replace(/''/g, "'");
    cells = range.slice(bang + 1);
  } else if (!/^\$?[A-Z]{0,3}\$?\d*(:\$?[A-Z]{0,3}\$?\d*)?$/i.test(range)) {
    // A bare name is a whole tab.
    return { tab: range.replace(/^'(.*)'$/, "$1"), row: 0, col: 0 };
  }
  const m = /^\$?([A-Z]*)\$?(\d*)/i.exec(cells);
  let col = 0;
  for (const ch of (m?.[1] ?? "").toUpperCase()) col = col * 26 + (ch.charCodeAt(0) - 64);
  const row = Number(m?.[2] || 1) - 1;
  return { tab, row: Math.max(0, row), col: Math.max(0, col - 1) };
}

const cell = (v: unknown): string =>
  v === null || v === undefined ? "" : typeof v === "boolean" ? (v ? "TRUE" : "FALSE") : typeof v === "object" ? JSON.stringify(v) : String(v);

/** A 2-D array of cells as strings, or null when `v` is not one. */
function grid(v: unknown): string[][] | null {
  if (!Array.isArray(v) || !v.every((r) => Array.isArray(r))) return null;
  return (v as unknown[][]).map((r) => r.map(cell));
}

/** A result's JSON, whether the content is the JSON itself or text around it. */
function resultJson(content: string): unknown {
  try {
    return JSON.parse(content);
  } catch {
    const at = content.indexOf("{");
    if (at < 0) return null;
    try {
      return JSON.parse(content.slice(at, content.lastIndexOf("}") + 1));
    } catch {
      return null;
    }
  }
}

/** The first `key` in `v`, up to three objects deep (a result may wrap the API's answer once or twice). */
function find(v: unknown, key: string, depth = 0): unknown {
  if (!v || typeof v !== "object" || depth > 3) return undefined;
  const o = v as Record<string, unknown>;
  if (key in o) return o[key];
  for (const k of Object.keys(o)) {
    const got = find(o[k], key, depth + 1);
    if (got !== undefined) return got;
  }
  return undefined;
}

type Tab = { name: string; rows: string[][]; origin: { row: number; col: number } };

/** Write `values` into a tab's grid at (row, col) of the sheet, growing it as needed. */
function place(t: Tab, values: string[][], row: number, col: number): void {
  // A write far above or left of what is known is dropped, not padded for (bounded memory).
  if (t.origin.row - row > MAX_ROWS || t.origin.col - col > MAX_COLS) return;
  // A write above or left of what is known moves the grid's corner there.
  if (row < t.origin.row) {
    t.rows = [...Array.from({ length: t.origin.row - row }, () => []), ...t.rows];
    t.origin.row = row;
  }
  if (col < t.origin.col) {
    const pad = t.origin.col - col;
    t.rows = t.rows.map((r) => [...Array<string>(pad).fill(""), ...r]);
    t.origin.col = col;
  }
  values.forEach((vals, i) => {
    const r = row - t.origin.row + i;
    if (r >= MAX_ROWS + 1) return;
    while (t.rows.length <= r) t.rows.push([]);
    const line = t.rows[r];
    vals.forEach((v, j) => {
      const c = col - t.origin.col + j;
      if (c >= MAX_COLS) return;
      while (line.length < c) line.push("");
      line[c] = v;
    });
  });
}

function tidy(t: Tab): SheetTab {
  const rows = t.rows.slice();
  let top = 0;
  while (rows.length && rows[0].every((x) => x === "")) {
    rows.shift();
    top++;
  }
  while (rows.length && rows[rows.length - 1].every((x) => x === "")) rows.pop();
  const w = rows.reduce((m, r) => Math.max(m, r.length), 0);
  // Item 1321: where the drawn header sits in the real sheet, so an edited cell is named by its real address.
  return { name: t.name, rows: rows.map((r) => Array.from({ length: w }, (_, c) => r[c] ?? "")), cut: 0, origin: { row: t.origin.row + top, col: t.origin.col } };
}

/** Every Google Sheet the calls wrote or read, in the order first touched, each once. */
export function googleSheetsOfCalls(calls: SheetsCallLike[]): GoogleSheet[] {
  const order: string[] = [];
  const books = new Map<string, { title: string | null; tabs: Tab[] }>();
  for (const c of calls) {
    const verb = sheetsVerb(c.name);
    if (!verb || !c.result || c.result.is_error) continue;
    const input = (c.input && typeof c.input === "object" ? c.input : {}) as Record<string, unknown>;
    const id = typeof input.spreadsheetId === "string" ? input.spreadsheetId.trim() : "";
    if (!ID.test(id)) continue;
    let book = books.get(id);
    const touch = () => {
      if (!book) {
        book = { title: null, tabs: [] };
        books.set(id, book);
        order.push(id);
      }
      return book;
    };
    const out = resultJson(c.result.content);
    if (verb === "get_spreadsheet") {
      const title = find(find(out, "properties"), "title");
      if (typeof title === "string" && title.trim()) touch().title = title.trim();
      continue;
    }
    const values = grid(verb === "get_values" ? find(out, "values") : input.values);
    if (!values || !values.length) continue;
    // The result's range is where the cells landed (an append's rows go under the table); the input's, where asked.
    const landed = verb === "append_values" ? (find(find(out, "updates"), "updatedRange") ?? find(out, "updatedRange")) : verb === "get_values" ? find(out, "range") : undefined;
    const at = parseRange(typeof landed === "string" ? landed : input.range);
    const b = touch();
    const tabName = at.tab ?? b.tabs[0]?.name ?? "Sheet1";
    let tab = b.tabs.find((t) => t.name === tabName);
    if (!tab) {
      tab = { name: tabName, rows: [], origin: { row: at.row, col: at.col } };
      b.tabs.push(tab);
    }
    if (verb === "append_values" && typeof landed !== "string") {
      // No landed range: the rows go under what is known of the table.
      place(tab, values, tab.origin.row + tab.rows.length, tab.rows.length ? tab.origin.col : at.col);
    } else place(tab, values, at.row, at.col);
  }
  // A spreadsheet whose cells the reply never wrote or read (only its title, say) gets no card: nothing to draw.
  return order.flatMap((id) => {
    const b = books.get(id)!;
    const tabs = b.tabs.map(tidy).filter((t) => t.rows.length);
    return tabs.length ? [{ id, title: b.title, link: sheetLink(id), data: { kind: "gsheet" as const, tabs } }] : [];
  });
}

/** The card's file line for a Google Sheet: its fold and sort are kept under its id, its "path" is its link. */
export function googleFile(g: GoogleSheet): { id: string; name: string; size: number; path: string } {
  return { id: `gs-${g.id}`, name: g.title ?? "Google Sheet", size: 0, path: g.link };
}
