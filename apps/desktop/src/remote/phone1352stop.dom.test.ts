// @vitest-environment happy-dom
/*
 * Item 1352 issue 3 (audit pass 1, 22-after-stop.png): after Stop the host's notice read "interrupted — killed after
 * the interrupt went unanswered" in a dark toast, and the ⌄ jump button sat on top of its text. Now "Stopped", and
 * the toast is lifted over the jump button while that is up. The page on phone1239's fetch stand-in, 390x844.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";

let streams: ReadableStreamDefaultController<Uint8Array>[];
const enc = new TextEncoder();
const emit = (name: string, data: string) => streams[streams.length - 1]!.enqueue(enc.encode(`event: ${name}\ndata: ${data}\n\n`));
const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });

let token = "";
let run = 0;
let busy = false;
let sends: string[] = [];
let viewing: { chat: string; on: boolean }[] = [];
let transcripts = 0;
let acts: unknown[] = [];

function stand(url: string, init?: RequestInit): Response {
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
  if (path === "/api/state") return json({ project: "p", active_chat: "c1", busy, connected: true, engine: "claude-code", pending: [], host: "away", features: [] });
  const long = /\/chats\/(c[23])\/transcript$/.exec(path);
  if (long) {
    transcripts += 1;
    return json(
      Array.from({ length: 20 }, (_, i) =>
        i % 2 === 0
          ? { event: "user_message", text: `${long[1]} question ${i}`, at: "2026-12-04T21:00:00Z" }
          : { event: "assistant_message", model: "claude-haiku", blocks: [{ type: "text", text: `${long[1]} answer ${i}` }], stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 }, at: "2026-12-04T21:00:05Z" },
      ),
    );
  }
  if (/\/transcript$/.test(path)) {
    transcripts += 1;
    // The log never gets his new message: the turn died before writing it.
    return json([
      { event: "user_message", text: "an older question", at: "2026-12-04T21:00:00Z" },
      { event: "assistant_message", model: "claude-haiku", blocks: [{ type: "text", text: "an older answer" }], stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 }, at: "2026-12-04T21:00:05Z" },
    ]);
  }
  if (/\/chats\/c1\/act$/.test(path)) {
    acts.push(JSON.parse(String(init?.body ?? "{}")));
    return json({ chat: "c1", events: [{ event: "user_message", text: "an older question", at: "2026-12-04T21:00:00Z" }, { event: "rewind", to: 0, at: "2026-12-04T21:01:00Z" }] });
  }
  if (/\/chats\/c1\/send$/.test(path)) {
    sends.push(String(init?.body ?? ""));
    busy = true;
    return new Response(JSON.stringify({ status: "started" }), { status: 202 });
  }
  if (path === "/api/push/viewing") {
    viewing.push(JSON.parse(String(init?.body)));
    return new Response(null, { status: 204 });
  }
  if (path === "/api/chats" || /^\/api\/projects\/[^/]+\/chats$/.test(path)) return json(["c1", "c2", "c3"].map((id) => ({ id, label: `chat ${id}`, modified: new Date().toISOString() })));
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
  viewing = [];
  busy = false;
  transcripts = 0;
  acts = [];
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

async function type(text: string) {
  const box = q<HTMLTextAreaElement>("textarea[data-kept]")!;
  box.value = text;
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  q<HTMLButtonElement>("button.send")!.click();
  await settle();
}


/** Place the list `distance` px above its foot in a view 600 px tall, once the open's own pins are done. */
async function placed(distance: number) {
  const el = q("main.chat")!;
  Object.defineProperty(el, "scrollHeight", { value: 4000, configurable: true });
  Object.defineProperty(el, "clientHeight", { value: 600, configurable: true });
  await new Promise((r) => setTimeout(r, 1000)); // pinToEnd's last pin is at 900 ms
  // Item 1352 (2): by his hand — 313's keep holds only for a place he scrolled to.
  el.dispatchEvent(new Event("touchstart"));
  el.scrollTop = 4000 - 600 - distance;
  el.dispatchEvent(new Event("scroll"));
  el.dispatchEvent(new Event("touchend"));
  await new Promise((r) => setTimeout(r, 950)); // his hands' grace (hand.ts) passes before he types
  const to = vi.fn();
  el.scrollTo = to as unknown as typeof el.scrollTo;
  return { el, to };
}


beforeEach(() => {
  (window as unknown as { happyDOM?: { setViewport(v: { width: number; height: number }): void } }).happyDOM?.setViewport({ width: 390, height: 844 });
});

describe("1352 (3): Stop's notice", () => {
  it("reads Stopped, not the engine's interrupt words", async () => {
    await open();
    emit("turn-notice", JSON.stringify("interrupted — killed after the interrupt went unanswered"));
    await settle();
    const t = q(".toast");
    expect(t?.textContent?.trim()).toBe("Stopped");
  });

  it("other notices come as they are", async () => {
    await open();
    emit("turn-notice", JSON.stringify("the Mac is busy"));
    await settle();
    expect(q(".toast")?.textContent?.trim()).toBe("the Mac is busy");
  });

  it("sits over the jump button while that is up", async () => {
    await open();
    const { el } = await placed(2000);
    el.dispatchEvent(new Event("scroll"));
    emit("turn-event", JSON.stringify({ type: "text_delta", text: "word " }));
    await settle(30);
    emit("turn-notice", JSON.stringify("interrupted — Claude Code ended the turn"));
    await settle();
    expect(q(".toast")?.classList.contains("over-jump")).toBe(true);
  });
});
