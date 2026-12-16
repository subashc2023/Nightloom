// @vitest-environment happy-dom
/* Item 1321: editing in the sheet card — only where a transcript takes the proposal, a draft kept across a remount
 * (half-typed cell included), undo per cell, Discard confirmed, Propose sends one message and clears; and his sent
 * message draws as the change card. */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";
import { googleFile, googleSheetsOfCalls } from "./googleSheet";
import SheetCard from "./SheetCard.svelte";
import UserWords from "./UserWords.svelte";
import { SHEET_PROPOSE_EVENT, SHEET_PROPOSE_QUERY, parseProposal, proposalText, type SheetProposeDetail } from "./sheetEdits";

// The strip's slide out runs on happy-dom's animations; a cancelled one must not reject unhandled (as 1263's test).
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const ID = "1AbCdEfGhIjKlMnOpQrStUvWxYz_0123456789-xy";
const sheet = () =>
  googleSheetsOfCalls([
    {
      name: "mcp__claude_ai_Google_Sheets__update_values",
      input: { spreadsheetId: ID, range: "A1", values: [["Item", "Cost"], ["Rent", 1200], ["Food", 310]] },
      result: { content: "{}", is_error: false },
    },
  ])[0];

describe("editing in the card (1321)", () => {
  let target: HTMLElement;
  let comp: ReturnType<typeof mount> | null = null;
  let sent: string[] = [];
  const take = (e: Event) => {
    e.preventDefault();
    sent.push((e as CustomEvent<SheetProposeDetail>).detail.text);
  };
  const owns = (e: Event) => e.preventDefault();
  beforeEach(() => {
    localStorage.clear();
    sent = [];
    target = document.createElement("div");
    document.body.append(target);
  });
  afterEach(() => {
    if (comp) unmount(comp);
    comp = null;
    target.remove();
  });
  const draw = async (extra: Record<string, unknown> = {}) => {
    const g = sheet();
    comp = mount(SheetCard, { target, props: { file: googleFile(g), google: g, acts: { open: () => {}, copy: () => {} }, ...extra } });
    flushSync();
    await tick();
    flushSync();
  };
  const cell = (r: number, c: number) => target.querySelectorAll("tbody tr")[r].querySelectorAll("td")[c + 1] as HTMLElement;
  const type = async (r: number, c: number, v: string, key = "Enter") => {
    cell(r, c).dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    flushSync();
    const i = cell(r, c).querySelector("input")!;
    i.value = v;
    i.dispatchEvent(new Event("input", { bubbles: true }));
    if (key) i.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    flushSync();
    await tick();
  };
  const button = (re: RegExp) => [...target.querySelectorAll<HTMLButtonElement>(".sc-prop button")].find((b) => re.test(b.textContent ?? ""))!;

  it("read-only where nothing can send (a pane, the phone), with the phone's note", async () => {
    await draw({ editNote: "Editing cells is on the Mac for now" });
    cell(0, 1).dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    flushSync();
    expect(cell(0, 1).querySelector("input")).toBeNull();
    expect(target.textContent).toContain("Editing cells is on the Mac for now");
  });

  it("edits, undoes per cell, keeps the draft across a remount, and Propose sends one message then clears", async () => {
    target.addEventListener(SHEET_PROPOSE_QUERY, owns);
    target.addEventListener(SHEET_PROPOSE_EVENT, take);
    await draw();
    await type(0, 1, "1300");
    await type(1, 0, "Groceries");
    expect(cell(0, 1).classList.contains("edited")).toBe(true);
    expect(target.querySelector(".sc-pill")?.textContent).toBe("edited · 2");
    expect(target.querySelectorAll(".sc-prop-list li")).toHaveLength(2);
    // undo one cell
    target.querySelectorAll<HTMLButtonElement>(".sc-undo")[1].click();
    flushSync();
    expect(target.querySelectorAll(".sc-prop-list li")).toHaveLength(1);
    // half-typed, then leave (unmount) and come back
    cell(1, 1).dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    flushSync();
    const i = cell(1, 1).querySelector("input")!;
    i.value = "31";
    i.dispatchEvent(new Event("input", { bubbles: true }));
    unmount(comp!);
    comp = null;
    target.innerHTML = "";
    await draw();
    expect(target.querySelectorAll(".sc-prop-list li")).toHaveLength(1);
    expect((cell(1, 1).querySelector("input") as HTMLInputElement | null)?.value).toBe("31");
    cell(1, 1).querySelector("input")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    flushSync();
    // Propose
    expect(button(/Propose/).textContent).toContain("Propose 2 edits");
    button(/Propose/).click();
    flushSync();
    expect(sent).toHaveLength(1);
    const p = parseProposal(sent[0])!;
    expect(p.file.kind).toBe("gsheet");
    expect(p.cells.map((c) => [c.cell, c.old, c.new])).toEqual([
      ["B2", "1200", "1300"],
      ["B3", "310", "31"],
    ]);
    // The strip slides out (its outro keeps it a moment); the pill is gone at once.
    expect(target.querySelector(".sc-pill")).toBeNull();
    expect(localStorage.getItem(`nightloom.sheetEdits.${ID}`)).toBeNull();
  });

  it("Esc leaves a cell as it was; Discard asks once more before dropping", async () => {
    target.addEventListener(SHEET_PROPOSE_QUERY, owns);
    await draw();
    await type(0, 0, "nope", "Escape");
    expect(target.querySelector(".sc-prop")).toBeNull();
    await type(0, 0, "Rent2");
    button(/Discard/).click();
    flushSync();
    expect(target.querySelector(".sc-prop")).not.toBeNull();
    button(/Discard/).click();
    flushSync();
    expect(target.querySelector(".sc-pill")).toBeNull();
  });

  it("a send nobody took keeps the edits and says so", async () => {
    target.addEventListener(SHEET_PROPOSE_QUERY, owns);
    await draw();
    await type(0, 1, "9");
    button(/Propose/).click();
    flushSync();
    expect(target.textContent).toContain("Not sent — your edits are kept.");
    expect(target.querySelectorAll(".sc-prop-list li")).toHaveLength(1);
  });
});

describe("his sent proposal (1321)", () => {
  it("draws as the change card, his note after it as words", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const text = proposalText({ name: "budget.xlsx", kind: "xlsx", where: "/x/budget.xlsx" }, [{ tab: "Sheet1", cell: "B4", head: "Cost", old: "1,200", new: "1,300" }], "thanks");
    const c = mount(UserWords, { target, props: { text } });
    flushSync();
    expect(target.querySelector("[data-sheet-proposal]")).not.toBeNull();
    expect(target.querySelector(".sp-list li")?.textContent).toContain("B4");
    expect(target.textContent).toContain("thanks");
    expect(target.textContent).not.toContain("sheet-edits");
    unmount(c);
    target.remove();
  });
});
