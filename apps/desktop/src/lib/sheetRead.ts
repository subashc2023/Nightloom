/**
 * Item 1263: a spreadsheet a reply sent (`send_file`, a .csv / .tsv / .xlsx), read into rows for the sheet card
 * (`SheetCard.svelte`, his pick S2 "Instrument"). One reader for the window and the phone page: the bytes come from
 * the Mac (`read_sent_file`) or the phone's `client.sentFile`, and are parsed here, so nothing is installed and no
 * dependency is added — an xlsx is a zip of XML, inflated with the platform's `DecompressionStream`.
 *
 * Values are read as shown text (an xlsx cell's cached value; a formula is not recalculated). Dates stay serial
 * numbers unless the sheet stored them as text — the Open button is the full sheet.
 */

export interface SheetTab {
  name: string;
  /** The header row first. Ragged rows are padded to the widest. */
  rows: string[][];
  /** Rows dropped past `MAX_ROWS` (the card says so). */
  cut: number;
  /** Item 1321: where the header row sits in the real sheet, 0-based (a Google Sheet's cells may start past A1);
   *  absent: A1. */
  origin?: { row: number; col: number };
}

export interface SheetData {
  /** "gsheet": a Google Sheet's cells from the connector's calls (item 1308, `googleSheet.ts`). */
  kind: "csv" | "xlsx" | "gsheet";
  tabs: SheetTab[];
}

/** Past this many rows a sheet is cut (the card says how many, and Open shows the rest). */
export const MAX_ROWS = 2000;
/** Past this many columns a sheet is cut. */
export const MAX_COLS = 60;

/** The kind of a file the card draws, from its name, or null for any other file (it keeps the attachment chip). */
export function sheetKind(name: string): "csv" | "tsv" | "xlsx" | null {
  const m = /\.([a-z0-9]+)$/i.exec(name);
  const e = m?.[1]?.toLowerCase();
  return e === "csv" || e === "tsv" || e === "xlsx" ? e : null;
}

/** RFC 4180 CSV (quoted fields, doubled quotes, newlines inside quotes, CRLF), or TSV with `sep` = tab. */
export function parseDelimited(text: string, sep = ","): string[][] {
  const t = text.charCodeAt(0) === 0xfeff ? text.slice(1) : text;
  const rows: string[][] = [];
  let row: string[] = [];
  let f = "";
  let q = false;
  for (let i = 0; i < t.length; i++) {
    const ch = t[i];
    if (q) {
      if (ch === '"') {
        if (t[i + 1] === '"') {
          f += '"';
          i++;
        } else q = false;
      } else f += ch;
    } else if (ch === '"' && f === "") q = true;
    else if (ch === sep) {
      row.push(f);
      f = "";
    } else if (ch === "\n" || ch === "\r") {
      if (ch === "\r" && t[i + 1] === "\n") i++;
      row.push(f);
      rows.push(row);
      row = [];
      f = "";
    } else f += ch;
  }
  if (f !== "" || row.length) {
    row.push(f);
    rows.push(row);
  }
  // A trailing blank line is not a row.
  while (rows.length && rows[rows.length - 1].every((c) => c === "")) rows.pop();
  return rows;
}

/** Pads ragged rows, cuts to the limits; `beyond`: rows already dropped by the reader. */
export function tidy(rows: string[][], name: string, beyond = 0): SheetTab {
  const cut = Math.max(0, rows.length - 1 - MAX_ROWS) + beyond;
  const kept = rows.slice(0, MAX_ROWS + 1);
  const w = Math.min(MAX_COLS, kept.reduce((m, r) => Math.max(m, r.length), 0));
  return { name, rows: kept.map((r) => Array.from({ length: w }, (_, i) => r[i] ?? "")), cut };
}

// ---------- xlsx: the zip ----------

interface ZipEntry {
  name: string;
  method: number;
  size: number;
  at: number;
}

function zipEntries(b: Uint8Array): Map<string, ZipEntry> {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  // The end-of-central-directory record: within the last 64 KiB + 22 bytes.
  let eocd = -1;
  for (let i = b.length - 22; i >= Math.max(0, b.length - 65_557); i--) {
    if (v.getUint32(i, true) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) throw new Error("not an xlsx (no zip directory)");
  const count = v.getUint16(eocd + 10, true);
  let p = v.getUint32(eocd + 16, true);
  const out = new Map<string, ZipEntry>();
  const dec = new TextDecoder();
  for (let n = 0; n < count; n++) {
    if (v.getUint32(p, true) !== 0x02014b50) throw new Error("not an xlsx (bad zip directory)");
    const method = v.getUint16(p + 10, true);
    const size = v.getUint32(p + 20, true);
    const nameLen = v.getUint16(p + 28, true);
    const extra = v.getUint16(p + 30, true);
    const comment = v.getUint16(p + 32, true);
    const local = v.getUint32(p + 42, true);
    const name = dec.decode(b.subarray(p + 46, p + 46 + nameLen));
    // The data starts after the local header, whose name and extra lengths may differ from the directory's.
    const at = local + 30 + v.getUint16(local + 26, true) + v.getUint16(local + 28, true);
    out.set(name, { name, method, size, at });
    p += 46 + nameLen + extra + comment;
  }
  return out;
}

async function inflate(data: Uint8Array): Promise<Uint8Array> {
  const ds = new DecompressionStream("deflate-raw");
  const buf = new Uint8Array(data.byteLength);
  buf.set(data);
  const stream = new Blob([buf]).stream().pipeThrough(ds);
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

async function zipText(b: Uint8Array, dir: Map<string, ZipEntry>, name: string): Promise<string | null> {
  const e = dir.get(name);
  if (!e) return null;
  const raw = b.subarray(e.at, e.at + e.size);
  const bytes = e.method === 0 ? raw : e.method === 8 ? await inflate(raw) : null;
  if (!bytes) throw new Error(`unsupported compression in ${name}`);
  return new TextDecoder().decode(bytes);
}

// ---------- xlsx: the XML ----------

const xml = (s: string) => new DOMParser().parseFromString(s, "application/xml");
/** Elements by local name, whatever namespace prefix the writer used (a walk: not every DOM takes a "*" namespace). */
function tags(n: Document | Element, local: string): Element[] {
  const out: Element[] = [];
  const walk = (e: Element) => {
    for (let c = e.firstElementChild; c; c = c.nextElementSibling) {
      if (c.localName === local || c.nodeName.endsWith(`:${local}`)) out.push(c);
      walk(c);
    }
  };
  const root = "documentElement" in n ? n.documentElement : n;
  if (!root) return out;
  if ("documentElement" in n && (root.localName === local || root.nodeName.endsWith(`:${local}`))) out.push(root);
  walk(root);
  return out;
}
/** The relationship id of a <sheet>, under whatever prefix. */
function relId(e: Element): string {
  const ns = e.getAttributeNS("http://schemas.openxmlformats.org/officeDocument/2006/relationships", "id");
  if (ns) return ns;
  for (const a of Array.from(e.attributes)) if (a.name.endsWith(":id")) return a.value;
  return "";
}

/** "AB12" → 27 (0-based column). */
export function colIndex(ref: string): number {
  const m = /^([A-Z]+)/i.exec(ref);
  if (!m) return -1;
  let c = 0;
  for (const ch of m[1].toUpperCase()) c = c * 26 + (ch.charCodeAt(0) - 64);
  return c - 1;
}

function sheetRows(doc: Document, shared: string[]): { rows: string[][]; beyond: number } {
  const rows: string[][] = [];
  let beyond = 0;
  for (const r of tags(doc, "row")) {
    const at = Number(r.getAttribute("r") ?? rows.length + 1) - 1;
    if (at > MAX_ROWS + 1) {
      beyond++;
      continue;
    }
    const row: string[] = [];
    let next = 0;
    for (const c of tags(r, "c")) {
      const ref = c.getAttribute("r");
      const ci = ref ? colIndex(ref) : next;
      next = ci + 1;
      const t = c.getAttribute("t");
      let val = "";
      if (t === "inlineStr") val = tags(c, "t").map((x) => x.textContent ?? "").join("");
      else {
        const v = tags(c, "v")[0]?.textContent ?? "";
        if (t === "s") val = shared[Number(v)] ?? "";
        else if (t === "b") val = v === "1" ? "TRUE" : "FALSE";
        else val = v;
        // Item 1308: a formula with no cached value (`make_sheet` writes none; the app computes it on open) shows
        // as its formula, not as a blank.
        if (val === "" && !tags(c, "v").length) {
          const f = tags(c, "f")[0]?.textContent ?? "";
          if (f) val = `=${f}`;
        }
      }
      if (ci >= 0 && ci < MAX_COLS) row[ci] = val;
    }
    if (at >= 0) rows[at] = Array.from(row, (x) => x ?? "");
  }
  // Rows the file skipped are blank; leading blank rows before the header go.
  const full = Array.from(rows, (r) => r ?? []);
  while (full.length && full[0].every((x) => x === "")) full.shift();
  while (full.length && full[full.length - 1].every((x) => x === "")) full.pop();
  return { rows: full, beyond };
}

/** An xlsx's sheets, in workbook order. */
export async function readXlsx(bytes: ArrayBuffer | Uint8Array): Promise<SheetTab[]> {
  const b = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  const dir = zipEntries(b);
  const wb = await zipText(b, dir, "xl/workbook.xml");
  if (!wb) throw new Error("not an xlsx (no workbook)");
  const rels = await zipText(b, dir, "xl/_rels/workbook.xml.rels");
  const target = new Map<string, string>();
  if (rels)
    for (const r of tags(xml(rels), "Relationship")) {
      const t = r.getAttribute("Target") ?? "";
      target.set(r.getAttribute("Id") ?? "", t.startsWith("/") ? t.slice(1) : `xl/${t}`);
    }
  const ss = await zipText(b, dir, "xl/sharedStrings.xml");
  // A shared string's text is all its <t> runs (rich text has several), never the phonetic <rPh> ones.
  const shared = ss
    ? tags(xml(ss), "si").map((si) =>
        tags(si, "t")
          .filter((t) => (t.parentElement?.localName ?? "") !== "rPh")
          .map((t) => t.textContent ?? "")
          .join(""),
      )
    : [];
  const out: SheetTab[] = [];
  const sheets = tags(xml(wb), "sheet");
  for (let i = 0; i < sheets.length; i++) {
    const s = sheets[i];
    const rid = relId(s);
    const path = target.get(rid) ?? `xl/worksheets/sheet${i + 1}.xml`;
    const text = await zipText(b, dir, path);
    if (text === null) continue;
    const got = sheetRows(xml(text), shared);
    out.push(tidy(got.rows, s.getAttribute("name") ?? `Sheet${i + 1}`, got.beyond));
  }
  if (!out.length) throw new Error("the workbook has no sheets");
  return out;
}

/** The whole read: a file's bytes and name to the card's data. */
export async function readSheet(name: string, bytes: ArrayBuffer | Uint8Array): Promise<SheetData> {
  const k = sheetKind(name);
  if (k === "xlsx") return { kind: "xlsx", tabs: await readXlsx(bytes) };
  const text = new TextDecoder().decode(bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes));
  return { kind: "csv", tabs: [tidy(parseDelimited(text, k === "tsv" ? "\t" : ","), name)] };
}
