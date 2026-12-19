// @vitest-environment happy-dom
// Item 1216f (blocker 2694 on the phone; his rule: asides mirror the main chat): an aside's helpers' spend on the
// phone — the open card's line, and a closed thread's under Earlier asides, read from the rows the Mac serves.
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import AsideSheet from "./AsideSheet.svelte";
import { pastAsides, type Aside, type AsideRow, type PastAside } from "./client";

const helpers = [
  { engine: "openrouter", usd: 0.03, input: 900, cached: 0, output: 50 },
  { engine: "gemini", input: 4000, cached: 0, output: 100 },
];

describe("1216f: helper spend in the phone's asides (390x844)", () => {
  let app: ReturnType<typeof mount> | null = null;
  afterEach(() => {
    if (app) unmount(app);
    app = null;
    document.body.innerHTML = "";
  });
  function sheet(aside: Aside | null, past: PastAside[] | null) {
    Object.defineProperty(window, "innerWidth", { value: 390, configurable: true });
    Object.defineProperty(window, "innerHeight", { value: 844, configurable: true });
    const target = document.createElement("div");
    document.body.appendChild(target);
    app = mount(AsideSheet, {
      target,
      props: { chat: "c1", title: "T", available: true, aside, past, problem: null, onask: vi.fn(async () => true), onstop: () => {}, oncopy: () => {}, model: "opus 5.5", ctxLimit: 200_000 },
    });
    flushSync();
    return target;
  }

  it("the open card's answer: its helpers' dollars in the cost, their count after", () => {
    const a: Aside = { chat: "c1", seq: 7, thread: 3, question: "why?", answer: "because", state: "done", figures: { model: "claude-opus-5-5", usage: { input_tokens: 1, output_tokens: 1240 }, added: 0.02, helpers } };
    const t = sheet(a, null);
    expect(t.querySelector("[data-aside-line]")?.textContent).toBe("opus 5.5 · 1,240 out · $0.05 · 2 helpers");
  });

  it("a closed thread under Earlier asides: the same line from its row; no context dial from it", () => {
    // The row as `asideRows` serves a closed thread's turn (lib/remoteHandlers.test.ts pins the Mac's half).
    const row = { thread: null, key: "k9", open: false, name: "Helped", quote: null, seq: null, question: "check it", answer: "checked", error: null, cancelled: false, asking: false, at: new Date(9).toISOString(), model: "claude-opus-5-5", usage: { input_tokens: 10, output_tokens: 1240 }, added: 0.02, helpers } as unknown as AsideRow;
    const past = pastAsides([row]);
    const t = sheet(null, past);
    const lines = [...t.querySelectorAll(".as-past [data-aside-line]")].map((n) => n.textContent);
    expect(lines).toEqual(["opus 5.5 · 1,240 out · $0.05 · 2 helpers"]);
    expect(t.querySelector(".as-dial")).toBeNull();
  });

  it("plan-only helpers: no made-up dollars, the count stands", () => {
    const a: Aside = { chat: "c1", seq: 8, thread: 3, question: "q", answer: "a", state: "done", figures: { model: "gpt-5.5", helpers: [helpers[1]!] } };
    expect(sheet(a, null).querySelector("[data-aside-line]")?.textContent).toBe("gpt-5.5 · 1 helper");
  });
});
