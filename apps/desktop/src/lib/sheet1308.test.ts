// @vitest-environment happy-dom
/*
 * Item 1308 (phase 2 of 1263): the Google Sheet card's cells from the connector's calls (`googleSheet.ts`), the
 * Google mode of the card (Open in Google Sheets in amber, no Open / Reveal / Save), `make_sheet`'s result read as a
 * sent file, and a formula with no cached value (what `make_sheet` writes) shown as its formula.
 */
import { describe, expect, it } from "vitest";
import { googleFile, googleSheetsOfCalls, parseRange, sheetLink, sheetsVerb } from "./googleSheet";
import { sentFilesOfCalls, isSendFile } from "./sentFiles";
import { readXlsx } from "./sheetRead";
import { numCols } from "./sheetCard";

// ---------- a minimal zip writer (the test's own; the reader must not lean on it) ----------
const enc = new TextEncoder();
async function deflateRaw(b: Uint8Array): Promise<Uint8Array> {
  const s = new Blob([b as BlobPart]).stream().pipeThrough(new CompressionStream("deflate-raw"));
  return new Uint8Array(await new Response(s).arrayBuffer());
}
async function zip(files: Record<string, string>, deflate: boolean): Promise<Uint8Array> {
  const parts: Uint8Array[] = [];
  const dir: Uint8Array[] = [];
  let off = 0;
  for (const [name, text] of Object.entries(files)) {
    const raw = enc.encode(text);
    const data = deflate ? await deflateRaw(raw) : raw;
    const n = enc.encode(name);
    const loc = new Uint8Array(30 + n.length);
    const lv = new DataView(loc.buffer);
    lv.setUint32(0, 0x04034b50, true);
    lv.setUint16(8, deflate ? 8 : 0, true);
    lv.setUint32(18, data.length, true);
    lv.setUint32(22, raw.length, true);
    lv.setUint16(26, n.length, true);
    loc.set(n, 30);
    const cen = new Uint8Array(46 + n.length);
    const cv = new DataView(cen.buffer);
    cv.setUint32(0, 0x02014b50, true);
    cv.setUint16(10, deflate ? 8 : 0, true);
    cv.setUint32(20, data.length, true);
    cv.setUint32(24, raw.length, true);
    cv.setUint16(28, n.length, true);
    cv.setUint32(42, off, true);
    cen.set(n, 46);
    parts.push(loc, data);
    dir.push(cen);
    off += loc.length + data.length;
  }
  const dirLen = dir.reduce((a, d) => a + d.length, 0);
  const end = new Uint8Array(22);
  const ev = new DataView(end.buffer);
  ev.setUint32(0, 0x06054b50, true);
  ev.setUint16(8, dir.length, true);
  ev.setUint16(10, dir.length, true);
  ev.setUint32(12, dirLen, true);
  ev.setUint32(16, off, true);
  const all = [...parts, ...dir, end];
  const out = new Uint8Array(all.reduce((a, p) => a + p.length, 0));
  let p = 0;
  for (const a of all) {
    out.set(a, p);
    p += a.length;
  }
  return out;
}
const NS = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"';

const ID = "1AbCdEfGhIjKlMnOpQrStUvWxYz_0123456789-xy";
const S = "mcp__claude_ai_Google_Sheets__";
const ok = (content = "{}") => ({ content, is_error: false });

describe("the Google Sheet card's cells (1308)", () => {
  it("knows the Sheets connector's calls and nothing else", () => {
    expect(sheetsVerb(`${S}update_values`)).toBe("update_values");
    expect(sheetsVerb("mcp__claude_ai_Google_Sheets_2__get_values")).toBe("get_values");
    expect(sheetsVerb(`${S}batch_clear_values`)).toBeNull();
    expect(sheetsVerb("mcp__other__update_values")).toBeNull();
    expect(sheetsVerb("update_values")).toBeNull();
  });

  it("reads A1 ranges", () => {
    expect(parseRange("Sheet1!A1:C5")).toEqual({ tab: "Sheet1", row: 0, col: 0 });
    expect(parseRange("'Q4 ''26'!B3:D9")).toEqual({ tab: "Q4 '26", row: 2, col: 1 });
    expect(parseRange("C7")).toEqual({ tab: null, row: 6, col: 2 });
    expect(parseRange("Budget")).toEqual({ tab: "Budget", row: 0, col: 0 });
    expect(parseRange(undefined)).toEqual({ tab: null, row: 0, col: 0 });
  });

  it("builds one grid per tab from writes, appends and reads, in order", () => {
    const g = googleSheetsOfCalls([
      { name: `${S}update_values`, input: { spreadsheetId: ID, range: "Sheet1!A1", values: [["Item", "Cost"], ["Rent", 1200]] }, result: ok() },
      { name: `${S}append_values`, input: { spreadsheetId: ID, range: "Sheet1!A1", values: [["Food", 310.5]] }, result: ok(JSON.stringify({ updates: { updatedRange: "Sheet1!A3:B3" } })) },
      // A later write over a cell wins; a bool reads TRUE.
      { name: `${S}update_values`, input: { spreadsheetId: ID, range: "Sheet1!C1", values: [["Paid"], [true]] }, result: ok() },
      { name: `${S}get_values`, input: { spreadsheetId: ID, range: "Notes!A1:A2" }, result: ok(JSON.stringify({ range: "Notes!A1:A2", values: [["Note"], ["call bank"]] })) },
      { name: `${S}get_spreadsheet`, input: { spreadsheetId: ID }, result: ok(JSON.stringify({ properties: { title: "Household budget" } })) },
    ]);
    expect(g).toHaveLength(1);
    expect(g[0].title).toBe("Household budget");
    expect(g[0].link).toBe(`https://docs.google.com/spreadsheets/d/${ID}/edit`);
    expect(g[0].data.kind).toBe("gsheet");
    expect(g[0].data.tabs.map((t) => t.name)).toEqual(["Sheet1", "Notes"]);
    expect(g[0].data.tabs[0].rows).toEqual([
      ["Item", "Cost", "Paid"],
      ["Rent", "1200", "TRUE"],
      ["Food", "310.5", ""],
    ]);
    expect(g[0].data.tabs[1].rows).toEqual([["Note"], ["call bank"]]);
    expect(googleFile(g[0])).toEqual({ id: `gs-${ID}`, name: "Household budget", size: 0, path: g[0].link });
  });

  it("an append with no landed range goes under the table; an error, a bad id or a title alone draws nothing", () => {
    const g = googleSheetsOfCalls([
      { name: `${S}update_values`, input: { spreadsheetId: ID, range: "B2", values: [["h"], ["1"]] }, result: ok() },
      { name: `${S}append_values`, input: { spreadsheetId: ID, range: "B2", values: [["2"]] }, result: ok("appended") },
      { name: `${S}update_values`, input: { spreadsheetId: "../../evil.com/x?", range: "A1", values: [["x"]] }, result: ok() },
      { name: `${S}update_values`, input: { spreadsheetId: "zzzzzzzzzzzzzzzzzzzz", range: "A1", values: [["x"]] }, result: { content: "denied", is_error: true } },
      { name: `${S}get_spreadsheet`, input: { spreadsheetId: "yyyyyyyyyyyyyyyyyyyy" }, result: ok(JSON.stringify({ properties: { title: "Other" } })) },
      { name: `${S}update_values`, input: { spreadsheetId: "wwwwwwwwwwwwwwwwwwww", range: "A1", values: [["x"]] }, result: null },
    ]);
    expect(g).toHaveLength(1);
    expect(g[0].data.tabs[0].rows).toEqual([["h"], ["1"], ["2"]]);
    expect(sheetLink("abc")).toMatch(/^https:\/\/docs\.google\.com\/spreadsheets\/d\/abc\/edit$/);
  });

  it("reads a get_values result wrapped in text", () => {
    const content = `Result:\n${JSON.stringify({ result: { range: "Sheet1!A1:B2", values: [["a", "b"], [1, 2]] } })}`;
    const g = googleSheetsOfCalls([{ name: `${S}get_values`, input: { spreadsheetId: ID, range: "Sheet1!A1:B2" }, result: ok(content) }]);
    expect(g[0].data.tabs[0].rows).toEqual([["a", "b"], ["1", "2"]]);
  });
});

describe("make_sheet's file (1308)", () => {
  it("its result is a sent file, as send_file's is", () => {
    const id = "a".repeat(32);
    const line = `Wrote "b.xlsx" …\nnightloom-sent-file: ${JSON.stringify({ id, name: "b.xlsx", size: 9, path: `/s/${id}/b.xlsx` })}`;
    expect(isSendFile("mcp__nightloom__make_sheet")).toBe(true);
    expect(isSendFile("make_sheet")).toBe(true);
    expect(isSendFile("mcp__other__make_sheet")).toBe(false);
    expect(sentFilesOfCalls([{ name: "mcp__nightloom__make_sheet", result: { content: line, is_error: false } }]).map((f) => f.name)).toEqual(["b.xlsx"]);
  });

  it("a formula with no cached value shows as its formula, and does not make a number column text", async () => {
    const files = {
      "xl/workbook.xml": `<?xml version="1.0"?><workbook ${NS}><sheets><sheet name="Budget" sheetId="1" r:id="rId1"/></sheets></workbook>`,
      "xl/_rels/workbook.xml.rels": `<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>`,
      "xl/sharedStrings.xml": `<?xml version="1.0"?><sst ${NS}><si><t>Item</t></si><si><t>Cost</t></si><si><t>Rent</t></si><si><t>Total</t></si></sst>`,
      "xl/worksheets/sheet1.xml": `<?xml version="1.0"?><worksheet ${NS}><sheetData><row r="1"><c r="A1" s="1" t="s"><v>0</v></c><c r="B1" s="1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2"><v>1200</v></c></row><row r="3"><c r="A3" t="s"><v>3</v></c><c r="B3"><f>SUM(B2:B2)</f></c></row></sheetData></worksheet>`,
    };
    const tabs = await readXlsx(await zip(files, true));
    expect(tabs[0].rows).toEqual([
      ["Item", "Cost"],
      ["Rent", "1200"],
      ["Total", "=SUM(B2:B2)"],
    ]);
    expect(numCols(tabs[0].rows[0], tabs[0].rows.slice(1))).toEqual([false, true]);
  });
});
