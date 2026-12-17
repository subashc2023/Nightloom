// @vitest-environment happy-dom
/*
 * Item 1352 issue 8 (audit pass 1, 44-context.png): "Context & plan" read "26k / ?" over an empty ring — the window
 * was learnt only once the Context sheet itself had been opened. Opening the dials asks the host's context page for
 * it (serve now names it, `serve_context_page_names_the_window_from_the_last_reply`).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";

let streams: ReadableStreamDefaultController<Uint8Array>[];
const enc = new TextEncoder();
const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });

let token = "";
let run = 0;
let busy = false;
let sends: string[] = [];
let viewing: { chat: string; on: boolean }[] = [];
let transcripts = 0;
let acts: unknown[] = [];
let contexts = 0;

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
  if (path === "/api/state") return json({ project: "p", active_chat: "c1", busy, connected: true, engine: "claude-code", pending: [], host: "away", features: ["context"] });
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
  if (/\/chats\/c1\/context$/.test(path)) {
    contexts += 1;
    return json({ view: { system: [], messages: [], totals: { tokens: 3999, unestimated: 0 }, context_limit: 1_000_000 }, layers: null, pending: null });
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



beforeEach(() => {
  contexts = 0;
  (window as unknown as { happyDOM?: { setViewport(v: { width: number; height: number }): void } }).happyDOM?.setViewport({ width: 390, height: 844 });
});

describe("1352 (8): the dials learn the context window", () => {
  // ~~"opening Context & plan reads the window; the strip then says 'of 1000k'" (before the tap: no " of ")~~
  // (issue 17, 2026-12-17): the window is read when the chat opens, so the strip says it without a tap.
  it("the strip says 'of 1M' from the chat's open, without opening the dials", async () => {
    await open();
    await until(() => contexts > 0);
    await settle();
    expect(contexts).toBe(1);
    expect(q("button.ctx-row")!.textContent).toMatch(/of\s*1M/);
    q<HTMLButtonElement>("button.ctx-row")!.click();
    await settle();
    expect(contexts, "read once per chat").toBe(1);
  });
});

describe("1352 (17): one context figure on every screen", () => {
  it("Itemise's head shows the strip's figure and window, and names the layers' sum", async () => {
    await open();
    await until(() => contexts > 0);
    await settle();
    const strip = q("button.ctx-row .ctx-v")!.textContent!.trim();
    q<HTMLButtonElement>("button.ctx-row")!.click();
    await settle();
    const itemise = [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Itemise");
    expect(itemise).toBeTruthy();
    itemise!.click();
    await until(() => !!q("[data-cx-used]"));
    const head = q("[data-cx-used]")!.textContent!.replace(/\s+/g, " ").trim();
    expect(head.startsWith(strip), `${head} vs ${strip}`).toBe(true);
    expect(head).toContain("of 1M");
    expect(head).not.toContain("1000k");
    expect(q("[data-cx-adds]")!.textContent).toMatch(/3,999 tokens Nightloom adds/);
  });

  it("after a reload the strip has the window at once, before the host answers", async () => {
    localStorage.setItem("nightloom.phone.ctxLimits.v1", JSON.stringify({ c1: 1_000_000 }));
    await open();
    expect(q("button.ctx-row")!.textContent).toMatch(/of\s*1M/);
  });
});
