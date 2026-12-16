// @vitest-environment happy-dom
// Item 1294d: (1) the L2 limit card on the phone draws the Mac's corner brackets and stroked icons (the phone page has
// no app.css, so its chevron filled into a dot and its brackets had no size); (2) one word on every limit card's button
// — Continue — on the Mac chat, the Mac aside and the phone, as the sent "Continue after the limit" card says.
import { describe, expect, it } from "vitest";
import { limitCard } from "./client";
import { pauseLabel } from "../lib/limit";
import remote from "./Remote.svelte?raw";
import { readFileSync } from "node:fs";
import source from "../lib/transcriptSource.svelte.ts?raw";

// Vite hands a stylesheet to the test as empty; the file itself is what the phone loads.
const phoneCss = readFileSync(`${process.cwd()}/src/remote/limitPhone.css`, "utf8");

describe("1294d (1): the phone card's brackets and icons", () => {
  it("the phone page loads the card's own rules", () => {
    expect(remote).toContain('import "./limitPhone.css";');
  });
  it("icons are stroked, never filled; the four brackets have a size and a corner each", () => {
    expect(phoneCss).toMatch(/\.limit-l2 \.ns-ico \{[^}]*stroke: currentColor;[^}]*fill: none;/);
    expect(phoneCss).toMatch(/\.limit-l2 \.lk-br \{[^}]*width: 14px;[^}]*border: 2px solid var\(--bracket/);
    for (const c of ["tl", "tr", "bl", "br"]) expect(phoneCss).toContain(`.limit-l2 .lk-br.${c} {`);
    expect(phoneCss).toMatch(/\.limit-l2 i\.lk \{\s*position: absolute;/);
    expect(phoneCss).toMatch(/@keyframes lk-tl/);
  });
});

describe("1294d (2): Continue, everywhere", () => {
  const at = 1_800_000_000;
  it("the phone's card", () => {
    expect(limitCard({ chat: "c1", resets_at: at, window: "five_hour" }, at * 1000 - 60_000).button).toMatch(/^Continue at /);
    expect(limitCard({ chat: "c1", resets_at: at, window: "five_hour" }, at * 1000 - 60_000).label).toMatch(/· continues at /);
    expect(limitCard({ chat: "c1", resets_at: at }, at * 1000 + 60_000).button).toBe("Continue");
    expect(limitCard({ chat: "c1", resets_at: null }).button).toBe("Continue");
  });
  it("the Mac chat's card (the aside's already said Continue)", () => {
    expect(source).toContain('button: now ? "Continue" : `Continue at ${resetLabel(p)}`,');
    expect(source).toContain("`will continue at ${");
    expect(pauseLabel({ resetsAtMs: null, window: null })).toBe("paused by the usage limit · continues at later");
  });
  it("the phone's words name the button he sees", () => {
    expect(remote).not.toMatch(/press Resume|Resume is set|Resume now and|will resume at|Resume set for/);
    expect(remote).toContain("scheduled: set ? `will continue at ${clock12(set)}` : null,");
  });
});
