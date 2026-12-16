// @vitest-environment happy-dom
/* Item 1308: the sheet card in Google mode — a Google Sheet's cells from the connector's calls, Open in Google Sheets
 * in amber in place of Open / Reveal / Save, Copy kept, the sheet's link where a file's path would be. */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";
import { googleFile, googleSheetsOfCalls } from "./googleSheet";
import SheetCard from "./SheetCard.svelte";

const ID = "1AbCdEfGhIjKlMnOpQrStUvWxYz_0123456789-xy";
const S = "mcp__claude_ai_Google_Sheets__";
const ok = (content = "{}") => ({ content, is_error: false });

describe("the card in Google mode (1308)", () => {
  let target: HTMLElement;
  let comp: ReturnType<typeof mount> | null = null;
  beforeEach(() => {
    localStorage.clear();
    target = document.createElement("div");
    document.body.append(target);
  });
  afterEach(() => {
    if (comp) unmount(comp);
    comp = null;
    target.remove();
  });

  it("draws the cells with Open in Google Sheets in amber and no file buttons", async () => {
    const [g] = googleSheetsOfCalls([
      { name: `${S}update_values`, input: { spreadsheetId: ID, range: "A1", values: [["Item", "Cost"], ["Rent", 1200], ["Food", 310]] }, result: ok() },
    ]);
    let opened = 0;
    comp = mount(SheetCard, { target, props: { file: googleFile(g), google: g, acts: { open: () => opened++, copy: () => {} } } });
    flushSync();
    await tick();
    expect(target.querySelector(".dcr-title")?.textContent).toBe("Google Sheet");
    expect(target.querySelector(".dcr-st")?.textContent).toContain("Google Sheet · 2 rows × 2 cols");
    expect(target.querySelectorAll("tbody tr").length).toBe(2);
    const btns = [...target.querySelectorAll<HTMLButtonElement>(".sc-acts button")].map((b) => b.textContent?.trim());
    expect(btns).toEqual(["Open in Google Sheets", "Copy"]);
    const open = target.querySelector<HTMLButtonElement>(".sc-acts .ns-btn.accent")!;
    open.click();
    expect(opened).toBe(1);
    expect(target.querySelector(".sc-path")?.textContent).toBe(`docs.google.com/spreadsheets/d/${ID}`);
  });
});
