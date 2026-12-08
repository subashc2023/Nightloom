// @vitest-environment happy-dom
/*
 * Item 1232 (his words, 2026-12-08: in a long draft with tables "if I click anywhere on that line, it isn't
 * actually click on that line. The cursor stays at the end"; a double-click on "Unvisited" selected the "5" at
 * the line's end). CodeMirror maps a click to text through the heights it measured of each line and block
 * widget — a widget's border box, never its margin. The table grid (`.cm-cgrid`) carried `margin: 4px … 4px`,
 * so each grid put every line under it 8px lower than CodeMirror had it; after three grids a click on the last
 * line fell past the end of the text. Measured in WebKit on the real LiveBox (nightshift-code
 * notes/runner-design/1232-harness): 8 of 10 probed lines a line off before, 0 of 10 after.
 * happy-dom lays nothing out, so this pins the cause: no block widget the box draws (grid, rendered quote,
 * display maths) may take vertical margin outside its own box. (The code fence is lines, not a widget; its
 * language picker floats inside its line, whose height CodeMirror measures with it.)
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { EditorView } from "@codemirror/view";
import { boxDrawing, composerState, composerTheme } from "./composerEditor";
import { noteExtensions, noteState } from "./noteEditor";

vi.hoisted(() => {
  if (!("ResizeObserver" in globalThis)) {
    (globalThis as { ResizeObserver?: unknown }).ResizeObserver = class {
      observe() {}
      unobserve() {}
      disconnect() {}
    };
  }
});

// Synthetic, shaped like his draft: wide tables, inline maths, a vertex table, the "Unvisited" line last.
const wide = (k: string) =>
  ["| idx | " + Array.from({ length: 13 }, (_, i) => String(i)).join(" | ") + " |", "|" + "---|".repeat(14), `| ${k} | 2 |  | 4 | 5 |  | 7 | 8 |  | 10 | 11 |  | 13 |  |`].join("\n");
const DRAFT = [
  "1.", wide("key"), "", "b. 3/7", "", "f.", wide("val"), "", "l. search is $O (1)$", "",
  "$$\\sum_{i=0}^{n} i$$", "", "> a quoted line", "", "```", "code", "```", "",
  "| Vertex | distTo[] | edgeTo[] |", "|---|---|---|", "| 0 | 0 | 0 |", "| 1 | inf, 1 | 0 |", "", "Unvisited: 1, 2, 3, 4, 5",
].join("\n");

let view: EditorView | null = null;
afterEach(() => {
  view?.destroy();
  view = null;
  document.body.replaceChildren();
});

/** Every rule of the box's stylesheet as [selector, declarations] — CodeMirror's theme, as mounted. */
function themeRules(): Array<[string, string]> {
  const out: Array<[string, string]> = [];
  for (const sheet of Array.from(document.styleSheets)) {
    for (const r of Array.from(sheet.cssRules)) {
      const m = /^([^{]+)\{([^}]*)\}/.exec(r.cssText);
      if (m) out.push([m[1].trim(), m[2]]);
    }
  }
  if (out.length === 0) {
    for (const st of Array.from(document.querySelectorAll("style"))) {
      for (const m of (st.textContent ?? "").matchAll(/([^{}]+)\{([^}]*)\}/g)) out.push([m[1].trim(), m[2]]);
    }
  }
  return out;
}

/** The vertical margins a declaration block sets, in any unit; "0" for none. */
function verticalMargins(decl: string): string[] {
  const got: string[] = [];
  for (const m of decl.matchAll(/margin(-top|-bottom|-block[a-z-]*)?\s*:\s*([^;]+)/g)) {
    const parts = m[2].trim().split(/\s+/);
    if (!m[1]) got.push(parts[0], parts[2] ?? parts[0]);
    else got.push(...parts);
  }
  return got.filter((v) => !/^0(px|em|rem)?$/.test(v));
}

describe("item 1232: a click lands on the line it is drawn on, below every block the box draws", () => {
  function mountBox(): HTMLElement {
    const parent = document.createElement("div");
    document.body.appendChild(parent);
    view = new EditorView({ state: composerState(DRAFT, [composerTheme, boxDrawing.of("plain")], 0, false), parent });
    return view.contentDOM;
  }

  it("the draft draws its three tables as grids (the case he hit)", () => {
    const content = mountBox();
    expect(content.querySelectorAll(".cm-cgrid").length).toBe(3);
  });

  it("no block widget's own class takes vertical margin (CodeMirror does not measure it)", () => {
    mountBox();
    const rules = themeRules();
    expect(rules.length).toBeGreaterThan(0);
    for (const cls of ["cm-cgrid", "cm-cqrender", "cm-cmath-display"]) {
      const own = rules.filter(([sel]) => sel.split(",").some((s) => new RegExp(`\\.${cls}(?![\\w-])[^\\s>+~]*$`).test(s.trim())));
      for (const [sel, decl] of own) expect({ sel, margins: verticalMargins(decl) }).toEqual({ sel, margins: [] });
    }
  });

  it("the grid's room above and below is its own padding, its edge a frame inside it", () => {
    const content = mountBox();
    for (const g of Array.from(content.querySelectorAll<HTMLElement>(".cm-cgrid"))) {
      const frame = g.firstElementChild as HTMLElement | null;
      expect(frame?.className).toBe("cm-cgrid-frame");
      expect(frame?.querySelector(".cm-cgrid-table")).not.toBeNull();
      expect(frame?.querySelector(".cm-cgrid-bar")).not.toBeNull();
    }
    const grid = themeRules().find(([sel]) => /\.cm-cgrid$/.test(sel.split(",")[0].trim()));
    expect(grid?.[1]).toMatch(/padding\s*:\s*4px 10px 4px 0/);
  });
});

/*
 * The Notes editor (same class): a drawn ```mermaid diagram's `.md-diagram` carries `margin: 0.8em 0`, which
 * collapsed out of `.cm-ndiagram` (no padding or border) — ~10px CodeMirror never measured. Measured in WebKit
 * on the real NoteEditor: every line under a diagram mapped 10.3px low and ↑ skipped the `---` line under it;
 * after, 0px and no skip. Each note block widget's root must hold its children's margins.
 */
describe("item 1232: the Notes editor's drawn blocks hold their children's margins", () => {
  it("diagram, table and display-maths roots are flow-root (no margin collapses out unmeasured)", () => {
    const parent = document.createElement("div");
    document.body.appendChild(parent);
    view = new EditorView({ state: noteState("# n\n\nx", 0, noteExtensions({ onChange: () => {} })), parent });
    const rules = themeRules();
    for (const cls of ["cm-ndiagram", "cm-ntable", "cm-nmath-block"]) {
      const own = rules.filter(([sel]) => new RegExp(`\\.${cls}$`).test(sel.split(",")[0].trim()));
      expect({ cls, flowRoot: own.some(([, d]) => /display\s*:\s*flow-root/.test(d)) }).toEqual({ cls, flowRoot: true });
      for (const [sel, decl] of own) expect({ sel, margins: verticalMargins(decl) }).toEqual({ sel, margins: [] });
    }
  });
});
