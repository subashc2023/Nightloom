// @vitest-environment happy-dom
/*
 * Item 1250: typed maths and the sum's answer in the phone's boxes. A textarea set up as the phone's chat box is
 * (`use:promptBox` + `use:typedMathBox`, the sum ghost installed with `{ tap: true }` as `remote/main.ts` does),
 * typed into a key at a time: the strip appears after the pause, never mid-formula; ✓ wraps it (one edit); Undo puts
 * back exactly what he typed; × keeps it as typed; the strip waits while a sum's answer shows and the answer goes in
 * by a tap. Nothing he typed is ever lost.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync } from "svelte";
import { typedMathBox } from "../lib/typedMathBox.svelte";
import { promptBox } from "./promptBox";
import { installSumGhost, hideSum, shownSum } from "../lib/sumGhostField";
import { typedMathPrefs } from "../lib/typedMathPrefs.svelte";
import { sumAnswers } from "../lib/sumPrefs.svelte";

const PAUSE = 60;
let box: HTMLTextAreaElement;
let undo: Array<() => void> = [];

beforeEach(() => {
  document.body.innerHTML = "";
  typedMathPrefs.on = true;
  sumAnswers.on = true;
  box = document.createElement("textarea");
  document.body.appendChild(box);
  const pb = promptBox(box, { commands: true });
  const tm = typedMathBox(box, { key: `phone:test-${Math.random()}`, pauseMs: PAUSE });
  const off = installSumGhost(window, { tap: true });
  undo = [() => pb.destroy(), () => tm.destroy(), off];
  box.focus();
  box.dispatchEvent(new FocusEvent("focus"));
});
afterEach(() => {
  for (const u of undo) u();
  hideSum();
});

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
async function settle(ms = PAUSE + 30): Promise<void> {
  flushSync();
  await wait(ms);
  flushSync();
}
/** A phone keyboard's key: the character at the caret, then `input`. */
function key1(ch: string): void {
  const at = box.selectionStart;
  box.value = box.value.slice(0, at) + ch + box.value.slice(box.selectionEnd);
  box.selectionStart = box.selectionEnd = at + 1;
  box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: ch }));
  flushSync();
}
async function typeSlowly(s: string): Promise<string[][]> {
  const seen: string[][] = [];
  for (const ch of s) {
    key1(ch);
    await settle(ch === " " ? PAUSE + 30 : 5);
    seen.push(offered());
  }
  return seen;
}
const strip = () => document.querySelector(".nl-tm");
const offered = () => [...document.querySelectorAll(".nl-tm .chip .src")].map((e) => e.textContent ?? "");
const tap = (label: string) => {
  const b = [...document.querySelectorAll<HTMLButtonElement>(".nl-tm button")].find((x) => x.textContent === label);
  if (!b) throw new Error(`no ${label} on the strip`);
  // A tap keeps the box focused: pointerdown and mousedown are taken.
  expect(b.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }))).toBe(false);
  b.click();
  flushSync();
};
const EDGE_OP = /[+\-*/=<>≤≥≠^_±·×÷√]\s*$/;

describe("1250: typed maths in the phone's box", () => {
  it("his line: offered after the pause, never half a formula; ✓ wraps it; Undo gives back exactly what he typed", async () => {
    const seen = await typeSlowly("the SE is 1.5 / √n");
    for (const o of seen) for (const src of o) expect(src).not.toMatch(EDGE_OP);
    await settle();
    expect(offered()).toEqual(["1.5 / √n"]);
    expect(strip()?.querySelector(".tex")?.innerHTML).not.toBe("");
    tap("✓");
    expect(box.value).toBe("the SE is $\\frac{1.5}{\\sqrt{n}}$");
    expect(box.selectionStart).toBe(box.value.length);
    // The strip now offers Undo.
    tap("Undo");
    expect(box.value).toBe("the SE is 1.5 / √n");
    await settle();
    // He said no by undoing: not offered again straight away.
    expect(offered()).toEqual([]);
  });

  it("× keeps it as typed (no text changes) and it is not offered again in this draft", async () => {
    await typeSlowly("so σ² = 4 ");
    await settle();
    expect(offered()).toEqual(["σ² = 4"]);
    tap("×");
    expect(box.value).toBe("so σ² = 4 ");
    await typeSlowly("ok");
    await settle();
    expect(offered()).toEqual([]);
  });

  it("several formulas: Use all wraps every one in one edit", async () => {
    await typeSlowly("H_0: μ = 5 vs H_a: μ > 5");
    await settle();
    expect(offered()).toEqual(["H_0: μ = 5", "H_a: μ > 5"]);
    tap("Use all");
    expect(box.value).toBe("$H_{0} : \\mu = 5$ vs $H_{a} : \\mu > 5$");
  });

  it("the box emptied by the page (a send) drops the strip", async () => {
    await typeSlowly("x^2 + 1");
    await settle();
    expect(strip()).not.toBeNull();
    box.value = "";
    await settle(300);
    expect(strip()).toBeNull();
  });

  it("a sum's answer: the strip waits while it shows, and a tap puts it in", async () => {
    await typeSlowly("s^2 here\n1 + 1 =");
    await settle();
    expect(shownSum()?.ghost.trim()).toBe("2");
    expect(strip()).toBeNull();
    const ghost = document.querySelector<HTMLElement>(".sum-ghost-tap");
    expect(ghost?.textContent).toContain("tap");
    expect(ghost?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }))).toBe(false);
    ghost?.click();
    flushSync();
    expect(box.value).toBe("s^2 here\n1 + 1 = 2");
    await settle();
    expect(offered()).toContain("s^2");
  });
});
