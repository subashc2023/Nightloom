// @vitest-environment happy-dom
// Item 1294e: the phone's limit card (chat and aside sheet) draws its buttons as the Mac does. The card's buttons are
// app.css's `.ns-btn` (Continue is `.ns-btn.accent`, Cancel `.ns-btn.ghost`), and the phone page has no app.css, so
// Continue drew square-cornered with the browser's border and had no hover, press or disabled look.
import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import card from "../lib/LimitCard.svelte?raw";

// Vite hands a stylesheet to the test as empty; the files themselves are what each page loads.
const read = (p: string) => readFileSync(`${process.cwd()}/src/${p}`, "utf8");
const appCss = read("app.css");
const phoneCss = read("remote/limitPhone.css");
const norm = (s: string) => s.replace(/\s+/g, " ").trim();

// Top-level app.css rules (column 0) for the button kinds the card uses: `.ns-btn`, `.accent`, `.ghost`.
const macRules = [...appCss.matchAll(/^((?=[^\s@}/])[^{}\n]*\.ns-btn[^{}\n]*)\{([^}]*)\}/gm)]
  .map((m) => ({ sel: m[1].trim(), body: norm(m[2]) }))
  .filter((r) => !/\.ns-btn\.(?!accent\b|ghost\b)[\w-]/.test(r.sel) && !r.sel.includes(","));

describe("1294e: the phone card's buttons are the Mac's", () => {
  it("the card's buttons are the ns-btn kinds this covers", () => {
    const kinds = [...card.matchAll(/class="(ns-btn [^"]*)"/g)].map((m) => m[1].split(" ")[1]);
    expect(kinds.sort()).toEqual(["accent", "ghost"]);
  });
  it("every Mac rule for them has its twin on the phone, scoped to the card, with the same declarations", () => {
    expect(macRules.length).toBeGreaterThanOrEqual(15);
    for (const r of macRules) {
      const sel = r.sel.replace(".ns-btn", ":where(.limit-l2) .ns-btn");
      const esc = sel.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      const m = phoneCss.match(new RegExp(`^${esc} \\{([^}]*)\\}`, "m"));
      expect(m, sel).not.toBeNull();
      expect(norm(m![1]), sel).toBe(r.body);
    }
  });
  it("Continue is rounded on the phone (the Mac's radius token), never the browser's square", () => {
    expect(phoneCss).toMatch(/:where\(\.limit-l2\) \.ns-btn \{[^}]*border-radius: var\(--r1\);/);
  });
});
