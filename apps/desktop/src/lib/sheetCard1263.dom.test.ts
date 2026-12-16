// @vitest-environment happy-dom
/*
 * Item 1263: the sheet card as drawn (S2 Instrument with his sort change) — each column's station is a sort control
 * over its column (aria-sort, the sorted one's arrow), a click sorts and a second click flips, Show all, the number
 * bars, the figures strip, Copy in display order, and the fold, sort and Show all kept across a remount.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";
import SheetCard from "./SheetCard.svelte";
import type { SentFile } from "./sentFiles";

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CSV = [
  "Judge,Model,Agreement %",
  "Relevance,GLM 5.3,92.5",
  "Faithfulness,GLM 5.3,91.5",
  "Length,GLM 5.3,74.0",
  "Safety,Opus 5.5,97.3",
  "Tone,Opus 5.5,93.4",
  "Length,Opus 5.5,83.5",
  "Length,Haiku 5,70.4",
].join("\n");
let n = 0;
const fileOf = (): SentFile => {
  const id = (++n).toString(16).padStart(32, "0");
  return { id, name: "judge.csv", size: CSV.length, path: `/store/${id}/judge.csv` };
};
const bytes = () => Promise.resolve(new TextEncoder().encode(CSV).buffer as ArrayBuffer);

let target: HTMLElement;
let comp: ReturnType<typeof mount> | null = null;
let copied: string[] = [];
let opened = 0;
async function draw(file: SentFile) {
  comp = mount(SheetCard, { target, props: { file, load: bytes, acts: { open: () => opened++, copy: (t: string) => copied.push(t) } } });
  for (let i = 0; i < 6; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
}
const col = (c: number) => [...target.querySelectorAll("tbody tr")].map((tr) => tr.querySelectorAll("td")[c + 1]?.textContent?.trim());
const stn = (c: number) => target.querySelectorAll<HTMLButtonElement>(".sc-stn")[c];
const th = (c: number) => target.querySelectorAll<HTMLElement>(".sc-bus th")[c + 1];
const click = async (el: HTMLElement) => {
  el.click();
  flushSync();
  await tick();
};

beforeEach(() => {
  localStorage.clear();
  target = document.createElement("div");
  document.body.append(target);
  copied = [];
  opened = 0;
});
afterEach(() => {
  if (comp) unmount(comp);
  comp = null;
  target.remove();
});

describe("the sheet card (1263, S2 Instrument)", () => {
  it("draws the header as sort stations over their columns, five rows, and Show all", async () => {
    await draw(fileOf());
    expect(target.querySelectorAll(".sc-bus th").length).toBe(4);
    expect(stn(0).textContent).toContain("Judge");
    expect(target.querySelector("[role=tab]")).toBeNull();
    expect([0, 1, 2].map((c) => th(c).getAttribute("aria-sort"))).toEqual(["none", "none", "none"]);
    expect(th(2).classList.contains("num")).toBe(true);
    expect(th(0).classList.contains("num")).toBe(false);
    expect(target.querySelectorAll("tbody tr").length).toBe(5);
    const more = target.querySelector<HTMLButtonElement>(".sc-more")!;
    expect(more.textContent).toContain("Show all 7 rows");
    await click(more);
    expect(target.querySelectorAll("tbody tr").length).toBe(7);
    expect(more.textContent).toContain("Show 5 rows");
  });

  it("a click sorts by the column, a second flips it; the arrow and aria-sort follow", async () => {
    await draw(fileOf());
    await click(stn(2));
    expect(th(2).getAttribute("aria-sort")).toBe("ascending");
    expect(col(2)).toEqual(["70.4", "74.0", "83.5", "91.5", "92.5"]);
    expect(stn(2).querySelector(".sc-sg.on")).not.toBeNull();
    expect(stn(2).querySelector(".sc-sg.down")).toBeNull();
    expect(stn(2).querySelector(".sc-glide")).not.toBeNull();
    await click(stn(2));
    expect(th(2).getAttribute("aria-sort")).toBe("descending");
    expect(col(2)).toEqual(["97.3", "93.4", "92.5", "91.5", "83.5"]);
    expect(stn(2).querySelector(".sc-sg.down")).not.toBeNull();
    await click(stn(0));
    expect(th(0).getAttribute("aria-sort")).toBe("ascending");
    expect(th(2).getAttribute("aria-sort")).toBe("none");
    expect(stn(2).querySelector(".sc-glide")).toBeNull();
    expect(col(0)).toEqual(["Faithfulness", "Length", "Length", "Length", "Relevance"]);
  });

  it("number cells carry bars scaled to their column; the strip reads the sorted column", async () => {
    await draw(fileOf());
    await click(target.querySelector<HTMLButtonElement>(".sc-more")!);
    const bars = [...target.querySelectorAll<HTMLElement>("tbody tr td:nth-child(4) .sc-bar")].map((b) => parseFloat(b.style.width));
    expect(bars.length).toBe(7);
    expect(Math.min(...bars)).toBe(8);
    expect(Math.max(...bars)).toBe(100);
    expect(target.querySelectorAll("tbody td:nth-child(2) .sc-bar").length).toBe(0);
    await click(stn(2));
    const strip = target.querySelector(".sc-stats")!.textContent!.replace(/\s+/g, " ");
    expect(strip).toContain("Agreement %");
    expect(strip).toContain("min 70.4");
    expect(strip).toContain("max 97.3");
  });

  it("Copy gives the table in the order shown; Open calls the surface's open", async () => {
    await draw(fileOf());
    await click(stn(2));
    await click(stn(2));
    const btns = [...target.querySelectorAll<HTMLButtonElement>(".sc-acts button")];
    await click(btns.find((b) => b.textContent?.includes("Copy"))!);
    expect(copied[0].split("\n")[0]).toBe("Judge\tModel\tAgreement %");
    expect(copied[0].split("\n")[1]).toBe("Safety\tOpus 5.5\t97.3");
    await click(btns.find((b) => b.textContent?.includes("Open"))!);
    expect(opened).toBe(1);
    expect(btns.some((b) => b.textContent?.includes("Reveal"))).toBe(false);
  });

  it("keeps the sort, Show all and the fold across a remount", async () => {
    const f = fileOf();
    await draw(f);
    await click(stn(2));
    await click(stn(2));
    await click(target.querySelector<HTMLButtonElement>(".sc-more")!);
    unmount(comp!);
    await draw(f);
    expect(th(2).getAttribute("aria-sort")).toBe("descending");
    expect(target.querySelectorAll("tbody tr").length).toBe(7);
    await click(target.querySelector<HTMLButtonElement>(".dcr-head")!);
    unmount(comp!);
    await draw(f);
    expect(target.querySelector(".sc-grid")).toBeNull();
    expect(target.querySelector(".dcr-sum")!.textContent).toContain("7 rows");
  });

  it("says so when the file cannot be read, and keeps Open", async () => {
    const f = fileOf();
    comp = mount(SheetCard, { target, props: { file: f, load: () => Promise.reject(new Error("gone")), acts: { open: () => opened++, copy: () => {} } } });
    for (let i = 0; i < 4; i++) {
      flushSync();
      await tick();
      await new Promise((r) => setTimeout(r, 0));
    }
    expect(target.querySelector(".sc-note.err")!.textContent).toContain("gone");
    expect([...target.querySelectorAll(".sc-acts button")].some((b) => b.textContent?.includes("Open"))).toBe(true);
  });
});
