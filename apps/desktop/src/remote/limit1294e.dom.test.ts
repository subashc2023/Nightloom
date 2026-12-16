// @vitest-environment happy-dom
// Item 1294e: every Mac component the phone page mounts draws its buttons as the Mac does. Their buttons are app.css's
// `.ns-btn` (base, accent, ghost, small, …), and the phone page has no app.css, so the limit card's Continue (and the
// buttons of PlanDials, ReplyMedia, SheetCard) drew square with the browser's border and had no hover,
// press or disabled look. One shared phone stylesheet, remote/nsBtnPhone.css, holds app.css's rules verbatim.
import { describe, expect, it } from "vitest";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import remote from "./Remote.svelte?raw";

// Vite hands a stylesheet to the test as empty; the files themselves are what each page loads.
const read = (p: string) => readFileSync(`${process.cwd()}/src/${p}`, "utf8");
const appCss = read("app.css");
const shared = read("remote/nsBtnPhone.css");
const norm = (s: string) => s.replace(/\s+/g, " ").trim();
const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

// Every top-level app.css rule (column 0) whose selector is a `.ns-btn` one.
const macRules = [...appCss.matchAll(/^((?=[^\s@}/])[^{}\n]*\.ns-btn[^{}\n]*)\{([^}]*)\}/gm)]
  .map((m) => ({ sel: m[1].trim(), body: norm(m[2]) }))
  .filter((r) => !r.sel.includes(","));

// The Mac components the phone page mounts (imports from ../lib in remote/*.svelte) that draw an `.ns-btn`.
const phoneSvelte = readdirSync(`${process.cwd()}/src/remote`)
  .filter((f) => f.endsWith(".svelte"))
  .map((f) => read(`remote/${f}`))
  .join("\n");
const mounted = [...new Set([...phoneSvelte.matchAll(/from "\.\.\/lib\/(\w+)\.svelte"/g)].map((m) => m[1]))];
// (`../lib/x.svelte` may name a `x.svelte.ts` module, not a component: only real components count.)
const withBtn = mounted
  .filter((n) => existsSync(`${process.cwd()}/src/lib/${n}.svelte`))
  .map((n) => ({ n, src: read(`lib/${n}.svelte`) })).filter((c) => /class="ns-btn[ "]/.test(c.src));

describe("1294e: the phone draws the Mac's buttons", () => {
  it("the phone page loads the shared button rules once", () => {
    expect(remote.match(/import "\.\/nsBtnPhone\.css";/g)?.length).toBe(1);
    // The card-scoped copy is gone: one home for the rules.
    expect(read("remote/limitPhone.css")).not.toContain(".ns-btn");
  });
  it("every app.css .ns-btn rule is in the shared file, same selector, same declarations", () => {
    expect(macRules.length).toBeGreaterThanOrEqual(22);
    for (const r of macRules) {
      const m = shared.match(new RegExp(`^${esc(r.sel)} \\{([^}]*)\\}`, "m"));
      expect(m, r.sel).not.toBeNull();
      expect(norm(m![1]), r.sel).toBe(r.body);
    }
  });
  it("every button kind the phone's Mac components use has its rule", () => {
    expect(withBtn.map((c) => c.n)).toEqual(expect.arrayContaining(["LimitCard", "PlanDials", "ReplyMedia", "SheetCard"]));
    const kinds = new Set(withBtn.flatMap((c) => [...c.src.matchAll(/class="ns-btn ([^"{]*)"/g)].flatMap((m) => m[1].split(" "))));
    for (const k of ["accent", "ghost", "small"]) expect(kinds.has(k), k).toBe(true);
    for (const k of ["accent", "ghost", "small", "danger", "drop"].filter((x) => kinds.has(x))) expect(shared, k).toMatch(new RegExp(`\\.ns-btn\\.${k}[ :{]`));
  });
  it("Continue and its kin are rounded on the phone (the Mac's radius token), never the browser's square", () => {
    expect(shared).toMatch(/^:where\(:root:not\(\[data-layout="classic"\]\)\) \.ns-btn \{[^}]*border-radius: var\(--r1\);/m);
  });
});
