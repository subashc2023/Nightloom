// @vitest-environment happy-dom
// Item 1160: the phone's question card Send sends the answer as words — "/x" is an answer, never an app command —
// and the box's own photos and documents do not ride it. The whole page mounted on a fetch stand-in (as 1042 does).
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";

type Count = { events: number; transcript: number; chats: number; state: number };
let count: Count;
let activeChat: string;
let streams: ReadableStreamDefaultController<Uint8Array>[];
const enc = new TextEncoder();

function json(v: unknown): Response {
  return new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });
}

/** Each test's own token: a page left from an earlier test (its loops outlive unmount) is refused, so it stops and
 *  counts nothing here. */
let token = "";
let run = 0;

function stand(url: string, init?: RequestInit): Response {
  const path = new URL(url, location.origin).pathname;
  const auth = (init?.headers as Record<string, string> | undefined)?.Authorization;
  if (auth !== `Bearer ${token}`) return new Response("the token is missing or wrong", { status: 401 });
  if (path === "/api/events") {
    count.events += 1;
    const body = new ReadableStream<Uint8Array>({
      start(c) {
        streams.push(c);
        c.enqueue(enc.encode("event: hello\ndata: {}\n\n"));
        init?.signal?.addEventListener("abort", () => {
          try {
            c.error(new DOMException("aborted", "AbortError"));
          } catch {
            // already closed
          }
        });
      },
    });
    return new Response(body, { status: 200, headers: { "Content-Type": "text/event-stream" } });
  }
  if (path === "/api/state") {
    count.state += 1;
    return json({ project: "p", active_chat: activeChat, busy: false, connected: true, engine: "claude-code", pending: [], host: "mac", features: ["send_project", "images", "documents"] });
  }
  if (/\/transcript$/.test(path)) {
    count.transcript += 1;
    return json(TRANSCRIPT);
  }
  if (/\/send$/.test(path) || /\/messages$/.test(path)) {
    posted.push({ path, body: String(init?.body ?? "") });
    return json({ status: "started" });
  }
  if (path === "/api/chats" || /^\/api\/projects\/[^/]+\/chats$/.test(path)) {
    count.chats += 1;
    return json([{ id: "c1", label: "Philosophy chat", modified: new Date().toISOString() }]);
  }
  if (path === "/api/projects") return json([]);
  return new Response("no route", { status: 404 });
}

let root: ReturnType<typeof mount> | null = null;
const until = async (ok: () => boolean, ms = 3000) => {
  const end = performance.now() + ms;
  while (!ok() && performance.now() < end) await new Promise((r) => setTimeout(r, 10));
  flushSync();
};

/** Mounted, connected, and quiet: no read for 300 ms, so what follows is the test's. */
async function open() {
  root = mount(Remote, { target: document.body });
  flushSync();
  await until(() => count.events === 1 && count.transcript >= 1);
  let last = JSON.stringify(count);
  for (let quiet = 0; quiet < 30; ) {
    await new Promise((r) => setTimeout(r, 10));
    const now = JSON.stringify(count);
    quiet = now === last ? quiet + 1 : 0;
    last = now;
  }
  flushSync();
}

// happy-dom rejects a cancelled animation's `finished`, which nobody reads when unmount cuts a transition short.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

beforeEach(() => {
  count = { events: 0, transcript: 0, chats: 0, state: 0 };
  activeChat = "c1";
  streams = [];
  localStorage.clear();
  run += 1;
  token = run.toString(16).padStart(32, "0");
  localStorage.setItem(HOSTS_KEY, JSON.stringify({ mac: { base: location.origin, token } }));
  history.replaceState(null, "", "/#chat=c1&project=p&host=mac");
  Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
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


const TRANSCRIPT = [
  { event: "user_message", text: "hi", at: "2026-12-04T08:00:00Z" },
  { event: "assistant_message", blocks: [{ type: "text", text: "Which?\n\n<ask>\nWhich way?\n- /new\n- Plain\n</ask>" }], at: "2026-12-04T08:00:01Z" },
];
let posted: { path: string; body: string }[] = [];

describe("1160: the phone's answer", () => {
  it('an answer that starts with "/" goes to Claude as words, not run as an app command', async () => {
    posted = [];
    await open();
    document.querySelectorAll<HTMLElement>(".aq-opt")[0]!.click();
    flushSync();
    document.querySelector<HTMLElement>(".ta-send")!.click();
    await until(() => posted.length > 0, 1000);
    expect(posted).toHaveLength(1);
    expect(posted[0]!.path).toMatch(/\/send$/);
    const body = JSON.parse(posted[0]!.body) as { text?: string; images?: unknown[]; documents?: unknown[] };
    expect(body.text).toContain("/new");
    expect(body.documents ?? []).toEqual([]);
    expect(body.images ?? []).toEqual([]);
  });
});
