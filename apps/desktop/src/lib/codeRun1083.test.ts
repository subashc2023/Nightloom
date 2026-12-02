// Item 1083: Run and Copy on a shell block live in a docked strip at the block's edge, not floated over the
// code; Run is a real button. The look is measured in WebKit (nightshift-code notes/runner-design/1073-1083-harness
// #scene=code); this pins the rules that keep text from running under the buttons.
import { describe, expect, it } from "vitest";

// vitest empties CSS imports (codeCopy.test.ts): app.css is read from disk.
const fs = (await import(/* @vite-ignore */ "node:" + "fs")) as { readFileSync(u: URL, enc: string): string };
const css = fs.readFileSync(new URL("../app.css", import.meta.url), "utf8");
const rule = (sel: string) => {
  const at = css.indexOf(sel + " {");
  expect(at, sel).toBeGreaterThan(-1);
  return css.slice(at, css.indexOf("}", at));
};

describe("item 1083: the shell block's docked Run and Copy", () => {
  it("the block is a row: the code is its own scrolling well, the buttons follow it in flow", () => {
    expect(rule(".markdown pre:has(> .code-run)")).toContain("display: flex");
    const code = rule(".markdown pre:has(> .code-run) > code");
    expect(code).toContain("min-width: 0");
    expect(code).toContain("mask-image");
    expect(rule(".markdown pre:has(> .code-run) > .code-copy")).toContain("position: static");
    expect(rule(".markdown pre > .code-run")).not.toContain("position: absolute");
  });
  it("Run is a Jarvis button: a play mark, hover, press and focus states", () => {
    expect(rule(".markdown pre > .code-run::before")).toContain("clip-path");
    expect(rule(".markdown pre > .code-run:hover:not(:disabled)")).toContain("var(--accent)");
    expect(rule(".markdown pre > .code-run:active:not(:disabled)")).toContain("scale(");
    expect(rule(".markdown pre > .code-run:focus-visible")).toContain("outline");
  });
});
