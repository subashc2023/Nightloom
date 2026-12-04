// @vitest-environment happy-dom
/*
 * UI wave B (items 1140, 1141, 1142) — Jarvis dress, purely visual. His words: 1140 "this doesnt feel jarvis
 * enough"; 1141 "more jarvis look for embedded images."; 1142 "need something that looks good but still copies
 * normally (like is jus a design thing doesnt change functionailty)". These pin that the new marks add no text and
 * change no words, labels, clicks or copied characters.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { dress } from "./diagrams";
import { DIAGRAM_CLASS } from "./diagramBlock";

vi.mock("dompurify", async (orig) => {
  const m = (await orig()) as { default: object };
  return { default: new Proxy(m.default, { get: (t, k) => (k === "isSupported" ? false : Reflect.get(t, k)) }) };
});


const here = (p: string) => readFileSync(resolve(__dirname, p), "utf8");
let cleanup: (() => void)[] = [];
afterEach(() => {
  for (const c of cleanup) c();
  cleanup = [];
});

const SVG_SRC = '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><line x1="0" y1="0" x2="200" y2="100" stroke="black"/></svg>';
const SVG_BLOCK = `<div class="${DIAGRAM_CLASS}" data-diagram="svg" data-diagram-src="${encodeURIComponent(SVG_SRC)}"><pre><code class="language-svg"></code></pre></div>`;

describe("item 1141: a drawn block's Jarvis frame is decoration only", () => {
  it("four aria-hidden corner brackets with no text frame the drawing; head words and Copy are unchanged", () => {
    const box = document.createElement("div");
    box.className = "markdown";
    box.innerHTML = SVG_BLOCK;
    document.body.appendChild(box);
    cleanup.push(() => box.remove());
    const el = box.querySelector(`.${DIAGRAM_CLASS}`)!;
    const copied: string[] = [];
    dress(el, { copy: (t) => copied.push(t) });
    const frame = el.querySelector(".md-diagram-frame")!;
    expect(frame).toBeTruthy();
    const bks = Array.from(frame.querySelectorAll(":scope > .md-diagram-bk"));
    expect(bks.map((b) => b.className)).toEqual(["md-diagram-bk tl", "md-diagram-bk tr", "md-diagram-bk bl", "md-diagram-bk br"]);
    for (const b of bks) {
      expect(b.getAttribute("aria-hidden")).toBe("true");
      expect(b.textContent).toBe("");
    }
    expect(frame.querySelector(":scope > .md-diagram-body .md-diagram-img")).toBeTruthy();
    expect(el.querySelector(".md-diagram-label")!.textContent).toBe("SVG");
    const buttons = Array.from(el.querySelectorAll<HTMLButtonElement>(".md-diagram-btn"));
    expect(buttons.map((b) => b.textContent)).toEqual(["Source", "Copy"]);
    buttons[1].click();
    expect(copied).toEqual([SVG_SRC]);
    // Source view hides the frame (brackets included) and shows the code, as before.
    buttons[0].click();
    expect(el.querySelector(".md-diagram-mount")!.classList.contains("is-source")).toBe(true);
    expect(here("diagramBlock.css")).toMatch(/\.md-diagram-mount\.is-source \.md-diagram-frame,\s*\.md-diagram-mount\.is-error \.md-diagram-frame \{\s*display: none;/);
  });

  it("the Jarvis rules are gated off Classic, and Classic draws no brackets", () => {
    const css = here("diagramBlock.css");
    expect(css).toMatch(/\n\.md-diagram-bk \{\s*display: none;/);
    const jarvis = css.slice(css.indexOf("/* Item 1141 (his")).split("\n").filter((l) => /^[^ /@}].*\{$/.test(l) && /md-diagram/.test(l) && !/^\.md-diagram/.test(l));
    expect(jarvis.length).toBeGreaterThan(20);
    for (const l of jarvis) expect(l).toMatch(/^:where\(:root:not\(\[data-layout="classic"\]\)\)/);
  });
});

