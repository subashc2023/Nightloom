/* Item 1321: a sheet card's edits as one proposal the model accepts (blocker 2728), and his addition: the model may
 * revise an edit that would break something and says per cell what it did. */
import { describe, expect, it } from "vitest";
import { cellName, emptyDraft, instruction, parseProposal, proposalText, readDraft, setCell, staleOf, undoCell } from "./sheetEdits";
import { googleSheetsOfCalls } from "./googleSheet";

describe("the draft", () => {
  it("adds, replaces, drops on retyping the original, and undoes per cell", () => {
    let d = setCell(emptyDraft(), 0, 2, 1, "1200", "1300");
    d = setCell(d, 0, 0, 0, "Rent", "Rent+");
    expect(d.edits).toHaveLength(2);
    d = setCell(d, 0, 2, 1, "ignored: the first old stays", "1400");
    expect(d.edits[0]).toEqual({ tab: 0, r: 2, c: 1, old: "1200", new: "1400" });
    d = setCell(d, 0, 2, 1, "x", "1200");
    expect(d.edits).toHaveLength(1);
    d = undoCell(d, 0, 0, 0);
    expect(d.edits).toEqual([]);
  });
  it("reads back a stored draft, half-typed cell included; junk costs only itself", () => {
    const d = {
      edits: [
        { tab: 0, r: 1, c: 2, old: "a", new: "b" },
        { tab: -1, r: 0, c: 0, old: "", new: "" },
      ],
      typing: { tab: 0, r: 3, c: 0, text: "half" },
    };
    const back = readDraft(JSON.stringify(d));
    expect(back.edits).toHaveLength(1);
    expect(back.typing).toEqual({ tab: 0, r: 3, c: 0, text: "half" });
    expect(readDraft("{nope")).toEqual(emptyDraft());
  });
  it("stale when the cell no longer reads as it did", () => {
    expect(staleOf({ tab: 0, r: 0, c: 0, old: "5", new: "6" }, "5")).toBe(false);
    expect(staleOf({ tab: 0, r: 0, c: 0, old: "5", new: "6" }, "7")).toBe(true);
  });
});

describe("addresses", () => {
  it("names a body cell under the header, offset by where the grid sits", () => {
    expect(cellName(0, 0)).toBe("A2");
    expect(cellName(2, 1)).toBe("B4");
    expect(cellName(0, 0, { row: 4, col: 2 })).toBe("C6");
  });
  it("a Google grid that starts past A1 keeps its origin", () => {
    const [g] = googleSheetsOfCalls([
      {
        name: "mcp__x_Google_Sheets__update_values",
        input: { spreadsheetId: "abcDEF123_-xyz", range: "Q1!C5", values: [["Item", "Cost"], ["Rent", 1200]] },
        result: { content: "{}", is_error: false },
      },
    ]);
    expect(g.data.tabs[0].origin).toEqual({ row: 4, col: 2 });
    expect(cellName(0, 1, g.data.tabs[0].origin)).toBe("D6");
  });
});

describe("the message", () => {
  const file = { name: "budget.xlsx", kind: "xlsx" as const, where: "/Users/me/budget.xlsx" };
  const cells = [
    { tab: "Q1", cell: "B4", head: "Cost", old: "1,200", new: "1,300" },
    { tab: "Q1", cell: "C2", head: 'Note "quoted" → arrow', old: "", new: "a → b", now: "x" },
  ];
  it("asks for one step, the model writing the file, and a revision where an edit would break something", () => {
    const t = proposalText(file, cells);
    expect(t.startsWith("Proposed sheet edits — budget.xlsx (2 cells).")).toBe(true);
    expect(t).toContain("in one step");
    expect(t).toContain("make_sheet with replace: true");
    expect(t).toContain("would break something");
    expect(t).toContain('"revised: what you did and why"');
    expect(instruction("gsheet")).toContain("Sheets connector");
  });
  it("parses back exactly, quotes and arrows inside cells included, with his note after", () => {
    const t = proposalText(file, cells, "also bold the header");
    expect(parseProposal(t)).toEqual({ file, cells, note: "also bold the header" });
  });
  it("a message he typed is never taken for one", () => {
    expect(parseProposal("Proposed sheet edits are cool")).toBeNull();
    expect(parseProposal('hello\n```sheet-edits\nfile: "a"\n```')).toBeNull();
    const broken = proposalText(file, cells).replace("B4 ", "B4 junk ");
    expect(parseProposal(broken)).toBeNull();
  });
});
