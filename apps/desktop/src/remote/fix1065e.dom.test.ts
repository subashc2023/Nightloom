// @vitest-environment happy-dom
/*
 * Item 1065e (his bugs, 2:08–2:09 PM Dec 1):
 *  - "i click home and have to wait for like 2s": a New chat pick closes its row at once — before the host answers —
 *    and the pick's motion (flight + chip swell) ends within 250 ms.
 *  - "You can't swipe to close away the hamburger menu": a swipe left on the open drawer, or on the dimmed page beside
 *    it, follows the finger and closes it (the whole page mounted on a fetch stand-in).
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import NewChatCard from "./NewChatCard.svelte";
import Remote from "./Remote.svelte";
import type { Rail } from "./client";
import { HOSTS_KEY } from "./hosts";
import { FLY_MS, SWELL_AT, SWELL_MS } from "./screens1065";

window.matchMedia = ((query: string) => ({ matches: query.includes("reduce"), media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof window.matchMedia;

let root: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
});
const settle = async (n = 8) => {
  for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};
const q = <T extends Element = HTMLElement>(s: string) => document.querySelector(s) as T | null;

describe("a New chat pick registers at once (1065e)", () => {
  it("closes the row while the host has not answered yet", async () => {
    const asked: unknown[] = [];
    root = mount(NewChatCard, {
      target: document.body,
      props: {
        projects: [{ id: "p1", name: "Nightloom" }],
        here: "p1",
        hereName: "Nightloom",
        dot: () => "k-dim",
        rail: { model: "opus", effort: "high", plan: false, ask: false } as Rail,
        modelWord: "Opus",
        readout: "",
        tone: "ok",
        runsOn: "the Mac · Claude Code",
        note: "",
        open: null,
        onproject: () => {},
        onprojectsheet: () => {},
        // A host that never answers.
        onpatch: (p: unknown) => {
          asked.push(p);
          return new Promise<boolean>(() => {});
        },
      },
    });
    flushSync();
    q('[data-nc-row="effort"] .nc5-rh')!.click();
    await settle();
    const max = [...document.querySelectorAll<HTMLButtonElement>('[data-nc-row="effort"] .nc5-opt')].find((b) => b.textContent?.includes("max"))!;
    expect(max.disabled).toBe(false);
    max.click();
    await settle();
    expect(asked).toEqual([{ effort: "max" }]);
    expect(q('[data-nc-row="effort"]')!.classList.contains("open")).toBe(false);
  });

  it("ends its motion within 250 ms", () => {
    expect(FLY_MS).toBeLessThanOrEqual(250);
    expect(SWELL_AT + SWELL_MS).toBeLessThanOrEqual(250);
  });
});

function json(v: unknown): Response {
  return new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });
}

let run = 0;
describe("the drawer swipes closed (1065e)", () => {
  const swipe = async (el: Element, x0: number, x1: number, stepMs = 0) => {
    const o = { bubbles: true, cancelable: true, pointerId: 3, pointerType: "touch", isPrimary: true, clientY: 400 };
    el.dispatchEvent(new PointerEvent("pointerdown", { ...o, clientX: x0 }));
    const mid: string[] = [];
    for (let i = 1; i <= 8; i++) {
      el.dispatchEvent(new PointerEvent("pointermove", { ...o, clientX: x0 + ((x1 - x0) * i) / 8 }));
      flushSync();
      if (stepMs) await new Promise((r) => setTimeout(r, stepMs));
      if (i === 4) mid.push(q("nav.drawer")!.style.transform);
    }
    el.dispatchEvent(new PointerEvent("pointerup", { ...o, clientX: x1 }));
    await settle();
    return mid[0];
  };

  async function page() {
    const token = (++run).toString(16).padStart(32, "0");
    localStorage.clear();
    localStorage.setItem(HOSTS_KEY, JSON.stringify({ mac: { base: location.origin, token } }));
    vi.stubGlobal("fetch", vi.fn(async (url: string, init?: RequestInit) => {
      if ((init?.headers as Record<string, string> | undefined)?.Authorization !== `Bearer ${token}`) return new Response("no", { status: 401 });
      const path = new URL(String(url), location.origin).pathname;
      if (path === "/api/events") return new Response(new ReadableStream({ start: (c) => c.enqueue(new TextEncoder().encode("event: hello\ndata: {}\n\n")) }), { status: 200, headers: { "Content-Type": "text/event-stream" } });
      if (path === "/api/state") return json({ project: "p", active_chat: null, busy: false, connected: true, engine: "claude-code", pending: [], host: "mac", features: [] });
      if (path === "/api/projects") return json([]);
      if (path.endsWith("/chats") || path === "/api/chats") return json([]);
      return new Response("no route", { status: 404 });
    }));
    history.replaceState(null, "", "/#home");
    // happy-dom lays nothing out: the drawer is as wide as on a phone (min(86vw, 340px)), so the finger has its travel.
    Object.defineProperty(HTMLElement.prototype, "offsetWidth", { configurable: true, get(this: HTMLElement) { return this.matches("nav.drawer") ? 340 : 0; } });
    root = mount(Remote, { target: document.body });
    const end = performance.now() + 3000;
    while (!q('[data-home-first] [aria-label="Chats and projects"]') && performance.now() < end) await new Promise((r) => setTimeout(r, 10));
    flushSync();
    q('[data-home-first] [aria-label="Chats and projects"]')!.click();
    await settle();
    expect(q("nav.drawer")!.classList.contains("closed")).toBe(false);
  }

  it("on the drawer: follows the finger, then closes", async () => {
    await page();
    const mid = await swipe(q("nav.drawer")!, 250, 30);
    expect(mid).toMatch(/translate3d\(-\d+px/);
    expect(q("nav.drawer")!.classList.contains("closed")).toBe(true);
  });

  it("on the dimmed page beside it: follows the finger, then closes", async () => {
    await page();
    const mid = await swipe(q(".drawer-scrim")!, 370, 120);
    expect(mid).toMatch(/translate3d\(-\d+px/);
    expect(q("nav.drawer")!.classList.contains("closed")).toBe(true);
  });

  it("a short swipe settles it open again", async () => {
    await page();
    await swipe(q("nav.drawer")!, 250, 225, 40); // slow: no flick
    expect(q("nav.drawer")!.classList.contains("closed")).toBe(false);
  });
});
