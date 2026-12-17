// @vitest-environment happy-dom
/*
 * Item 1352 issue 11 (audit pass 1, 51-reload-*.png): outside a chat a reload dropped the open drawer, sheet, Notes
 * or Projects page — 1348's kept note was taken only when the kept place was a chat. Home's comes back too (his rule:
 * every view keeps its state; iOS restarts the Home Screen app the same way). 1348's harness, 390x844.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";
import { PLACE_KEY } from "./place";
import { DRAFTS_KEY } from "./client";
import { AWAY_RESUME_KEY } from "./schemeReload";

const enc = new TextEncoder();
const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });
let token = "";
let run = 0;
let transcripts: string[] = [];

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
  const t = /\/chats\/(c\d)\/transcript$/.exec(path);
  if (t) {
    transcripts.push(t[1]!);
    return json(
      Array.from({ length: 20 }, (_, i) =>
        i % 2 === 0
          ? { event: "user_message", text: `${t[1]} question ${i}`, at: "2026-12-04T21:00:00Z" }
          : { event: "assistant_message", model: "claude-haiku", blocks: [{ type: "text", text: `${t[1]} answer ${i}` }], stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 }, at: "2026-12-04T21:00:05Z" },
      ),
    );
  }
  if (path === "/api/push/viewing") return new Response(null, { status: 204 });
  if (path === "/api/chats" || /^\/api\/projects\/[^/]+\/chats$/.test(path)) return json(["c1", "c2", "c3"].map((id) => ({ id, label: `chat ${id}`, modified: new Date().toISOString() })));
  if (path === "/api/projects") return json([]);
  return new Response("no route", { status: 404 });
}

let root: ReturnType<typeof mount> | null = null;
let homeSeen = false;
let watch: MutationObserver | null = null;
const homeShown = () => !!document.querySelector(".p2-tabwrap:not(.away)");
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
const rowsText = () => [...document.querySelectorAll("[data-row]")].map((e) => e.textContent ?? "").join(" ");

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

function setVisible(v: "visible" | "hidden") {
  Object.defineProperty(document, "visibilityState", { value: v, configurable: true });
  document.dispatchEvent(new Event("visibilitychange"));
}

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  transcripts = [];
  homeSeen = false;
  run += 1;
  token = run.toString(16).padStart(32, "0");
  localStorage.setItem(HOSTS_KEY, JSON.stringify({ away: { base: location.origin, token } }));
  // He was in c2, with words half-typed.
  // Item 1352 (11): he was on Home.
  localStorage.setItem(PLACE_KEY, JSON.stringify({ chat: null, project: null, host: null, home: true }));
  localStorage.setItem(DRAFTS_KEY, JSON.stringify({ c2: "half a thought" }));
  Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
  document.hasFocus = () => true;
  vi.stubGlobal("fetch", vi.fn(async (url: string, init?: RequestInit) => stand(url, init)));
  if (!window.matchMedia)
    (window as unknown as { matchMedia: unknown }).matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
});
afterEach(() => {
  watch?.disconnect();
  watch = null;
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** Mount, and record whether Home ever shows from the first frame on. */
function open() {
  watch = new MutationObserver(() => {
    if (homeShown()) homeSeen = true;
  });
  watch.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["class"] });
  root = mount(Remote, { target: document.body });
  flushSync();
  if (homeShown()) homeSeen = true;
}

async function firstFrameIsTheChat() {
  // The first frame: his chat's composer with his draft, no Home.
  expect(homeShown()).toBe(false);
  expect(q<HTMLTextAreaElement>("textarea[data-kept]")?.value).toBe("half a thought");
  await until(() => rowsText().includes("c2 question 0"));
  await settle();
  expect(rowsText()).toContain("c2 answer 19");
  expect(transcripts).not.toContain("c1");
  expect(homeSeen).toBe(false);
  expect(homeShown()).toBe(false);
}


const note = (over: Record<string, unknown>) =>
  localStorage.setItem(AWAY_RESUME_KEY, JSON.stringify({ at: Date.now() - 60_000, chat: null, scroll: null, drawer: false, sheet: null, projects: null, context: false, notesPid: null, notes: null, ...over }));

describe("1352 (11): Home's open parts come back after a restart", () => {
  beforeEach(() => {
    (window as unknown as { happyDOM?: { setViewport(v: { width: number; height: number }): void } }).happyDOM?.setViewport({ width: 390, height: 844 });
    history.replaceState(null, "", `/#token=${token}&icon=1`);
  });

  it("the drawer", async () => {
    note({ drawer: true });
    open();
    await until(() => homeShown());
    await until(() => !!q("nav.drawer:not(.closed)"));
    expect(q("nav.drawer:not(.closed)")).not.toBeNull();
    expect(localStorage.getItem(AWAY_RESUME_KEY)).toBeNull();
  });

  it("the Projects page", async () => {
    note({ projects: { page: null } });
    open();
    await until(() => homeShown());
    await until(() => !!q(".p2-pagefx"));
    expect(q(".p2-pagefx")).not.toBeNull();
  });

  it("nothing kept: bare Home, as before", async () => {
    open();
    await until(() => homeShown());
    await settle();
    expect(q("nav.drawer:not(.closed)")).toBeNull();
    expect(q(".p2-pagefx")).toBeNull();
  });
});
