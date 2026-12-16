// @vitest-environment happy-dom
/*
 * Item 1263: the sheet card's reader and arithmetic — CSV (quotes, CRLF, BOM), an xlsx built here byte by byte
 * (stored and deflated entries, shared strings, inline strings, skipped cells), the sort and its flip, the bars and
 * the figures strip.
 */
import { describe, expect, it } from "vitest";
import { colIndex, parseDelimited, readSheet, readXlsx, sheetKind, tidy, MAX_ROWS } from "./sheetRead";
import { barPct, colLetter, extents, nextSort, num, numCols, sortOrder, statCol, stats, tsv } from "./sheetCard";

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
const book = {
  "xl/workbook.xml": `<?xml version="1.0"?><workbook ${NS}><sheets><sheet name="Summary" sheetId="1" r:id="rId1"/><sheet name="October" sheetId="2" r:id="rId2"/></sheets></workbook>`,
  "xl/_rels/workbook.xml.rels": `<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Target="/xl/worksheets/sheet2.xml"/></Relationships>`,
  "xl/sharedStrings.xml": `<?xml version="1.0"?><sst ${NS}><si><t>Line</t></si><si><t>Total</t></si><si><r><t>GPU </t></r><r><t>hours</t></r><rPh><t>x</t></rPh></si></sst>`,
  "xl/worksheets/sheet1.xml": `<?xml version="1.0"?><worksheet ${NS}><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2" t="b"><v>1</v></c><c r="C2"><f>SUM(1,2)</f><v>4305</v></c></row><row r="4"><c r="A4" t="inlineStr"><is><t>Misc</t></is></c><c r="C4"><v>107.5</v></c></row></sheetData></worksheet>`,
  "xl/worksheets/sheet2.xml": `<?xml version="1.0"?><worksheet ${NS}><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Day</t></is></c></row></sheetData></worksheet>`,
};

describe("reading a sheet", () => {
  it("knows a sheet by its name", () => {
    expect(sheetKind("a.CSV")).toBe("csv");
    expect(sheetKind("b.tsv")).toBe("tsv");
    expect(sheetKind("q4-budget.xlsx")).toBe("xlsx");
    expect(sheetKind("notes.md")).toBeNull();
    expect(sheetKind("xlsx")).toBeNull();
  });
  it("parses CSV with quotes, doubled quotes, newlines in a field, CRLF and a BOM", () => {
    const rows = parseDelimited('﻿Name,Note\r\n"Smith, J","said ""hi""\nthen left"\r\nLee,\r\n\r\n');
    expect(rows).toEqual([
      ["Name", "Note"],
      ["Smith, J", 'said "hi"\nthen left'],
      ["Lee", ""],
    ]);
    expect(parseDelimited("a\tb\n1\t2", "\t")).toEqual([
      ["a", "b"],
      ["1", "2"],
    ]);
  });
  it("pads ragged rows and cuts past the row limit", () => {
    const t = tidy([["a", "b", "c"], ["1"], ["2", "3"]], "s");
    expect(t.rows).toEqual([
      ["a", "b", "c"],
      ["1", "", ""],
      ["2", "3", ""],
    ]);
    const big = tidy([["h"], ...Array.from({ length: MAX_ROWS + 7 }, (_, i) => [String(i)])], "s");
    expect(big.rows.length).toBe(MAX_ROWS + 1);
    expect(big.cut).toBe(7);
  });
  it("reads column letters", () => {
    expect(colIndex("A1")).toBe(0);
    expect(colIndex("Z9")).toBe(25);
    expect(colIndex("AB12")).toBe(27);
    expect(colLetter(0)).toBe("A");
    expect(colLetter(27)).toBe("AB");
  });
  for (const deflate of [false, true]) {
    it(`reads an xlsx's sheets, ${deflate ? "deflated" : "stored"}`, async () => {
      const tabs = await readXlsx(await zip(book, deflate));
      expect(tabs.map((t) => t.name)).toEqual(["Summary", "October"]);
      expect(tabs[0].rows).toEqual([
        ["Line", "", "Total"],
        ["GPU hours", "TRUE", "4305"],
        ["", "", ""],
        ["Misc", "", "107.5"],
      ]);
      expect(tabs[1].rows).toEqual([["Day"]]);
    });
  }
  it("says so when a file is not an xlsx", async () => {
    await expect(readSheet("x.xlsx", enc.encode("not a zip at all, just text"))).rejects.toThrow(/not an xlsx/);
  });
  it("reads a csv's bytes into one tab", async () => {
    const d = await readSheet("judge.csv", enc.encode("A,B\n1,2\n"));
    expect(d.kind).toBe("csv");
    expect(d.tabs[0].rows).toEqual([
      ["A", "B"],
      ["1", "2"],
    ]);
  });
});

const BODY = [
  ["Relevance", "92.5", "+3.1"],
  ["length", "74.0", "-2.3"],
  ["Safety", "97.3", ""],
  ["Tone", "92.5", "+1.4"],
];
const HEAD = ["Judge", "Agreement %", "Change"];

describe("the card's arithmetic", () => {
  it("reads numbers as shown", () => {
    expect(num("1,240")).toBe(1240);
    expect(num("$31.50")).toBe(31.5);
    expect(num("92.5%")).toBe(92.5);
    expect(num("−2.3")).toBe(-2.3);
    expect(num("+3.1")).toBe(3.1);
    expect(num("Q4")).toBeNull();
    expect(num("")).toBeNull();
    expect(numCols(HEAD, BODY)).toEqual([false, true, true]);
  });
  it("a click sorts low to high; the same column again flips it, and again flips back", () => {
    let s = nextSort(null, 1);
    expect(s).toEqual({ col: 1, dir: 1 });
    expect(sortOrder(BODY, s)).toEqual([1, 0, 3, 2]);
    s = nextSort(s, 1);
    expect(s).toEqual({ col: 1, dir: -1 });
    expect(sortOrder(BODY, s)).toEqual([2, 0, 3, 1]);
    s = nextSort(s, 1);
    expect(s).toEqual({ col: 1, dir: 1 });
    expect(nextSort(s, 0)).toEqual({ col: 0, dir: 1 });
  });
  it("text sorts case-blind; blanks stay last both ways; no sort keeps the file's order", () => {
    expect(sortOrder(BODY, { col: 0, dir: 1 })).toEqual([1, 0, 2, 3]);
    expect(sortOrder(BODY, { col: 2, dir: 1 })).toEqual([1, 3, 0, 2]);
    expect(sortOrder(BODY, { col: 2, dir: -1 })).toEqual([0, 3, 1, 2]);
    expect(sortOrder(BODY, null)).toEqual([0, 1, 2, 3]);
  });
  it("draws each number cell's bar against its column", () => {
    const isNum = numCols(HEAD, BODY);
    const ext = extents(HEAD, BODY, isNum);
    expect(ext[0]).toBeNull();
    expect(ext[1]).toEqual({ min: 74, max: 97.3 });
    expect(barPct("74.0", ext[1])).toBe(8);
    expect(barPct("97.3", ext[1])).toBe(100);
    expect(barPct("", ext[2])).toBe(0);
    expect(barPct("5", { min: 5, max: 5 })).toBe(0);
  });
  it("the figures strip reads the sorted number column, else the one that varies most", () => {
    const isNum = numCols(HEAD, BODY);
    const ext = extents(HEAD, BODY, isNum);
    expect(statCol({ col: 1, dir: 1 }, isNum, ext)).toBe(1);
    expect(statCol({ col: 0, dir: 1 }, isNum, ext)).toBe(2);
    expect(stats(BODY, 1)).toEqual({ sum: "356", avg: "89.1", min: "74", max: "97.3" });
    expect(stats(BODY, -1)).toBeNull();
  });
  it("copies as a tab-separated table in display order", () => {
    expect(tsv(["a", "b"], [["x\ty", "1"], ["z", "2"]], [1, 0])).toBe("a\tb\nz\t2\nx y\t1");
  });
});
