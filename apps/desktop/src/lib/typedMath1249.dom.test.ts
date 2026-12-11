// @vitest-environment happy-dom
/*
 * Item 1249 (his ask 2026-12-10 11:50 PM: test it as he types): the REAL Composer, Format on (his setting), typed one
 * character at a time like a person. While he types: no offer that is half a formula, and once offered the bar does
 * not drop out and come back per key (no flicker). Tab takes it; more typing after an accepted `$…$` joins it (one
 * formula, never split); the caret inside a drawn formula shows its source (by design — his words "thats' not a
 * problem"); ⌘Z undoes the wrap in one step.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
  Object.defineProperty(navigator, "platform", { value: "MacIntel", configurable: true });
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { drafts } = await import("./drafts.svelte");
const { composerFormat } = await import("./composerFormat.svelte");
const { typedMathPrefs } = await import("./typedMathPrefs.svelte");
const { sumAnswers } = await import("./sumPrefs.svelte");
const { EditorView } = await import("@codemirror/view");
const { EditorSelection } = await import("@codemirror/state");
const Composer = (await import("./Composer.svelte")).default;

let mounted: Record<string, unknown>[] = [];
const swallow = (e: PromiseRejectionEvent) => e.preventDefault?.();

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  composerFormat.on = true;
  typedMathPrefs.on = true;
  sumAnswers.on = false;
  app.asides = [];
  app.connecting = true;
  app.activeSessionId = "chat-A";
  app.toasts = [];
  document.body.innerHTML = "";
  window.addEventListener("unhandledrejection", swallow as never);
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  window.removeEventListener("unhandledrejection", swallow as never);
});

async function settle(ms = 0): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, ms));
  }
  flushSync();
}
const cm = () => {
  const dom = document.querySelector(".cm-editor") as HTMLElement | null;
  const view = dom ? EditorView.findFromDOM(dom) : null;
  if (!view) throw new Error("no formatted box on the page");
  return view;
};
const doc = () => cm().state.doc.toString();
const offered = () => [...document.querySelectorAll(".tm-bar .tm-src")].map((e) => e.textContent ?? "");
/** One key: a CodeMirror typing transaction of one character at the caret. */
function key1(ch: string): void {
  const view = cm();
  view.focus();
  const at = view.state.selection.main.head;
  view.dispatch({ changes: { from: at, insert: ch }, selection: { anchor: at + ch.length }, userEvent: "input.type" });
  flushSync();
}
function press(key: string, meta = false): void {
  cm().contentDOM.dispatchEvent(new KeyboardEvent("keydown", { key, code: key === "z" ? "KeyZ" : key, metaKey: meta, bubbles: true, cancelable: true }));
  flushSync();
}
/**
 * Types `s` a key at a time, ~80 ms apart (under the 600 ms pause), with a pause after each `pauseAfter` prefix.
 * Returns what the bar offered after every key, so a test can read the sequence.
 */
async function typeSlowly(s: string, pauseAfter: (prefix: string) => boolean = () => false): Promise<string[][]> {
  const seen: string[][] = [];
  let typed = "";
  for (const ch of s) {
    key1(ch);
    typed += ch;
    await settle(pauseAfter(typed) ? 260 : 27);
    seen.push(offered());
  }
  return seen;
}
/** Bar on, then off, then on again within one run of typing: a flicker. */
function flickers(seen: string[][]): number {
  let n = 0;
  let wasOn = false;
  let offSince = false;
  for (const o of seen) {
    const on = o.length > 0;
    if (on && offSince) n++;
    if (!on && wasOn) offSince = true;
    if (on) offSince = false;
    wasOn = wasOn || on;
  }
  return n;
}
const EDGE_OP = /[+\-*/=<>≤≥≠^_±·×÷√]\s*$|^\s*[+*/=<>≤≥≠^_±·×÷]/;

describe("1249: typed maths in the composer, a key at a time", () => {
  it("his line: `the SE is 1.5 / √n` — never half a formula, no flicker, then Tab, ⌘Z", async () => {
    mounted.push(mount(Composer, { target: document.body, props: {} }));
    await settle();
    // A pause after every space and after the √: the moments a person stops to think.
    const seen = await typeSlowly("the SE is 1.5 / √n", (p) => p.endsWith(" ") || p.endsWith("√"));
    for (const o of seen) for (const src of o) expect(src).not.toMatch(EDGE_OP);
    expect(flickers(seen)).toBe(0);
    await settle(250);
    expect(offered()).toEqual(["1.5 / √n"]);
    press("Tab");
    await settle();
    expect(doc()).toBe("the SE is $\\frac{1.5}{\\sqrt{n}}$");
    expect(document.querySelectorAll(".cm-nmath").length).toBe(1);
    press("z", true);
    await settle();
    expect(doc()).toBe("the SE is 1.5 / √n");
  });

  it("typing on after an accepted formula joins it — one formula, never split", async () => {
    mounted.push(mount(Composer, { target: document.body, props: {} }));
    await settle();
    await typeSlowly("H_a: μ > 4");
    await settle(250);
    expect(offered()).toEqual(["H_a: μ > 4"]);
    press("Tab");
    await settle();
    expect(doc()).toBe("$H_{a} : \\mu > 4$");
    const seen = await typeSlowly(" ≠ μ_B", (p) => p.endsWith(" "));
    for (const o of seen) for (const src of o) expect(src).not.toMatch(EDGE_OP);
    await settle(250);
    expect(offered().length).toBe(1);
    press("Tab");
    await settle();
    // One `$…$`, not `$…$ $…$`.
    expect(doc().match(/\$/g)?.length).toBe(2);
    expect(doc()).toContain("\\ne \\mu_{B}");
  });

  it("the caret inside a drawn formula shows its source; leaving it draws it again", async () => {
    mounted.push(mount(Composer, { target: document.body, props: {} }));
    await settle();
    await typeSlowly("so z = (x̄ - μ) / (σ/√n)");
    await settle(250);
    expect(offered()).toEqual(["z = (x̄ - μ) / (σ/√n)"]);
    press("Tab");
    await settle();
    expect(document.querySelectorAll(".cm-nmath").length).toBe(1);
    const view = cm();
    view.dispatch({ selection: EditorSelection.cursor(doc().indexOf("$") + 2) });
    await settle();
    expect(document.querySelectorAll(".cm-nmath").length).toBe(0);
    view.dispatch({ selection: EditorSelection.cursor(0) });
    await settle();
    expect(document.querySelectorAll(".cm-nmath").length).toBe(1);
  });

  it("`H_a > 4min.` — the unit stays text, offered once he pauses", async () => {
    mounted.push(mount(Composer, { target: document.body, props: {} }));
    await settle();
    const seen = await typeSlowly("H_a > 4min.", (p) => p.endsWith(" "));
    for (const o of seen) for (const src of o) expect(src).not.toMatch(EDGE_OP);
    expect(flickers(seen)).toBe(0);
    // Offered at the first pause, held through `H_a > ` (half a formula), grown at the end: never off in between.
    const first = seen.findIndex((o) => o.length > 0);
    expect(first).toBeGreaterThan(-1);
    for (const o of seen.slice(first)) expect(o.length).toBeGreaterThan(0);
    await settle(250);
    expect(offered()).toEqual(["H_a > 4"]);
  });

  it("Tab while the offer is held mid-formula takes it where it stands, inline", async () => {
    mounted.push(mount(Composer, { target: document.body, props: {} }));
    await settle();
    await typeSlowly("H_a > ", (p) => p.endsWith(" "));
    await settle(250);
    expect(offered()).toEqual(["H_a"]);
    press("Tab");
    await settle();
    expect(doc()).toBe("$H_{a}$ > ");
    await typeSlowly("4");
    await settle(250);
    // Typing on joins it: one formula.
    expect(offered().length).toBe(1);
    press("Tab");
    await settle();
    expect(doc().match(/\$/g)?.length).toBe(2);
  });
});
