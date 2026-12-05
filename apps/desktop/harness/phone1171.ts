// Items 1170 + 1171 — see phone1171.html.
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import { mount, flushSync } from "svelte";
import Remote from "../src/remote/Remote.svelte";

const q = new URLSearchParams(location.search);
const STOP = Number(q.get("t") ?? "99999");
// How far above the end his finger holds the list (the page follows the end within 120 px of it).
const UP = Number(q.get("up") ?? "80");
const cap = document.getElementById("cap")!;
const say = (s: string) => (cap.textContent += (cap.textContent ? "\n" : "") + s);
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
// Instant scrolls (a hidden WebKit window runs no smooth scroll), so every scroll the page makes is measurable.
window.matchMedia = ((query: string) => ({ matches: query.includes("reduce"), media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof window.matchMedia;
document.hasFocus = () => true;

const enc = new TextEncoder();
let stream: ReadableStreamDefaultController<Uint8Array> | null = null;
const emit = (name: string, data: string) => stream?.enqueue(enc.encode(`event: ${name}\ndata: ${data}\n\n`));
let busy = false;
const log = Array.from({ length: 24 }, (_, i) => [
  { event: "user_message", text: `Question ${i + 1}: how does a ${["cache", "pipeline", "TLB", "bus"][i % 4]} work here?`, at: "2026-12-04T21:00:00Z" },
  { event: "assistant_message", model: "claude-haiku", blocks: [{ type: "text", text: `Answer ${i + 1}. ` + "It moves data between the levels in fixed-size lines, and a miss costs a trip to the next level. ".repeat(3) }], stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 }, at: "2026-12-04T21:00:05Z" },
]).flat();
const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });
window.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
  const url = new URL(typeof input === "string" ? input : input instanceof URL ? input.href : input.url, location.href);
  const p = url.pathname;
  if (p === "/api/events")
    return new Response(new ReadableStream({ start: (c) => ((stream = c), c.enqueue(enc.encode("event: hello\ndata: {}\n\n"))) }), { status: 200, headers: { "Content-Type": "text/event-stream" } });
  if (p === "/api/state") return json({ project: "p", active_chat: "c1", busy, connected: true, engine: "claude-code", pending: [], host: "away", features: [] });
  if (/\/transcript$/.test(p)) return json(log); // never gets his new message: Away's turn died
  if (/\/send$/.test(p)) {
    busy = true;
    return new Response(JSON.stringify({ status: "started" }), { status: 202 });
  }
  if (p === "/api/push/viewing") return new Response(null, { status: 204 });
  if (p === "/api/chats" || /\/chats$/.test(p)) return json([{ id: "c1", label: "ICS 51 (test)", modified: new Date().toISOString() }]);
  if (p === "/api/projects") return json([]);
  void init;
  return new Response("no route", { status: 404 });
}) as typeof fetch;

localStorage.clear();
localStorage.setItem("nightloom.remote.hosts", JSON.stringify({ away: { base: location.origin, token: "0".repeat(31) + "1" } }));
history.replaceState(null, "", location.pathname + location.search + "#chat=c1&host=away");
mount(Remote, { target: document.getElementById("app")! });

void (async () => {
  const t0 = performance.now();
  const at = () => Math.round(performance.now() - t0);
  for (let i = 0; i < 100 && !document.querySelector("textarea[data-kept]"); i++) await wait(50);
  await wait(800);
  const box = document.querySelector<HTMLTextAreaElement>("textarea[data-kept]")!;
  box.value = "what is a cache line?";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  document.querySelector<HTMLButtonElement>("button.send")!.click();
  await wait(300);
  const el = document.querySelector<HTMLElement>("main.chat")!;
  // His finger goes down and drags the list UP px up from the end; it stays down for 2 s.
  // Every scroll the page itself asks for, counted: scrollTo and scrollTop writes that are not his.
  let asks = 0;
  let his = false;
  const to = el.scrollTo.bind(el);
  el.scrollTo = ((...a: Parameters<HTMLElement["scrollTo"]>) => {
    asks++;
    to(...(a as [ScrollToOptions]));
  }) as typeof el.scrollTo;
  const top = Object.getOwnPropertyDescriptor(Element.prototype, "scrollTop")!;
  Object.defineProperty(el, "scrollTop", {
    configurable: true,
    get: () => top.get!.call(el),
    set: (v: number) => {
      if (!his) asks++;
      top.set!.call(el, v);
    },
  });
  const put = (v: number) => {
    his = true;
    el.scrollTop = v;
    his = false;
  };
  el.dispatchEvent(new Event("touchstart", { bubbles: true }));
  const mine = Math.max(0, el.scrollHeight - el.clientHeight - UP);
  put(mine);
  let jumps = 0;
  let worst = 0;
  const watch = setInterval(() => {
    const d = Math.abs(el.scrollTop - mine);
    if (d > 4) {
      jumps++;
      worst = Math.max(worst, d);
      put(mine); // his finger puts it back — the spasm
    }
  }, 16);
  for (let i = 0; i < 20 && at() < STOP; i++) {
    emit("turn-event", JSON.stringify({ type: "text_delta", text: "word " }));
    if (i % 5 === 0) emit("lagged", "{}");
    await wait(100);
  }
  clearInterval(watch);
  el.dispatchEvent(new Event("touchend", { bubbles: true }));
  say(`finger ${UP}px above the end for 2 s (20 streamed words, 4 re-reads): page asked to scroll ${asks} times; ${jumps} jumps seen, worst ${worst}px`);
  // The turn dies: Away says why, the state reads not busy, and the log never had his message.
  emit("turn-notice", JSON.stringify("Claude Code on Away could not start this turn."));
  busy = false;
  emit("lagged", "{}");
  await wait(1200);
  const kept = [...document.querySelectorAll(".held")].map((h) => h.textContent?.replace(/\s+/g, " ").trim());
  const onScreen = document.querySelector("main.chat")!.textContent!.includes("what is a cache line?");
  say(`after the turn died: his message ${onScreen || kept.some((k) => k?.includes("cache line")) ? "KEPT" : "GONE"}; held rows: ${JSON.stringify(kept)}`);
  el.scrollTop = el.scrollHeight;
})();
