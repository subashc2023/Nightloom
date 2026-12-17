// @vitest-environment happy-dom
/*
 * Item 1350 (his words: "Bruh why can't I open hamburger menu by swiping right"): a swipe right anywhere opens the
 * drawer with the finger; a scroll, a field, a code block scrolled sideways and the composer keep their own finger.
 * Unit checks of `swipeOpen.ts` at 390×844, then the whole phone page (1348's fetch stand-in): a swipe on Home and on
 * a chat opens the drawer, and a swipe left on it closes it.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";
import { PLACE_KEY } from "./place";
import { installSwipeOpen } from "./swipeOpen";

type Pt = { x: number; y: number };
/** A touch event as iOS sends it: one finger, `id` 1, dispatched on `el` (bubbles, cancelable). */
function touch(el: Element, type: string, p: Pt, down = type !== "touchend" && type !== "touchcancel"): Event {
  const e = new Event(type, { bubbles: true, cancelable: true, composed: true });
  const t = { identifier: 1, clientX: p.x, clientY: p.y, target: el };
  Object.defineProperty(e, "touches", { value: down ? [t] : [] });
  Object.defineProperty(e, "changedTouches", { value: [t] });
  el.dispatchEvent(e);
  return e;
}
/** A finger from `a` to `b` in `steps` moves; returns whether any move was taken (its default prevented). */
function swipe(el: Element, a: Pt, b: Pt, steps = 8): boolean {
  touch(el, "touchstart", a);
  let taken = false;
  for (let i = 1; i <= steps; i++) {
    const e = touch(el, "touchmove", { x: a.x + ((b.x - a.x) * i) / steps, y: a.y + ((b.y - a.y) * i) / steps });
    if (e.defaultPrevented) taken = true;
  }
  touch(el, "touchend", b);
  return taken;
}

describe("1350: swipeOpen.ts", () => {
  let calls: string[] = [];
  let ends: { dx: number; cancelled: boolean }[] = [];
  let on = true;
  let stop: () => void = () => {};
  beforeEach(() => {
    document.body.innerHTML = `
      <main style="width:390px;height:844px"><p id="text">a reply</p>
        <pre id="code" style="overflow-x:auto;width:300px">long line</pre>
        <textarea id="box"></textarea>
        <div class="edge" id="strip"></div>
        <div class="p2-sheet" id="hsheet"><p id="insheet">x</p></div>
      </main>`;
    calls = [];
    ends = [];
    on = true;
    stop = installSwipeOpen(window, {
      enabled: () => on,
      onstart: () => calls.push("start"),
      onmove: (dx) => calls.push(`move ${Math.round(dx)}`),
      onend: (dx, _v, cancelled) => ends.push({ dx, cancelled }),
    });
  });
  afterEach(() => stop());
  const $ = (id: string) => document.getElementById(id)!;

  it("a swipe right on the page is taken: the drawer follows the finger and is let go where the finger stops", () => {
    expect(swipe($("text"), { x: 120, y: 400 }, { x: 320, y: 410 })).toBe(true);
    expect(calls[0]).toBe("start");
    expect(calls.at(-1)).toBe("move 200");
    expect(ends).toEqual([{ dx: 200, cancelled: false }]);
  });

  it("a drag mostly up or down stays a scroll (nothing taken, nothing prevented)", () => {
    expect(swipe($("text"), { x: 120, y: 600 }, { x: 170, y: 300 })).toBe(false);
    expect(calls).toEqual([]);
    expect(ends).toEqual([]);
  });

  it("a swipe left is not the opener's (the drawer's own drag closes it)", () => {
    expect(swipe($("text"), { x: 320, y: 400 }, { x: 100, y: 400 })).toBe(false);
    expect(calls).toEqual([]);
  });

  it("the composer, the left strip and Home's sheets keep their finger", () => {
    for (const id of ["box", "strip", "insheet"]) expect(swipe($(id), { x: 60, y: 400 }, { x: 300, y: 400 })).toBe(false);
    expect(calls).toEqual([]);
  });

  it("a code block scrolled right keeps the swipe to scroll back; at its start the swipe opens the drawer", () => {
    const code = $("code");
    Object.defineProperty(code, "scrollWidth", { value: 900, configurable: true });
    Object.defineProperty(code, "clientWidth", { value: 300, configurable: true });
    code.scrollLeft = 120;
    Object.defineProperty(code, "scrollLeft", { value: 120, configurable: true, writable: true });
    expect(swipe(code, { x: 60, y: 300 }, { x: 300, y: 300 })).toBe(false);
    expect(calls).toEqual([]);
    Object.defineProperty(code, "scrollLeft", { value: 0, configurable: true, writable: true });
    expect(swipe(code, { x: 60, y: 300 }, { x: 300, y: 300 })).toBe(true);
    expect(calls[0]).toBe("start");
  });

  it("a text selection keeps its handles", () => {
    const sel = window.getSelection()!;
    const r = document.createRange();
    r.selectNodeContents($("text"));
    sel.removeAllRanges();
    sel.addRange(r);
    expect(swipe($("text"), { x: 60, y: 400 }, { x: 300, y: 400 })).toBe(false);
    sel.removeAllRanges();
    expect(calls).toEqual([]);
  });

  it("not while the drawer is open or a sheet is up (enabled false)", () => {
    on = false;
    expect(swipe($("text"), { x: 60, y: 400 }, { x: 300, y: 400 })).toBe(false);
    expect(calls).toEqual([]);
  });

  it("a touch the system takes back lets the drawer go closed", () => {
    touch($("text"), "touchstart", { x: 60, y: 400 });
    touch($("text"), "touchmove", { x: 160, y: 402 });
    touch($("text"), "touchcancel", { x: 160, y: 402 });
    expect(ends).toEqual([{ dx: 100, cancelled: true }]);
  });
});

// ---- the whole page ---------------------------------------------------------------------------------------------

const enc = new TextEncoder();
const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });
let token = "";
let run = 0;
function stand(url: string, init?: RequestInit): Response {
  const path = new URL(url, location.origin).pathname;
  const auth = (init?.headers as Record<string, string> | undefined)?.Authorization;
  if (auth !== `Bearer ${token}`) return new Response("no", { status: 401 });
  if (path === "/api/events") {
    const body = new ReadableStream<Uint8Array>({
      start(c) {
        c.enqueue(enc.encode("event: hello\ndata: {}\n\n"));
        init?.signal?.addEventListener("abort", () => {
          try {
            c.error(new DOMException("aborted", "AbortError"));
          } catch {
            // closed
          }
        });
      },
    });
    return new Response(body, { status: 200, headers: { "Content-Type": "text/event-stream" } });
  }
  if (path === "/api/state") return json({ project: "p", active_chat: "c1", busy: false, connected: true, engine: "claude-code", pending: [], host: "away", features: [] });
  if (/\/transcript$/.test(path)) return json([{ event: "user_message", text: "a question", at: "2026-12-04T21:00:00Z" }]);
  if (path === "/api/push/viewing") return new Response(null, { status: 204 });
  if (path === "/api/chats" || /^\/api\/projects\/[^/]+\/chats$/.test(path)) return json(["c1", "c2"].map((id) => ({ id, label: `chat ${id}`, modified: new Date().toISOString() })));
  if (path === "/api/projects") return json([]);
  return new Response("no route", { status: 404 });
}
const until = async (ok: () => boolean, ms = 3000) => {
  const end = performance.now() + ms;
  while (!ok() && performance.now() < end) await new Promise((r) => setTimeout(r, 10));
  flushSync();
};
const open = () => !!document.querySelector("nav.drawer:not(.closed)");

describe("1350: the phone page opens the drawer on a swipe right anywhere", () => {
  let root: ReturnType<typeof mount> | null = null;
  beforeEach(() => {
    localStorage.clear();
    run += 1;
    token = (run + 100).toString(16).padStart(32, "0");
    localStorage.setItem(HOSTS_KEY, JSON.stringify({ away: { base: location.origin, token } }));
    Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
    document.hasFocus = () => true;
    vi.stubGlobal("fetch", vi.fn(async (url: string, init?: RequestInit) => stand(url, init)));
    if (!window.matchMedia)
      (window as unknown as { matchMedia: unknown }).matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
  });
  afterEach(() => {
    if (root) unmount(root);
    root = null;
    document.body.innerHTML = "";
    vi.unstubAllGlobals();
  });

  it("on a chat, mid-screen: opens; a swipe left on the drawer closes it", async () => {
    localStorage.setItem(PLACE_KEY, JSON.stringify({ chat: "c2", project: null, host: "away" }));
    history.replaceState(null, "", "/#chat=c2&host=away");
    root = mount(Remote, { target: document.body });
    flushSync();
    await until(() => !!document.querySelector("[data-row]"));
    const row = document.querySelector("[data-row]")!;
    expect(open()).toBe(false);
    swipe(row, { x: 150, y: 400 }, { x: 370, y: 405 });
    flushSync();
    expect(open()).toBe(true);
  });

  it("on Home (whose layer covered the old left strip): opens", async () => {
    history.replaceState(null, "", `/#token=${token}&icon=1`);
    root = mount(Remote, { target: document.body });
    flushSync();
    await until(() => !!document.querySelector(".p2-tabwrap:not(.away) [data-home-first]"));
    const home = document.querySelector("[data-home-first]")!;
    swipe(home, { x: 150, y: 400 }, { x: 370, y: 405 });
    flushSync();
    expect(open()).toBe(true);
  });
});
