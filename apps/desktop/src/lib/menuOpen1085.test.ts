// Item 1085: the right-click menus whose logic lives in a module take their row BEFORE they close the menu — read
// after, the markup's derived row is gone and the pick does nothing (the Notes panel and the asides in a chat's
// row menu did exactly that; their behaviour tests are in menuOpen1085.dom.test.ts).
import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";

describe("item 1085: menus take their row before closing", () => {
  it("the other right-click menus take their row before they close", () => {
    const cwd = (globalThis as unknown as { process: { cwd(): string } }).process.cwd();
    const src = (f: string) => readFileSync(`${cwd}/src/lib/${f}`, "utf8");
    const sidebar = src("sidebar/logic.svelte.ts");
    expect(sidebar).toMatch(/function rowOpen\([^{]*\{\s*const s = rowMenu\?\.s;\s*rowMenu = null;/);
    expect(sidebar).toMatch(/function threadPick<T>\([^{]*\{\s*const g = threadMenu\?\.g;\s*threadMenu = null;/);
    expect(src("sidebarAsides/logic.svelte.ts")).toMatch(/function pick\([^{]*\{\s*const a = menu\?\.a;\s*menu = null;/);
    expect(src("tabStrip/logic.svelte.ts")).toMatch(/function menuAct\([^{]*\{\s*const t = [^;]+;\s*menuFor = null;/);
  });
});
