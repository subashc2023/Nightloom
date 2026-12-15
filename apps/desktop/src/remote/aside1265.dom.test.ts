// @vitest-environment happy-dom
// Item 1265 (his decision 2026-12-14), the phone: a pinned aside holds the main chat where it branched; the main
// chat's replies since go in only when he ticks "add main chat updates" on the message he sends — shown only when
// there are some, with how many and a rough price, off by default, off again after each send. A new aside opened
// while a main turn ran says where it branched; a thread that lost its place says so.
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import AsideSheet from "./AsideSheet.svelte";
import { foldAside, parseAsideEvent, type Aside } from "./client";
import { MID_TURN_TIP, nextIsPinned, nextUpdates, updatesLabel } from "./asideUpdates";
import type { CacheRatesWire } from "../lib/cachePrice";

const rates: CacheRatesWire = { model: "claude-opus-5-5", read: 0.5, write_1h: 10, write_5m: 6.25, source: "rates", pings: 0 };

describe("1265: what the next question could add", () => {
  it("reads the away server's marks on the thread the next question continues", () => {
    const rows = [
      { question: "a", answer: "b", thread: 1, open: true },
      { question: "c", answer: "d", thread: 2, open: true, next: true, updates: 5, updates_tokens: 4000 },
    ];
    expect(nextUpdates(rows)).toEqual({ count: 5, tokens: 4000 });
    expect(nextIsPinned(rows)).toBe(true);
    // Nothing new, no mark (a Mac host, an older server), or no list: no tick.
    expect(nextUpdates([{ question: "c", answer: "d", next: true, updates: 0, updates_tokens: 0 }])).toBeNull();
    expect(nextUpdates([{ question: "c", answer: "d", thread: 1 }])).toBeNull();
    expect(nextIsPinned([{ question: "c", answer: "d", thread: 1 }])).toBe(false);
    expect(nextUpdates(null)).toBeNull();
  });

  it("labels the tick with the count and the price of writing them", () => {
    expect(updatesLabel({ count: 5, tokens: 4000 }, rates)).toBe("+ main chat updates · 5 replies · ≈ $0.04");
    expect(updatesLabel({ count: 1, tokens: 100 }, null)).toBe("+ main chat updates · 1 reply");
  });

  it("the end's tip lines reach the card", () => {
    const a: Aside = { chat: "c", seq: 2, thread: 1, question: "q", answer: "", state: "asking" };
    const end = parseAsideEvent(JSON.stringify({ kind: "done", seq: 2, answer: "x", mid_turn: true, notice: "re-made" }))!;
    const b = foldAside(a, end);
    expect([b.state, b.midTurn, b.notice]).toEqual(["done", true, "re-made"]);
    const plain = foldAside(a, parseAsideEvent(JSON.stringify({ kind: "done", seq: 2, answer: "x", mid_turn: false, notice: null }))!);
    expect(plain.midTurn).toBeUndefined();
    expect(plain.notice).toBeUndefined();
  });
});

describe("1265: the sheet's tick", () => {
  let app: ReturnType<typeof mount> | null = null;
  afterEach(() => {
    if (app) unmount(app);
    app = null;
    document.body.innerHTML = "";
    localStorage.clear();
  });

  function sheet(aside: Aside | null, updates: string | null, onask = vi.fn(async (_t: string, _u: boolean) => true)) {
    const target = document.createElement("div");
    document.body.append(target);
    app = mount(AsideSheet, { target, props: { chat: "c1", title: "T", available: true, aside, past: null, problem: null, updates, onask, onstop: () => {}, oncopy: () => {} } });
    flushSync();
    return { target, onask };
  }
  const tick = (t: HTMLElement) => t.querySelector<HTMLButtonElement>("[data-aside-updates]");
  async function type(t: HTMLElement, words: string) {
    const box = t.querySelector<HTMLTextAreaElement>(".as-box")!;
    box.value = words;
    box.dispatchEvent(new Event("input"));
    flushSync();
  }
  const askBtn = (t: HTMLElement) => Array.from(t.querySelectorAll<HTMLButtonElement>(".as-btn.accent")).find((b) => b.textContent === "Ask")!;

  it("is hidden when the main chat has nothing new", () => {
    const { target } = sheet(null, null);
    expect(tick(target)).toBeNull();
  });

  it("is off by default, goes with the one message he ticks it on, then is off again", async () => {
    const { target, onask } = sheet(null, "+ main chat updates · 5 replies · ≈ $0.04");
    const t = tick(target)!;
    expect(t.textContent).toBe("+ main chat updates · 5 replies · ≈ $0.04");
    expect(t.getAttribute("aria-checked")).toBe("false");
    await type(target, "plain");
    askBtn(target).click();
    await vi.waitFor(() => expect(onask).toHaveBeenLastCalledWith("plain", false));
    await vi.waitFor(() => expect(target.querySelector<HTMLTextAreaElement>(".as-box")!.value).toBe(""));
    t.click();
    flushSync();
    expect(t.getAttribute("aria-checked")).toBe("true");
    await type(target, "with updates");
    await vi.waitFor(() => expect(askBtn(target).disabled).toBe(false));
    askBtn(target).click();
    await vi.waitFor(() => expect(onask).toHaveBeenLastCalledWith("with updates", true));
    await vi.waitFor(() => expect(tick(target)!.getAttribute("aria-checked")).toBe("false"));
  });

  it("is hidden while the aside answers; the tips show under the answer; no wait line for the chat's turn", () => {
    const { target } = sheet({ chat: "c1", seq: 3, thread: 1, question: "q", answer: "a", state: "asking" }, "+ main chat updates · 2 replies");
    expect(tick(target)).toBeNull();
    expect(target.textContent).not.toMatch(/chat's turn/);
    unmount(app!);
    app = null;
    document.body.innerHTML = "";
    const { target: t2 } = sheet({ chat: "c1", seq: 3, thread: 1, question: "q", answer: "a", state: "done", midTurn: true, notice: "This aside's saved session was not found" }, null);
    expect(t2.querySelector("[data-aside-tip='mid-turn']")!.textContent).toBe(MID_TURN_TIP);
    expect(t2.querySelector("[data-aside-tip='notice']")!.textContent).toContain("saved session was not found");
  });
});
