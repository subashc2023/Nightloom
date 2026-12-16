// @vitest-environment happy-dom
// Item 1294d: (1) the L2 limit card on the phone draws the Mac's corner brackets and stroked icons (the phone page has
// no app.css, so its chevron filled into a dot and its brackets had no size); (2) one word on every limit card's button
// — Continue — on the Mac chat, the Mac aside and the phone, as the sent "Continue after the limit" card says.
// Full review should-fix 3 (item 980): (2) reads behaviour now — the Mac chat's card from `chatSource()`, the phone's from
// `limitModel.ts` — not the components' text; only (1)'s stylesheet import is markup.
import { describe, expect, it, vi } from "vitest";
import { readFileSync } from "node:fs";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

const { limitCard, clock12 } = await import("./client");
const { pauseLabel } = await import("../lib/limit");
const { phoneAsideLimitModel, phoneChatLimitModel, phoneLimitNote, OLDER_MAC_CONTINUE } = await import("./limitModel");
await import("../lib/asides.svelte"); // first, as the app loads it (its save effect reads `app`)
const { app } = await import("../lib/state.svelte");
const { chatSource } = await import("../lib/transcriptSource.svelte");
const remote = readFileSync(`${process.cwd()}/src/remote/Remote.svelte`, "utf8");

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
    const p = { session: "c-mac", resetsAtMs: Date.now() + 3_600_000, window: "five_hour", text: "limit", subagents: [], agents: [], hitAtMs: Date.now() };
    app.activeSessionId = "c-mac";
    app.busy = false;
    app.limitPause = p;
    app.limitResumeAt = null;
    expect(chatSource().limit?.button).toMatch(/^Continue at /);
    app.limitResumeAt = p.resetsAtMs + 30_000;
    expect(chatSource().limit?.scheduled).toMatch(/^will continue at /);
    app.limitPause = { ...p, resetsAtMs: Date.now() - 60_000 };
    expect(chatSource().limit?.button).toBe("Continue");
    app.limitPause = null;
    expect(pauseLabel({ resetsAtMs: null, window: null })).toBe("paused by the usage limit · continues at later");
  });
  it("the phone's words name the button he sees", () => {
    const at = Date.now() + 3_600_000;
    const w = { chat: "c1", resets_at: Math.floor(at / 1000), window: "five_hour" };
    const chat = phoneChatLimitModel(w, { nowMs: Date.now(), seen: new Map(), setAt: at + 30_000, can: true, go: () => {} });
    expect(chat.button).toMatch(/^Continue at /);
    expect(chat.scheduled).toBe(`will continue at ${clock12(at + 30_000)}`);
    const aside = phoneAsideLimitModel({ chat: "c1", seq: 3, thread: 1, question: "q", answer: "", state: "failed", limit: w }, { nowMs: Date.now(), seen: new Map(), busy: false, online: true, go: () => {} })!;
    expect(aside.button).toMatch(/^Continue at /);
    // The Classic cards' notes and the older-Mac line.
    for (const t of [phoneLimitNote(at, true, "Mac"), phoneLimitNote(null, true, "away server"), OLDER_MAC_CONTINUE]) {
      expect(t).not.toMatch(/Resume|resume at/);
      expect(t).toMatch(/Continue/);
    }
    expect(phoneLimitNote(null, false, "Mac")).toBeNull();
  });
});
