// @vitest-environment happy-dom
/*
 * Items 1170 + 1171 (his report, 2:00–2:30 PM Dec 4, the Mac's lid closed): the whole phone page mounted on a fetch
 * stand-in whose host takes the send and then ends the turn without the message ever reaching the chat's log —
 * what Away did. The page must:
 *  - keep his message: a held row that says it could not be sent, why (the host's words), and Retry (1170);
 *  - tell the host which chat it is showing, so no "finished" push comes for it (1170);
 *  - never scroll the transcript under his finger, while a streamed reply or a pending message would (1171).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";
import { UNSETTLED_KEY } from "./unsettled";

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
  if (/\/transcript$/.test(path)) {
    transcripts += 1;
    // The log never gets his new message: the turn died before writing it.
    return json([
      { event: "user_message", text: "an older question", at: "2026-12-04T21:00:00Z" },
      { event: "assistant_message", model: "claude-haiku", blocks: [{ type: "text", text: "an older answer" }], stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 }, at: "2026-12-04T21:00:05Z" },
    ]);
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
  viewing = [];
  busy = false;
  transcripts = 0;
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

describe("1170: a turn that dies keeps his message", () => {
  it("shows it as not sent, with the host's reason and Retry — never gone", async () => {
    await open();
    await type("what is a cache line?");
    expect(sends).toHaveLength(1);
    expect(localStorage.getItem(UNSETTLED_KEY)).toContain("what is a cache line?");
    // The host says why, then its turn is over (busy false) — and the log never got the message.
    emit("turn-notice", JSON.stringify("Claude Code on Away could not start this turn."));
    busy = false;
    emit("lagged", "{}");
    await until(() => !!q("[data-held-failed]"));
    const row = q("[data-held-failed]")!.closest(".held")!;
    expect(row.textContent).toContain("what is a cache line?");
    expect(row.querySelector(".held-why")!.textContent).toContain("could not start this turn");
    expect([...row.querySelectorAll("button")].some((b) => b.textContent?.includes("Retry"))).toBe(true);
    expect(localStorage.getItem(UNSETTLED_KEY)).toBeNull();
    // Retry sends it again, with a fresh nonce (the first one's answer is cached by the host).
    [...row.querySelectorAll("button")].find((b) => b.textContent?.includes("Retry"))!.click();
    await until(() => sends.length === 2);
    expect(sends).toHaveLength(2);
    expect(JSON.parse(sends[1]!).text).toBe("what is a cache line?");
    expect(JSON.parse(sends[1]!).nonce).not.toBe(JSON.parse(sends[0]!).nonce);
  });

  it("while its turn runs, a re-read of the log does not take it off the screen", async () => {
    await open();
    await type("still on its way");
    emit("lagged", "{}"); // busy still true: re-read mid-turn
    await settle(40);
    expect(document.body.textContent).toContain("still on its way");
    expect(q("[data-held-failed]")).toBeNull();
  });
});

describe("1170: the host is told which chat he is looking at", () => {
  it("on while shown, off when the page hides", async () => {
    await open();
    await until(() => viewing.length > 0);
    expect(viewing[0]).toEqual({ chat: "c1", on: true });
    Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
    await until(() => viewing.some((v) => !v.on));
    expect(viewing.at(-1)).toEqual({ chat: "c1", on: false });
  });
});

describe("1171: the page never scrolls under his finger", () => {
  it("a streamed word near the end scrolls to it — but not while he touches the list", async () => {
    await open();
    const el = q("main.chat")!;
    Object.defineProperty(el, "scrollHeight", { value: 2000, configurable: true });
    Object.defineProperty(el, "clientHeight", { value: 600, configurable: true });
    el.scrollTop = 1350; // near the end
    const to = vi.fn();
    el.scrollTo = to as unknown as typeof el.scrollTo;
    await type("a message");
    // Item 1230: the page pins a chat it just read to its end (pinToEnd: now, a frame, 120/400/900 ms, until his
    // touch). This case placed the list near the end and touched it within ~100 ms of the read, so the touch
    // stopped the pins; under load it took longer, a pin set scrollTop to the very end first, and the last
    // streamed word rightly had nothing to scroll (atEnd). Let the page's own pins finish, then place the list.
    await new Promise((r) => setTimeout(r, 1000));
    el.scrollTop = 1350; // near the end, not at it
    to.mockClear();
    el.dispatchEvent(new Event("touchstart"));
    for (let i = 0; i < 5; i++) emit("turn-event", JSON.stringify({ type: "text_delta", text: "word " }));
    await settle(40);
    expect(to).not.toHaveBeenCalled();
    el.dispatchEvent(new Event("touchend"));
    await new Promise((r) => setTimeout(r, 950)); // past the grace
    emit("turn-event", JSON.stringify({ type: "text_delta", text: "more" }));
    await settle(40);
    expect(to).toHaveBeenCalled();
  });
});
