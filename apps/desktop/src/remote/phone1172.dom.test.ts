// @vitest-environment happy-dom
/*
 * Item 1172 (patch note from 1169): Away answers a phone send into a Mac chat with {"status":"sent","chat":"<copy id>"}.
 * The whole phone page on a fetch stand-in (as phone1170's): the page must follow the copy so the reply streams live,
 * a draft typed during the send survives, and Back never lands on the pre-copy id.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";
import { DRAFTS_KEY } from "./client";

let streams: ReadableStreamDefaultController<Uint8Array>[];
const enc = new TextEncoder();
const emit = (name: string, data: string) => streams[streams.length - 1]!.enqueue(enc.encode(`event: ${name}\ndata: ${data}\n\n`));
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

function put(text: string) {
  const box = q<HTMLTextAreaElement>("textarea[data-kept]")!;
  box.value = text;
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

const drafts = () => JSON.parse(localStorage.getItem(DRAFTS_KEY) ?? "{}") as Record<string, string>;

describe("1172: a send Away put into its copy of a Mac chat — the page follows the copy", () => {
  it("switches to the copy, streams the reply before the turn ends, keeps a draft typed meanwhile; Back never lands on the pre-copy id", async () => {
    await open();
    expect(location.hash).toContain("chat=c1");
    const depth = history.length;
    let release!: () => void;
    gate = new Promise<void>((r) => (release = r));
    put("what is a cache line?");
    q<HTMLButtonElement>("button.send")!.click();
    await until(() => sends.length === 1);
    // He types the next message while the send is still in flight.
    put("and a half-typed follow");
    expect(drafts()["c1"]).toBe("and a half-typed follow");
    release();
    await until(() => location.hash.includes("chat=c2"));
    await settle();

    // The page is on the copy: its URL, the entry replaced rather than a new one pushed after the pre-copy id.
    expect(location.hash).toContain("chat=c2");
    expect(history.length).toBe(depth);
    // The draft moved with it: still in the box, kept under the copy's key, gone from the old one.
    expect(q<HTMLTextAreaElement>("textarea[data-kept]")!.value).toBe("and a half-typed follow");
    expect(drafts()["c2"]).toBe("and a half-typed follow");
    expect(drafts()["c1"]).toBeUndefined();
    // His message and the chat's rows stay on screen, under the chat's own title.
    expect(document.body.textContent).toContain("what is a cache line?");
    expect(document.body.textContent).toContain("an older answer");
    expect(document.body.textContent).toContain("ICS 51 test");

    // The reply streams in while the turn still runs, not at its end.
    emit("turn-event", JSON.stringify({ type: "text_delta", text: "A cache line is ", chat: "c2" }));
    emit("turn-event", JSON.stringify({ type: "text_delta", text: "64 bytes.", chat: "c2" }));
    await until(() => (document.body.textContent ?? "").includes("A cache line is 64 bytes."));
    // A state read mid-turn (a poll, a reconnect) names the copy as Away's open chat: the live reply stays on screen.
    emit("lagged", "{}");
    await settle(40);
    emit("turn-event", JSON.stringify({ type: "text_delta", text: " Mostly.", chat: "c2" }));
    await settle(40);
    expect(busy).toBe(true);
    expect(document.body.textContent).toContain("A cache line is 64 bytes. Mostly.");

    // Back or Forward to an older entry naming the pre-copy id opens the copy.
    reads = [];
    history.replaceState(null, "", "/#chat=c1&host=away");
    window.dispatchEvent(new PopStateEvent("popstate"));
    await settle(40);
    // (Already on the copy, so nothing is re-read; the pre-copy log is never read, and the screen stays the copy's.)
    expect(reads).not.toContain("c1");
    expect(document.body.textContent).toContain("what is a cache line?");
    expect(document.body.textContent).toContain("A cache line is 64 bytes.");
  });
});
