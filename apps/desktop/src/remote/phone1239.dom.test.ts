// @vitest-environment happy-dom
/*
 * Item 1239 (his words: "if i sent a msg then it auto scrolled me down to the bottom ... keeps me where i am unless im
 * close neough to the bottom"): the whole phone page on a fetch stand-in (phone1170's), a Send from up the page.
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

describe("1239: a Send keeps his place unless he is near the foot (the Mac's rule, item 313)", () => {
  it("from two screens up, the view stays where he is reading", async () => {
    await open();
    const { el, to } = await placed(1200);
    await type("a question from up the page");
    expect(sends).toHaveLength(1);
    expect(to).not.toHaveBeenCalled();
    expect(el.scrollTop).toBe(4000 - 600 - 1200);
  });

  it("from within one screen of the foot, it lands at the bottom", async () => {
    await open();
    const { el } = await placed(400); // further than the 120 px "near" a reply follows from, inside one screen
    await type("a question near the end");
    expect(sends).toHaveLength(1);
    // At once, as the Mac lands (item 313), and held there while the page settles (its 1206).
    expect(el.scrollTop).toBe(4000);
    el.scrollTop = 3000; // the sent turn grew what sits above the foot
    await new Promise((r) => setTimeout(r, 500));
    expect(el.scrollTop).toBe(4000);
  });

  it("a reply streaming in while he reads up the page does not pull him down", async () => {
    await open();
    const { to } = await placed(1200);
    await type("another");
    for (let i = 0; i < 3; i++) emit("turn-event", JSON.stringify({ type: "text_delta", text: "word " }));
    await settle(40);
    expect(to).not.toHaveBeenCalled();
  });
});

describe("1239: each chat keeps its reading place (the Mac's 065 and 495)", () => {
  // happy-dom lays nothing out: each row is 300 px tall, stacked, under the list's own scroll.
  const ROW = 300;
  const rect = HTMLElement.prototype.getBoundingClientRect;
  beforeEach(() => {
    HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
      const row = this.dataset.row;
      if (row === undefined) return rect.call(this);
      const list = this.closest("main.chat") as HTMLElement | null;
      const top = Number(row) * ROW - (list?.scrollTop ?? 0);
      return { top, bottom: top + ROW, left: 0, right: 0, width: 0, height: ROW, x: 0, y: top, toJSON() {} } as DOMRect;
    };
  });
  afterEach(() => {
    HTMLElement.prototype.getBoundingClientRect = rect;
  });

  const go = async (chat: string) => {
    history.pushState(null, "", `/#chat=${chat}&host=away`);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await until(() => (document.querySelector("main.chat")?.textContent ?? "").includes(`${chat} answer 19`));
    await new Promise((r) => setTimeout(r, 1700)); // the page's own pins and restores settle
  };

  it("switching away and back lands on the row he was reading, not the end", async () => {
    await open();
    const el = q("main.chat")!;
    Object.defineProperty(el, "scrollHeight", { value: 20 * ROW, configurable: true });
    Object.defineProperty(el, "clientHeight", { value: 600, configurable: true });
    await go("c2");
    el.scrollTop = 7 * ROW + 50; // reading row 7, its top 50 px above the view's
    el.dispatchEvent(new Event("scroll"));
    await new Promise((r) => setTimeout(r, 50));
    await go("c3");
    expect(el.scrollTop).toBe(20 * ROW); // a chat never read lands at its end, as ever
    await go("c2");
    expect(el.scrollTop).toBe(7 * ROW + 50);
  });

  it("a chat left at its end opens at its end", async () => {
    await open();
    const el = q("main.chat")!;
    Object.defineProperty(el, "scrollHeight", { value: 20 * ROW, configurable: true });
    Object.defineProperty(el, "clientHeight", { value: 600, configurable: true });
    await go("c2");
    el.scrollTop = 20 * ROW - 600;
    el.dispatchEvent(new Event("scroll"));
    await new Promise((r) => setTimeout(r, 50));
    await go("c3");
    await go("c2");
    expect(el.scrollTop).toBe(20 * ROW);
  });
});

describe("1239: a Rewind on the phone puts his message back in the box (the Mac's 247)", () => {
  it("/rewind drops the last message and its text comes back to change and send again", async () => {
    await open();
    await type("/rewind");
    await until(() => acts.length === 1);
    expect(acts[0]).toMatchObject({ op: "rewind", to: 0 });
    await settle();
    expect(q<HTMLTextAreaElement>("textarea[data-kept]")!.value).toBe("an older question");
  });
});
