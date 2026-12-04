// @vitest-environment happy-dom
/*
 * Item 1144 (his "looks cooked"): selecting/commenting on a table in a reply.
 * - A selection across rows is highlighted as whole rows (`rowsIn`), not a patch per cell's text; a
 *   selection inside one cell keeps the text's own highlight; a drag that only reaches the start of the
 *   next row does not band it.
 * - Two chips on parts of one table read apart (`chipLabels`); a lone table chip keeps its headers.
 * - The open comment card's quoted table scrolls inside a compact preview, never cut mid-row (Composer CSS; measured
 *   in the harness shot, not here: item 980 keeps tests off component source).
 */
import { describe, expect, it } from "vitest";
import { rowsIn } from "./tableSelection";
import { chipLabels } from "./passageComments";
import { readFileSync } from "node:fs";

const appCss = readFileSync(`${process.cwd()}/src/app.css`, "utf8") // vitest runs from apps/desktop;

function table(): HTMLTableElement {
  document.body.innerHTML = `<div class="markdown"><p id="before">Intro</p><table>
<thead><tr><th>Bits</th><th>Value</th><th>Meaning</th></tr></thead>
<tbody><tr><td>00</td><td>0</td><td>none</td></tr><tr><td>01 (next 2)</td><td>1</td><td>one</td></tr><tr><td>10</td><td>2</td><td>two</td></tr></tbody>
</table><p id="after">Outro</p></div>`;
  return document.querySelector("table")!;
}
const cell = (t: HTMLTableElement, r: number, c: number) => t.rows[r].cells[c].firstChild!;

describe("1144: a selection across a table highlights whole rows", () => {
  it("bands every row the selection crosses, header included when crossed", () => {
    const t = table();
    const r = document.createRange();
    r.setStart(cell(t, 0, 1), 1);
    r.setEnd(cell(t, 2, 0), 1);
    expect(rowsIn(r)).toEqual([t.rows[0], t.rows[1], t.rows[2]]);
  });
  it("leaves a selection inside one cell to the text's own highlight", () => {
    const t = table();
    const r = document.createRange();
    r.setStart(cell(t, 2, 0), 0);
    r.setEnd(cell(t, 2, 0), 4);
    expect(rowsIn(r)).toEqual([]);
  });
  it("does not band a row the drag only reaches the start of", () => {
    const t = table();
    const r = document.createRange();
    r.setStart(cell(t, 1, 0), 0);
    r.setEnd(cell(t, 2, 0), 0);
    expect(rowsIn(r)).toEqual([t.rows[1]]);
  });
  it("bands the rows of a table a paragraph-to-paragraph selection runs through", () => {
    const t = table();
    const r = document.createRange();
    r.setStart(document.getElementById("before")!.firstChild!, 2);
    r.setEnd(document.getElementById("after")!.firstChild!, 2);
    expect(rowsIn(r)).toEqual(Array.from(t.rows));
  });
  it("is nothing for a collapsed selection", () => {
    const t = table();
    const r = document.createRange();
    r.setStart(cell(t, 1, 0), 1);
    expect(rowsIn(r)).toEqual([]);
  });
  it("styles the band and switches the text's own highlight off in that table", () => {
    expect(appCss).toMatch(/table\.tsel ::selection[\s\S]*?background: transparent/);
    expect(appCss).toMatch(/tr\.tsel-row > td,\s*table tr\.tsel-row > th \{\s*background: Highlight/);
  });
});

describe("1144: table comment chips", () => {
  const T = (rows: string[]) => ["| Bits | Value | Meaning |", "| --- | --- | --- |", ...rows].join("\n");
  it("a lone table chip keeps its headers", () => {
    expect(chipLabels([{ quote: T(["| 00 | 0 | none |"]), source: "reply" }])).toEqual(["Table · Bits, Value, Meaning · 1 row"]);
  });
  it("two chips that would read the same name their first quoted row", () => {
    const a = { quote: T(["| 00 | 0 | none |", "| 01 (next 2) | 1 | one |"]), source: "reply" as const };
    const b = { quote: T(["| 10 | 2 | two |", "| 11 | 3 | three |"]), source: "reply" as const };
    expect(chipLabels([a, b])).toEqual(["Table · from “00” · 2 rows", "Table · from “10” · 2 rows"]);
  });
  it("chips that already differ are left as they are", () => {
    const a = { quote: T(["| 00 | 0 | none |"]), source: "reply" as const };
    const b = { quote: "A plain passage", source: "reply" as const };
    expect(chipLabels([a, b])).toEqual(["Table · Bits, Value, Meaning · 1 row", "A plain passage"]);
  });
});
