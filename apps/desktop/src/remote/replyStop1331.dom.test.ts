// @vitest-environment happy-dom
/*
 * Item 1331, checked on the mounted phone page (item 1353: 980's rule, no reading Remote.svelte's text): a reply that
 * was cut off carries its note under it, in Jarvis and in Classic — the page's two ways of drawing a reply.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";
import { PLACE_KEY } from "./place";
import { LOOK_KEY } from "./look";

const enc = new TextEncoder();
const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });
const at = "2026-12-17T08:00:00Z";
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
  if (/\/chats\/c1\/transcript$/.test(path))
    return json([
      { event: "session_created", id: "c1", at },
      { event: "user_message", text: "write it all", at },
      { event: "assistant_message", model: "claude-opus-5-5", blocks: [{ type: "text", text: "Half a repl" }], stop_reason: "cut off: max_output_tokens", usage: { input_tokens: 10, output_tokens: 5 }, at },
    ]);
  if (path === "/api/push/viewing") return new Response(null, { status: 204 });
  if (path === "/api/chats" || /^\/api\/projects\/[^/]+\/chats$/.test(path)) return json([{ id: "c1", label: "chat c1", modified: new Date().toISOString() }]);
  if (path === "/api/projects") return json([]);
  return new Response("no route", { status: 404 });
}

const until = async (ok: () => boolean, ms = 3000) => {
  const end = performance.now() + ms;
  while (!ok() && performance.now() < end) await new Promise((r) => setTimeout(r, 10));
  flushSync();
};

let root: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  localStorage.clear();
  run += 1;
  token = (run + 200).toString(16).padStart(32, "0");
  localStorage.setItem(HOSTS_KEY, JSON.stringify({ away: { base: location.origin, token } }));
  localStorage.setItem(PLACE_KEY, JSON.stringify({ chat: "c1", project: null, host: "away" }));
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
  vi.unstubAllGlobals();
});

describe("1331: the cut-off note under a phone reply", () => {
  for (const look of ["jarvis", "classic"] as const) {
    it(`is drawn under the reply in ${look}`, async () => {
      if (look === "classic") localStorage.setItem(LOOK_KEY, "classic");
      root = mount(Remote, { target: document.body });
      flushSync();
      await until(() => !!document.querySelector("[data-reply-cut]"));
      const notes = [...document.querySelectorAll("[data-reply-cut]")];
      expect(notes.map((n) => n.textContent)).toEqual(["cut off · max_output_tokens"]);
      expect(notes[0]!.classList.contains("reply-cut")).toBe(true);
      expect(notes[0]!.closest(".turn.reply")).not.toBeNull();
    });
  }
});
