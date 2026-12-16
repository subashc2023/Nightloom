// Item 1073: the permission card, redesigned in Jarvis — short answers ("Not now — carry on" was his example of what
// not to do) and a look told from the question card at a glance (a gate: rail, PERMISSION tag, no glow or dots).
// Measured in WebKit: nightshift-code notes/runner-design/1073-1083-harness #scene=cards|kinds|aside.
import { describe, expect, it } from "vitest";
import prompt from "./ApprovalPrompt.svelte?raw";
import playwright from "./PlaywrightCard.svelte?raw";
import drive from "./DriveCard.svelte?raw";
import phone from "../remote/Remote.svelte?raw";
import homeFirst from "../remote/HomeFirst.svelte?raw";
import { PLAYWRIGHT_BUTTONS } from "./playwright";

const SENTENCES = ["Not now — carry on", "Allow for this chat", "Allow always", "Allow, and let this chat see", "…let the project see it"];
const labels = (src: string) => [...src.matchAll(/<button[^>]*>([^<{]+)<\/button>/g)].map((m) => m[1].trim());

describe("item 1073: the permission card's answers are one or two words", () => {
  it("no answer on any permission card, Mac or phone, is a sentence", () => {
    for (const src of [prompt, playwright, drive, phone, homeFirst]) for (const s of SENTENCES) expect(labels(src).join("|")).not.toContain(s);
    expect(PLAYWRIGHT_BUTTONS.map((b) => b.label)).toEqual(["Allow once", "Always", "Deny"]);
  });
  it("the Mac's card: Allow · Always · Deny · Later, and the folder grants short", () => {
    for (const w of [">Always</button", ">Deny</button>", ">Later</button>", ">Allow + keep access</button", ">Allow + whole project</button"]) expect(prompt).toContain(w);
  });
  it("Later's meaning rides on its hover, the same on every card", () => {
    // 1323b/1323c: the Playwright card names the chat's engine (`${who}`); on a Claude chat it reads as the prompt's.
    const tip = (src: string) =>
      (src.match(/const LATER_TIP = "([^"]+)";/)?.[1] ?? src.match(/const LATER_TIP = \$derived\(`([^`]+)`\);/)?.[1])?.replace("${who}", "Claude");
    expect(tip(prompt)).toMatch(/^Later: Claude does the rest of the task without this/);
    expect(tip(playwright)).toBe(tip(prompt));
  });
});

describe("item 1073: the permission card looks unlike the question card", () => {
  it("Mac: the gate class, the lock-tag band, the rail, no glow", () => {
    expect(prompt).toContain('class="ask gate"');
    expect(prompt).toContain('<span class="kick"><Icon name="lock"');
    const gate = prompt.slice(prompt.indexOf("  .ask.gate {"), prompt.indexOf("}", prompt.indexOf("  .ask.gate {")));
    expect(gate).toContain("border-left: 3px solid var(--accent)");
    expect(gate).not.toContain("glow");
    expect(gate).not.toContain("chat-dots");
  });
  it("phone: the same rail and tag on a call or Playwright card, never on a question", () => {
    expect(phone).toContain('class:gate={kind === "call" || kind === "playwright"}');
    expect(phone).toMatch(/\.card\.gate > \.card-head::before \{\s*content: "Permission";/);
  });
});
