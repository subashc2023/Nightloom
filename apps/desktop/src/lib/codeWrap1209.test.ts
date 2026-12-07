// Item 1209 (his ask, 2026-12-06: "longer comments (prob like lines too) should jus like be in the next lines"):
// every code block wraps a long line onto the next lines — his sent message, replies, asides (Mac and phone).
// The look is measured in WebKit (nightshift-code notes/runner-design/1209-shots); this pins the rules.
import { describe, expect, it } from "vitest";

// vitest empties CSS imports (codeRun1083.test.ts): the sources are read from disk.
const fs = (await import(/* @vite-ignore */ "node:" + "fs")) as { readFileSync(u: URL, enc: string): string };
const read = (p: string) => fs.readFileSync(new URL(p, import.meta.url), "utf8");
const rule = (src: string, sel: string) => {
  const at = src.indexOf(sel + " {");
  expect(at, sel).toBeGreaterThan(-1);
  return src.slice(at, src.indexOf("}", at));
};
const wraps = (body: string) => {
  expect(body).toContain("white-space: pre-wrap");
  expect(body).toContain("overflow-wrap: anywhere");
};

describe("item 1209: code blocks wrap long lines", () => {
  it("replies, asides, notes and pages on the Mac (app.css .markdown pre)", () => {
    const css = read("../app.css");
    wraps(rule(css, ".markdown pre,\n.markdown pre code"));
    expect(rule(css, "\n.markdown pre")).toContain("text-indent: 2ch each-line hanging");
  });
  it("the shell block's text clears its right-edge fade", () => {
    expect(rule(read("../app.css"), ".markdown pre:has(> .code-run) > code")).toContain("padding: 10px 28px 10px 14px");
  });
  for (const f of ["./UserBubble.svelte", "./UserBubbleClassic.svelte"])
    it(`his sent message's code (${f})`, () => {
      const body = rule(read(f), ".user-code pre");
      wraps(body);
      expect(body).not.toContain("white-space: pre;");
    });
  it("the phone's replies and asides", () => {
    wraps(rule(read("../remote/Remote.svelte"), ".md :global(pre)"));
    expect(rule(read("../remote/Remote.svelte"), ".md :global(.code-body pre)")).not.toContain("overflow-wrap: normal");
    wraps(rule(read("../remote/AsideSheet.svelte"), ".as-md :global(pre)"));
  });
});
