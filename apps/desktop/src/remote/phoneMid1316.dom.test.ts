// @vitest-environment happy-dom
/*
 * Item 1316: the whole phone page (1311's stand-in, its log and state set per test).
 * (1) a read of the log that lands mid-turn draws his mid-turn message (and the turn's finished rounds) once, not twice;
 * (2) a waiting bubble sent in one chat does not come back stale after he switched chats and the turn ended;
 * (3) a message the Stop held stays drawn, held, as the Mac keeps it queued.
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
let active = "c1";
let cancels = 0;
const OLD = [
  { event: "user_message", text: "an older question", at: "2026-12-04T21:00:00Z" },
  { event: "assistant_message", model: "claude-haiku", blocks: [{ type: "text", text: "an older answer" }], stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 }, at: "2026-12-04T21:00:05Z" },
];
let log: unknown[] = OLD;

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
  if (path === "/api/state") return json({ project: "p", active_chat: active, busy, connected: true, engine: "claude-code", pending: [], host: "away", features: [] });
  if (/\/chats\/c1\/cancel$/.test(path)) {
    cancels += 1;
    return new Response(null, { status: 204 });
  }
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
    return json(log);
  }
  if (/\/chats\/c1\/act$/.test(path)) {
    acts.push(JSON.parse(String(init?.body ?? "{}")));
    return json({ chat: "c1", events: [{ event: "user_message", text: "an older question", at: "2026-12-04T21:00:00Z" }, { event: "rewind", to: 0, at: "2026-12-04T21:01:00Z" }] });
  }
  if (/\/chats\/c1\/send$/.test(path)) {
    sends.push(String(init?.body ?? ""));
    busy = true;
    return new Response(JSON.stringify({ status: "queued" }), { status: 202 });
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
  log = OLD;
  active = "c1";
  cancels = 0;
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


const TEXT = "and also check the labels once it finishes";
const now = () => new Date().toISOString();
const asst = (text: string) => ({ event: "assistant_message", model: "claude-haiku", blocks: [{ type: "text", text }], stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 }, at: now() });
/** His messages with these words drawn in the chat (log rows and joined bubbles), waiting ones apart — not a send
 *  flight's moving copy. */
const drawn = (t: string) => [...document.querySelectorAll("main.chat .turn.user")].filter((e) => !e.hasAttribute("data-mid-wait") && (e.textContent ?? "").includes(t)).length;
const texts = (t: string) => [...document.querySelectorAll("main.chat .md")].filter((e) => (e.textContent ?? "").includes(t)).length;
const go = async (chat: string) => {
  history.pushState(null, "", `/#chat=${chat}&host=away`);
  window.dispatchEvent(new PopStateEvent("popstate"));
  await until(() => (document.querySelector("main.chat")?.textContent ?? "").includes(chat === "c1" ? "an older answer" : `${chat} answer 19`));
  await settle(40);
};

/** His queued message, taken by the turn between two words. */
async function takenMidReply() {
  await open();
  await type(TEXT);
  await until(() => !!q("[data-mid-wait]"));
  emit("turn-event", JSON.stringify({ type: "agent_init" }));
  emit("turn-event", JSON.stringify({ type: "text_delta", text: "Looking. " }));
  emit("turn-event", JSON.stringify({ type: "tool_call", id: "t1", name: "Bash", input: { command: "ls" } }));
  emit("turn-event", JSON.stringify({ type: "tool_result", tool_use_id: "t1", name: "Bash", content: "ok", is_error: false }));
  emit("turn-event", JSON.stringify({ type: "message_delivered", id: "q1", text: TEXT, after: "after Bash" }));
  emit("turn-event", JSON.stringify({ type: "text_delta", text: "Done." }));
  await settle(40);
  expect(q("[data-mid-wait]")).toBeNull();
  expect(drawn(TEXT)).toBe(1);
  // The recorder wrote the finished round and his message as they came (agent/record.rs).
  log = [
    ...OLD,
    { event: "assistant_message", model: "claude-haiku", blocks: [{ type: "text", text: "Looking. " }, { type: "tool_use", id: "t1", name: "Bash", input: { command: "ls" } }], stop_reason: "tool_use", usage: { input_tokens: 1, output_tokens: 1 }, at: now() },
    { event: "tool_result", tool_use_id: "t1", name: "Bash", content: "ok", is_error: false, at: now() },
    { event: "user_message", text: TEXT, at: now() },
  ];
}

describe("1316 (1): a read of the log that lands mid-turn", () => {
  it("Away's synced refresh draws his mid-turn message and the finished round once", async () => {
    await takenMidReply();
    const before = transcripts;
    emit("synced", "{}");
    await until(() => transcripts > before);
    await settle(40);
    expect(drawn(TEXT)).toBe(1);
    expect(texts("Looking.")).toBe(1);
    // Still in the live reply, where the model read it.
    expect(q(".turn.reply.live [data-joined]")).not.toBeNull();
  });

  it("switching away and back mid-turn draws it once", async () => {
    await takenMidReply();
    await go("c2");
    await go("c1");
    expect(drawn(TEXT)).toBe(1);
    expect(texts("Looking.")).toBe(1);
  });

  it("a reconnect (a gap in the stream) still draws his message once, and loses nothing", async () => {
    await takenMidReply();
    const before = transcripts;
    emit("hello", "{}");
    await until(() => transcripts > before);
    await settle(40);
    expect(drawn(TEXT)).toBe(1);
    // After a gap the log's round stays drawn (never a hole); the live reply's words too.
    expect(texts("Looking.")).toBeGreaterThanOrEqual(1);
    expect(texts("Done.")).toBe(1);
  });

  it("the turn's end read takes over: his message once, from the log", async () => {
    await takenMidReply();
    log = [...(log as unknown[]), asst("Done.")];
    busy = false;
    emit("hello", "{}");
    await until(() => !q(".turn.reply.live"));
    await settle(40);
    expect(drawn(TEXT)).toBe(1);
  });
});

describe("1316 (2): a waiting bubble after switching chats", () => {
  it("one the turn took while he was in another chat does not come back stale", async () => {
    await open();
    await type(TEXT);
    await until(() => !!q("[data-mid-wait]"));
    emit("turn-event", JSON.stringify({ type: "text_delta", text: "Looking. " }));
    await settle(20);
    await go("c2");
    emit("turn-event", JSON.stringify({ type: "message_delivered", id: "q1", text: TEXT, after: "after its step" }));
    emit("turn-event", JSON.stringify({ type: "text_delta", text: "Done." }));
    await settle(20);
    // The turn ends; the Mac's active chat is another by then. The log (as the stand has it) lacks his message.
    active = "c3";
    busy = false;
    emit("hello", "{}");
    await settle(60);
    await go("c1");
    expect(q("[data-mid-wait]")).toBeNull();
  });
});

describe("1316 (3): a message the Stop held", () => {
  it("stays drawn, held, as the Mac keeps it queued — and leaves when the log holds it", async () => {
    await open();
    await type(TEXT);
    await until(() => !!q("[data-mid-wait]"));
    emit("turn-event", JSON.stringify({ type: "text_delta", text: "Looking. " }));
    await settle(20);
    q<HTMLButtonElement>("button.send.stop")!.click();
    await until(() => cancels > 0);
    busy = false;
    log = [...OLD, asst("Looking. ")];
    emit("hello", "{}");
    await until(() => !q(".turn.reply.live"));
    await settle(40);
    const held = q("[data-mid-wait]");
    expect(held).not.toBeNull();
    expect(held!.hasAttribute("data-mid-held")).toBe(true);
    expect(held!.querySelector(".stamp")!.textContent).toBe("queued · held — you stopped the turn");
    // Send now on the Mac: it goes as the next message; the log holds it, and the held bubble leaves.
    log = [...OLD, asst("Looking. "), { event: "user_message", text: TEXT, at: now() }];
    busy = true;
    emit("turn-event", JSON.stringify({ type: "agent_init" }));
    await until(() => !q("[data-mid-wait]"));
    expect(q("[data-mid-wait]")).toBeNull();
    expect(drawn(TEXT)).toBe(1);
  });
});
