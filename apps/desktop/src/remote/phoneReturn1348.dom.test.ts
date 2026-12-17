// @vitest-environment happy-dom
/*
 * Item 1348 (his words: "every time I move away from the app n go back it goes back to Home Screen plays a dumbass
 * animation and then glitches its way back into where I was"): the whole phone page on a fetch stand-in (1239's).
 * iOS drops a backgrounded Home Screen app and starts it again at the icon's start_url (a token hash); that start,
 * a reload, and a plain hide/show all land on the chat he left — its draft, its sheet — and never show Home.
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
  localStorage.setItem(PLACE_KEY, JSON.stringify({ chat: "c2", project: null, host: "away" }));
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

describe("1348: a return lands on the chat he left, never Home", () => {
  it("iOS starts the Home Screen app again cold (the icon's token hash): his chat, his draft, no Home", async () => {
    history.replaceState(null, "", `/#token=${token}&icon=1`);
    open();
    await firstFrameIsTheChat();
  });

  it("a reload (the hash names the chat): the same", async () => {
    history.replaceState(null, "", "/#chat=c2&host=away");
    open();
    await firstFrameIsTheChat();
  });

  it("hidden and shown again (app switch, lock): still the chat, no Home, and what was open kept for a cold start", async () => {
    history.replaceState(null, "", "/#chat=c2&host=away");
    open();
    await firstFrameIsTheChat();
    setVisible("hidden");
    const note = JSON.parse(localStorage.getItem(AWAY_RESUME_KEY) ?? "null");
    expect(note?.chat).toBe("c2");
    setVisible("visible");
    await settle();
    expect(homeSeen).toBe(false);
    expect(rowsText()).toContain("c2 question 0");
  });

  it("a cold start puts back what was open (the drawer) from the note kept on hide, nine days on", async () => {
    localStorage.setItem(AWAY_RESUME_KEY, JSON.stringify({ at: Date.now() - 9 * 24 * 60 * 60_000, chat: "c2", scroll: null, drawer: true, sheet: null, projects: null, context: false, notesPid: null, notes: null }));
    history.replaceState(null, "", `/#token=${token}&icon=1`);
    open();
    await firstFrameIsTheChat();
    await until(() => !!q("nav.drawer:not(.closed)"));
    expect(q("nav.drawer:not(.closed)")).not.toBeNull();
    expect(localStorage.getItem(AWAY_RESUME_KEY)).toBeNull();
  });

  it("a true first open (no place kept) still opens on Home (item 763)", async () => {
    localStorage.removeItem(PLACE_KEY);
    history.replaceState(null, "", `/#token=${token}&icon=1`);
    open();
    await until(() => homeShown());
    expect(homeShown()).toBe(true);
  });
});
