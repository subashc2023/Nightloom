// @vitest-environment happy-dom
/*
 * Item 1172 task 2 (the 1171 suspect, 1170-1171 report): with the keyboard up after a send, viewport.ts's
 * trackViewport re-applies --vvtop on every visualViewport scroll. Does that move the transcript under his finger?
 * The whole phone page on phone1172's stand-in, with a visual viewport the test pans as iOS does during a drag.
 */
import { afterEach, beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";

let streams: ReadableStreamDefaultController<Uint8Array>[];
const enc = new TextEncoder();
const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });

let token = "";
let run = 0;
let busy = false;
let active = "c1";
let sends: string[] = [];
let reads: string[] = [];
let transcripts = 0;
let gate: Promise<void> = Promise.resolve();

const older = [
  { event: "user_message", text: "an older question", at: "2026-12-04T21:00:00Z" },
  { event: "assistant_message", model: "claude-haiku", blocks: [{ type: "text", text: "an older answer" }], stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 }, at: "2026-12-04T21:00:05Z" },
];

async function stand(url: string, init?: RequestInit): Promise<Response> {
  const path = new URL(url, location.origin).pathname;
  const auth = (init?.headers as Record<string, string> | undefined)?.Authorization;
  if (auth !== `Bearer ${token}`) return new Response("no", { status: 401 });
  if (path === "/api/events") {
    const body = new ReadableStream<Uint8Array>({
      start(c) {
        streams.push(c);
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
  if (path === "/api/state") return json({ project: "p", active_chat: active, busy, connected: true, engine: "claude-code", pending: [], host: "away", features: [] });
  const t = /\/chats\/([^/]+)\/transcript$/.exec(path);
  if (t) {
    transcripts += 1;
    reads.push(t[1]!);
    // Away's copy holds the Mac chat's log and his new message (written before the turn's first event).
    return json(t[1] === "c2" ? [...older, ...sends.map((b) => ({ event: "user_message", text: JSON.parse(b).text, at: "2026-12-04T21:40:00Z" }))] : older);
  }
  if (/\/chats\/c1\/send$/.test(path)) {
    sends.push(String(init?.body ?? ""));
    await gate;
    // What Away answers since 1169: it put the message into its copy of the Mac chat.
    busy = true;
    active = "c2";
    return new Response(JSON.stringify({ status: "sent", chat: "c2" }), { status: 202 });
  }
  if (path === "/api/push/viewing") return new Response(null, { status: 204 });
  if (path === "/api/chats" || /^\/api\/projects\/[^/]+\/chats$/.test(path)) return json([{ id: "c1", label: "ICS 51 test", modified: new Date().toISOString() }]);
  if (path === "/api/projects") return json([]);
  return new Response("no route", { status: 404 });
}

let root: ReturnType<typeof mount> | null = null;
const settle = async (n = 20) => {
  for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};
const until = async (ok: () => boolean, ms = 3000) => {
  const end = performance.now() + ms;
  while (!ok() && performance.now() < end) await new Promise((r) => setTimeout(r, 10));
  flushSync();
};
const q = <T extends Element = HTMLElement>(s: string) => document.querySelector(s) as T | null;

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

beforeEach(() => {
  streams = [];
  sends = [];
  reads = [];
  busy = false;
  active = "c1";
  transcripts = 0;
  gate = Promise.resolve();
  localStorage.clear();
  run += 1;
  token = run.toString(16).padStart(32, "0");
  localStorage.setItem(HOSTS_KEY, JSON.stringify({ away: { base: location.origin, token } }));
  history.replaceState(null, "", "/#chat=c1&host=away");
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
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function open() {
  root = mount(Remote, { target: document.body });
  flushSync();
  await until(() => transcripts >= 1 && !!q("textarea[data-kept]"));
  await settle();
}

/** A visual viewport the test moves: iOS's, with the keyboard up. */
class FakeVV extends EventTarget {
  height = 450;
  offsetTop = 0;
  scale = 1;
  width = 390;
  offsetLeft = 0;
  pageTop = 0;
  pageLeft = 0;
}
let vv: FakeVV;

describe("1171 suspect: trackViewport re-applying --vvtop on every visualViewport scroll", () => {
  it("a pan of the visual viewport with the keyboard up (his drag) moves the page's frame, never the list's scroll", async () => {
    vv = new FakeVV();
    const had = Object.getOwnPropertyDescriptor(window, "visualViewport");
    const hadH = Object.getOwnPropertyDescriptor(window, "innerHeight");
    Object.defineProperty(window, "visualViewport", { value: vv, configurable: true });
    Object.defineProperty(window, "innerHeight", { value: 800, configurable: true });
    onTestFinished(() => {
      if (had) Object.defineProperty(window, "visualViewport", had);
      else delete (window as { visualViewport?: unknown }).visualViewport;
      if (hadH) Object.defineProperty(window, "innerHeight", hadH);
    });
    await open();
    // Item 1230: the page pins a chat it just read to its end (pinToEnd, up to 900 ms after the read). Under load a
    // pin landed after the line below placed the list, and set scrollTop to the end (4000, not 1000) — the page's
    // own open, not the viewport pan this case is about (the same race as phone1170's 1171 case). Let it finish.
    await new Promise((r) => setTimeout(r, 1000));
    const root = document.documentElement;
    expect(root.style.getPropertyValue("--vvh")).toBe("450px");
    expect(root.dataset.kb).toBe("");
    const el = q("main.chat")!;
    Object.defineProperty(el, "scrollHeight", { value: 4000, configurable: true });
    Object.defineProperty(el, "clientHeight", { value: 300, configurable: true });
    el.scrollTop = 1000;
    const to = vi.fn();
    el.scrollTo = to as unknown as typeof el.scrollTo;
    // His drag pans the visual viewport down and back, a scroll event per frame.
    const tops: string[] = [];
    for (const top of [0, 12, 40, 90, 160, 220, 260, 220, 140, 60, 10, 0]) {
      vv.offsetTop = top;
      vv.dispatchEvent(new Event("scroll"));
      tops.push(root.style.getPropertyValue("--vvtop"));
      await settle(2);
    }
    // The frame follows the visible part (by design, 300 A15) ...
    expect(tops).toEqual(["0px", "12px", "40px", "90px", "160px", "220px", "260px", "220px", "140px", "60px", "10px", "0px"]);
    // ... and the transcript's own scroll is never touched by it.
    expect(el.scrollTop).toBe(1000);
    expect(to).not.toHaveBeenCalled();
  });
});
