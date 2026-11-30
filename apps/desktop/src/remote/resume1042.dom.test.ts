// @vitest-environment happy-dom
/*
 * Items 1042 + 1043: the phone page catches up by itself.
 *  - 1042: back from an iOS suspend (shown again, a back-forward restore, the network back) with an event stream
 *    that died silently, the page opens a new stream and re-reads the open chat and Recents — no reload;
 *    a stream silent past three heartbeats while shown is dropped and reopened.
 *  - 1043 (Mac host): a turn typed on the Mac in the chat on screen re-reads that chat at its first event even when
 *    the page's last state still named another chat as the Mac's open one.
 *  - 1043 (Away): a `synced` event (the Mac's push landed a file) re-reads the open chat and the lists.
 * The whole page is mounted on a fetch stand-in; /api/events is a stream the test writes to and never ends.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";

type Count = { events: number; transcript: number; chats: number; state: number };
let count: Count;
let activeChat: string;
let streams: ReadableStreamDefaultController<Uint8Array>[];
const enc = new TextEncoder();
const send = (name: string, data: string) => streams[streams.length - 1]!.enqueue(enc.encode(`event: ${name}\ndata: ${data}\n\n`));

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
    return json({ project: "p", active_chat: activeChat, busy: false, connected: true, engine: "claude-code", pending: [], host: "mac", features: [] });
  }
  if (/\/transcript$/.test(path)) {
    count.transcript += 1;
    return json([]);
  }
  if (path === "/api/chats" || /^\/api\/projects\/[^/]+\/chats$/.test(path)) {
    count.chats += 1;
    return json([{ id: "c1", label: "Philosophy chat", modified: new Date().toISOString() }]);
  }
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
const realNow = Date.now.bind(Date);
const later = (ms: number) => vi.spyOn(Date, "now").mockImplementation(() => realNow() + ms);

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

describe("1042: back from a suspend, the page catches up by itself", () => {
  it("shown again with a stream that died silently: a new stream, and the open chat and Recents re-read", async () => {
    await open();
    const was = { ...count };
    later(60_000); // the stream has said nothing for a minute: iOS froze the page with it open
    document.dispatchEvent(new Event("visibilitychange"));
    await until(() => count.events === 2 && count.transcript > was.transcript && count.chats > was.chats);
    expect(count.events).toBe(2);
    expect(count.transcript).toBeGreaterThan(was.transcript);
    expect(count.chats).toBeGreaterThan(was.chats);
    expect(location.hash).toContain("chat=c1"); // the same place — no reload
  });

  it("hidden then shown (the stream let go on hide): a new stream and the chat re-read", async () => {
    await open();
    const was = { ...count };
    Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
    await settle();
    Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
    await until(() => count.events >= 2 && count.transcript > was.transcript);
    expect(count.events).toBeGreaterThanOrEqual(2);
    expect(count.transcript).toBeGreaterThan(was.transcript);
  });

  it("restored from the back-forward cache (pageshow, persisted): the chat and Recents re-read", async () => {
    await open();
    const was = { ...count };
    later(60_000);
    const ev = new Event("pageshow") as Event & { persisted: boolean };
    Object.defineProperty(ev, "persisted", { value: true });
    window.dispatchEvent(ev);
    await until(() => count.events === 2 && count.transcript > was.transcript);
    expect(count.events).toBe(2);
    expect(count.transcript).toBeGreaterThan(was.transcript);
    expect(count.chats).toBeGreaterThan(was.chats);
  });

  it("the network back (online) with a dead stream: a new stream and the chat re-read", async () => {
    await open();
    const was = { ...count };
    later(60_000);
    window.dispatchEvent(new Event("online"));
    await until(() => count.events === 2 && count.transcript > was.transcript);
    expect(count.events).toBe(2);
    expect(count.transcript).toBeGreaterThan(was.transcript);
  });

  it("shown again with a live stream: the chat re-read on the same stream", async () => {
    await open();
    const was = { ...count };
    document.dispatchEvent(new Event("visibilitychange"));
    await until(() => count.transcript > was.transcript);
    expect(count.transcript).toBeGreaterThan(was.transcript);
    expect(count.events).toBe(1);
  });

  it("the stream says it lagged: the chat and Recents re-read", async () => {
    await open();
    const was = { ...count };
    send("lagged", "12");
    await until(() => count.transcript > was.transcript && count.chats > was.chats);
    expect(count.transcript).toBeGreaterThan(was.transcript);
    expect(count.chats).toBeGreaterThan(was.chats);
  });

  it("a stream silent past three heartbeats while shown is dropped and reopened", async () => {
    await open();
    later(60_000);
    await until(() => count.events === 2, 4500); // the 3 s poll sees it
    expect(count.events).toBe(2);
  }, 8000);
});

describe("1043: a message sent on the Mac shows on the phone", () => {
  it("Mac host: a Mac turn in the chat on screen re-reads it at its first event, though the last state named another chat", async () => {
    activeChat = "c0";
    await open();
    const was = { ...count };
    send("turn-event", JSON.stringify({ chat: "c1", type: "text_delta", text: "hi" }));
    await until(() => count.transcript > was.transcript, 1000);
    expect(count.transcript).toBeGreaterThan(was.transcript);
  });

  it("Away: a synced event (the Mac's push landed) re-reads the open chat and the lists", async () => {
    await open();
    const was = { ...count };
    send("synced", JSON.stringify({ path: "projects/p/sessions/c1.jsonl" }));
    await until(() => count.transcript > was.transcript && count.chats > was.chats, 2500);
    expect(count.transcript).toBeGreaterThan(was.transcript);
    expect(count.chats).toBeGreaterThan(was.chats);
  });
});
