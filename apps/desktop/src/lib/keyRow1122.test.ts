// Item 1122: Settings → a provider page's key row ("API key stored in the keychain",
// Replace…, Remove) drew its three parts on top of each other. Cause: the links sat in
// `<span class="lk">`, and app.css's AskLock rule `.lk { position: absolute;
// pointer-events: none }` matched it too — the links left the flow (over the pill) and
// took no clicks. The same bare rule pulled the message box's link spans (BoxLayer
// `span.lk`) out of the text flow. The rule is now `i.lk` (AskLock's marks are <i>).
import { describe, expect, it } from "vitest";
import settings from "./SettingsModal.svelte?raw";
import askLock from "./AskLock.svelte?raw";
import boxLayer from "./BoxLayer.svelte?raw";

// vitest empties CSS imports (codeCopy.test.ts): app.css is read from disk.
const fs = (await import(/* @vite-ignore */ "node:" + "fs")) as { readFileSync(u: URL, enc: string): string };
const appCss = fs.readFileSync(new URL("../app.css", import.meta.url), "utf8");

describe("1122: the key row lays out side by side", () => {
  it("app.css positions only AskLock's <i> marks absolutely, never any .lk", () => {
    expect(appCss).not.toMatch(/(^|\n)\.lk\s*\{/);
    expect(appCss).toMatch(/(^|\n)i\.lk \{\n {2}position: absolute;\n {2}pointer-events: none;/);
    // every AskLock mark is an <i>, so the narrower rule still covers them all
    const marks = askLock.match(/<\w+ class="lk\b[^"]*"/g) ?? [];
    expect(marks.length).toBeGreaterThan(0);
    for (const m of marks) expect(m.startsWith("<i ")).toBe(true);
  });

  it("the key row's links sit in their own flex group, not a class the AskLock rule matches", () => {
    const at = settings.indexOf('<div class="keyrow">');
    const row = settings.slice(at, settings.indexOf("{#if keyError}", at));
    expect(row).toContain('<span class="key-acts">');
    expect(row).not.toMatch(/class="lk"/);
    expect(settings).toMatch(/\.keyrow \.key-acts \{[^}]*display: flex;[^}]*flex-wrap: wrap;[^}]*margin-left: auto;/);
    // the row itself wraps, so a narrow pane puts the links under the pill
    expect(settings).toMatch(/\.keyrow \{[^}]*display: flex;[^}]*flex-wrap: wrap;/);
  });

  it("the message box's link spans are <span>, which the narrowed rule no longer catches", () => {
    expect(boxLayer).toContain('<span class="lk"');
  });
});
