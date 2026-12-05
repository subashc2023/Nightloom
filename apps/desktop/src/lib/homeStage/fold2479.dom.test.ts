// @vitest-environment happy-dom
/*
 * Blocker 2479 (item 1175 polish): Home's Handled list folds a run of identical rows (15 "Exam 4 · Finished" in a row)
 * into one row with its count, which opens to show each row. The pure fold, then the real Handled menu: the count, a
 * click that opens and shuts the fold, its check marking every row in it seen, and the fold kept open across leaving
 * Home and coming back.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import "../asides.svelte";
import { home } from "../home.svelte";
import { stage } from "./stageState.svelte";
import { handledRows, handledRuns, pruneRuns } from "./watch";
import HandledMenu from "./HandledMenu.svelte";

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const at = (min: number) => new Date(Date.UTC(2026, 11, 4, 16, min)).toISOString();
const exam = (min: number) => ({ at: at(min), kind: "done", label: "Exam 4", chat: "c4", project: null, line: "Finished" });
const other = (min: number, label: string) => ({ at: at(min), kind: "done", label, chat: "c9", project: null, line: "Finished" });

describe("handledRuns (blocker 2479)", () => {
  it("folds only consecutive identical rows, keeps the order, and drops nothing", () => {
    const rows = [other(0, "Scan"), ...Array.from({ length: 15 }, (_, i) => exam(1 + i)), other(20, "CI"), exam(21)];
    const h = handledRows(rows, null, {});
    const runs = handledRuns(h.list);
    expect(runs.map((r) => r.rows.length)).toEqual([1, 1, 15, 1]);
    expect(runs.flatMap((r) => r.rows)).toEqual(h.list);
    expect(runs[2].key.startsWith("run:")).toBe(true);
    expect(runs[0].key).toBe(h.list[0].key);
    expect(runs[2].unseen).toBe(15);
  });
  it("keeps a run's key as newer copies join it", () => {
    const base = Array.from({ length: 3 }, (_, i) => exam(i));
    const k1 = handledRuns(handledRows(base, null, {}).list)[0].key;
    const k2 = handledRuns(handledRows([...base, exam(9)], null, {}).list)[0].key;
    expect(k2).toBe(k1);
  });
  it("lets go of folds no longer on the list, and returns the same object when none went", () => {
    const open = { "run:a": 1 };
    expect(pruneRuns(open, [{ key: "run:a" }])).toBe(open);
    expect(pruneRuns(open, [{ key: "run:b" }])).toEqual({});
  });
});

const roots: ReturnType<typeof mount>[] = [];
afterEach(() => {
  while (roots.length) unmount(roots.pop()!);
  document.body.innerHTML = "";
  home.rows = [];
  delete stage.ui.handled;
});

function open() {
  home.rows = [other(0, "Morning scan"), ...Array.from({ length: 15 }, (_, i) => exam(1 + i))] as typeof home.rows;
  const host = document.createElement("div");
  host.setAttribute("data-home-stage", "");
  document.body.appendChild(host);
  roots.push(mount(HandledMenu, { target: host }));
  flushSync();
  const btn = host.querySelector<HTMLButtonElement>(".hm-btn")!;
  if (btn.getAttribute("aria-expanded") !== "true") btn.click();
  flushSync();
  return host;
}

describe("the Handled menu folds repeats (blocker 2479)", () => {
  it("draws 15 identical rows as one row with ×15 that opens to each and shuts again", () => {
    const host = open();
    expect(host.querySelectorAll(".hm-list > .hm-row")).toHaveLength(2);
    const run = host.querySelector<HTMLElement>("[data-handled-run]")!;
    expect(run.querySelector(".hm-x")?.textContent).toBe("×15");
    expect(run.getAttribute("aria-expanded")).toBe("false");
    run.click();
    flushSync();
    expect(run.getAttribute("aria-expanded")).toBe("true");
    expect(host.querySelectorAll("[data-handled-fold] .hm-row")).toHaveLength(15);
    // A row inside the fold opens its own detail, as any row does.
    host.querySelector<HTMLElement>("[data-handled-fold] .hm-row")!.click();
    flushSync();
    expect(host.querySelector("[data-handled-fold] .h9-detail")).not.toBeNull();
    run.click();
    flushSync();
    expect(host.querySelector("[data-handled-fold]")).toBeNull();
  });
  it("the fold row's check marks all its rows seen", () => {
    const host = open();
    const run = host.querySelector<HTMLElement>("[data-handled-run]")!;
    run.querySelector<HTMLButtonElement>(".hm-seen")!.click();
    flushSync();
    expect(Object.keys((stage.ui.handled as { marked: Record<string, number> }).marked)).toHaveLength(15);
    expect(host.querySelector("[data-handled-run]")!.classList.contains("seen")).toBe(true);
  });
  it("keeps the fold open after leaving Home and coming back", () => {
    let host = open();
    host.querySelector<HTMLElement>("[data-handled-run]")!.click();
    flushSync();
    while (roots.length) unmount(roots.pop()!);
    document.body.innerHTML = "";
    host = open();
    expect(host.querySelector("[data-handled-run]")!.getAttribute("aria-expanded")).toBe("true");
    expect(host.querySelectorAll("[data-handled-fold] .hm-row")).toHaveLength(15);
  });
});
