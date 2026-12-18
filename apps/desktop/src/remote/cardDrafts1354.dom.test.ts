// @vitest-environment happy-dom
/*
 * Item 1354 (his words: "Bro it jus deleted my comment … the second the ai finished its response my shit wsa gone"),
 * the phone's side of the class: the question card's half-typed words — an option's comment (item 712), the Other
 * answer, the card's note — and its pick come back after a reload or relaunch, as the composer's draft does. The
 * whole page on a fetch stand-in (1160's), mounted, typed into, unmounted, mounted again.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";
import { CARD_DRAFTS_KEY, loadCardDrafts, saveCardDrafts } from "./cardDrafts";

const enc = new TextEncoder();
const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });
let token = "";
let run = 0;
let approved: string[] = [];
const ASK = {
  id: "req-1354",
  name: "AskUserQuestion",
  chat: "c1",
  input: { questions: [{ question: "Kill the runtime on an error?", header: "Runtime", multiSelect: false, options: [{ label: "Auto kill", description: "stop billing" }, { label: "Keep it", description: "debug first" }] }] },
};
let pending: unknown[] = [];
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
  if (path === "/api/state") return json({ project: "p", active_chat: "c1", busy: true, connected: true, engine: "claude-code", pending, host: "mac", features: ["send_project", "act"] });
  if (/\/transcript$/.test(path)) return json([{ event: "user_message", text: "run the FP8 cells", at: "2026-12-18T22:40:00Z" }]);
  if (/\/approve$/.test(path) || /\/approvals?/.test(path)) {
    approved.push(String(init?.body ?? ""));
    pending = [];
    return json({ ok: true });
  }
  if (path === "/api/push/viewing") return new Response(null, { status: 204 });
  if (path === "/api/chats" || /^\/api\/projects\/[^/]+\/chats$/.test(path)) return json([{ id: "c1", label: "Colab chat", modified: new Date().toISOString() }]);
  if (path === "/api/projects") return json([]);
  return new Response("no route", { status: 404 });
}
const until = async (ok: () => boolean, ms = 3000) => {
  const end = performance.now() + ms;
  while (!ok() && performance.now() < end) await new Promise((r) => setTimeout(r, 10));
  flushSync();
};
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};
function type(el: HTMLInputElement | HTMLTextAreaElement, v: string): void {
  el.value = v;
  el.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}
const NOTE_SEL = 'input[placeholder="A note (goes as your next message)"]';
let root: ReturnType<typeof mount> | null = null;
async function page(): Promise<void> {
  root = mount(Remote, { target: document.body });
  flushSync();
  await until(() => !!document.querySelector(".aq-cb"));
}
function reload(): void {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
}

beforeEach(() => {
  localStorage.clear();
  run += 1;
  token = (run + 0x1354).toString(16).padStart(32, "0");
  approved = [];
  pending = [ASK];
  localStorage.setItem(HOSTS_KEY, JSON.stringify({ mac: { base: location.origin, token } }));
  history.replaceState(null, "", "/#chat=c1&project=p&host=mac");
  Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
  document.hasFocus = () => true;
  vi.stubGlobal("fetch", vi.fn(async (url: string, init?: RequestInit) => stand(url, init)));
  if (!window.matchMedia)
    (window as unknown as { matchMedia: unknown }).matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
});
afterEach(() => {
  reload();
  vi.unstubAllGlobals();
});

describe("1354: the phone's question card keeps half-typed words across a reload", () => {
  it("an option's comment, the Other answer and the card's note come back", async () => {
    await page();
    document.querySelector<HTMLElement>(".aq-cb")!.click();
    flushSync();
    type(document.querySelector<HTMLTextAreaElement>(".aq-cmin")!, "or is that bad cuz then we cant debug");
    type(document.querySelector<HTMLTextAreaElement>(".aq-otherin")!, "kill it but keep the logs");
    const note = document.querySelector<HTMLInputElement>(NOTE_SEL);
    expect(note, "the card's note field").toBeTruthy();
    type(note!, "and tell me the cost");
    await new Promise((r) => setTimeout(r, 20));

    reload();
    await page();
    expect(document.querySelector<HTMLTextAreaElement>(".aq-cmin")?.value, "the option's comment").toBe("or is that bad cuz then we cant debug");
    expect(document.querySelector<HTMLTextAreaElement>(".aq-otherin")?.value, "the Other answer").toBe("kill it but keep the logs");
    expect(document.querySelector<HTMLInputElement>(NOTE_SEL)?.value, "the card's note").toBe("and tell me the cost");
  });
});

describe("1354: cardDrafts.ts", () => {
  it("keeps only cards with words or picks; prunes one untouched for two weeks; an emptied card leaves the store", () => {
    const now = Date.parse("2026-12-18T23:00:00Z");
    saveCardDrafts({ notes: { a: "half", b: "  " }, others: {}, optNotes: { c: { 0: { X: "why" } } }, picks: { d: { 0: ["X"] } } }, localStorage, now);
    const back = loadCardDrafts(localStorage, now + 1000);
    expect(back.notes).toEqual({ a: "half" });
    expect(back.optNotes).toEqual({ c: { 0: { X: "why" } } });
    expect(back.picks).toEqual({ d: { 0: ["X"] } });
    expect(loadCardDrafts(localStorage, now + 15 * 24 * 3600 * 1000).notes).toEqual({});
    saveCardDrafts({ notes: {}, others: {}, optNotes: {}, picks: {} }, localStorage, now);
    expect(localStorage.getItem(CARD_DRAFTS_KEY)).toBeNull();
  });
  it("a malformed store reads as nothing, never a throw", () => {
    localStorage.setItem(CARD_DRAFTS_KEY, "{not json");
    expect(loadCardDrafts(localStorage)).toEqual({ notes: {}, others: {}, optNotes: {}, picks: {} });
  });
});
