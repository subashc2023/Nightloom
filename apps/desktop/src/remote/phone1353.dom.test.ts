// @vitest-environment happy-dom
/*
 * Item 1353: when This project has no hits, the session's first search showed an empty list ~9 s until All chats
 * answered whole (1352 audit pass 5). The page asks in parts (`from`); each part's hits show as "so far" until the
 * last part (no `next`). Harness from phone1352issue21.dom.test.ts, whose header follows.
 *
 * Item 1352 issue 21 (audit pass 4): the first search of a session showed an empty list under "SEARCHING 1 PLACES…"
 * for 5–14 s while All chats scanned, though This project had answered. Now the hits in so far show (This project's
 * chats are part of All chats) until All's own answer lands; "1 place" is singular.
 * Harness from phone1352issue22.dom.test.ts, whose header follows.
 *
 * Item 1352 issue 22 (audit pass 4): going Home saved `{home: true, chat: null}`, so a reload or a Home Screen
 * relaunch lost Home's "Back to <chat>" row and the chat behind Home (a New chat). Decision (wave 3): Home's place
 * keeps the chat behind it. Harness from phone1352issue19.dom.test.ts, whose header follows.
 *
 * Item 1352 issue 19 (audit pass 3): a Send from more than a screen up (313 keeps his place) left nothing visible —
 * the ⌄ looked the same, only its aria-label had "2 new below". Blocker 2758: 313 unchanged; the ⌄ draws the count.
 * Harness copied from phone1352send.dom.test.ts (issue 2), whose header follows.
 *
 * Item 1352 issue 2 (audit pass 1, send 3 and 4): after a long reply the page itself left the view at the reply's
 * start, ~3,000 px above the foot; every later Send counted as "reading further up" (313) and his message sat off
 * screen. Decision (1352 wave 1): a Send always shows his message, whatever place the PAGE chose; 313's one-screen
 * limit holds only for a place HE scrolled to. The page on a fetch stand-in (phone1239's), the list 390x844-ish.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";

let streams: ReadableStreamDefaultController<Uint8Array>[];
const enc = new TextEncoder();
const json = (v: unknown) =>
  new Response(JSON.stringify(v), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });

let token = "";
let run = 0;
let busy = false;
let sends: string[] = [];
let viewing: { chat: string; on: boolean }[] = [];
let transcripts = 0;
let acts: unknown[] = [];
let read: string[] = [];
let answers: Record<string, (r: unknown) => void> = {};

function stand(url: string, init?: RequestInit): Response | Promise<Response> {
  const path = new URL(url, location.origin).pathname;
  const auth = (init?.headers as Record<string, string> | undefined)
    ?.Authorization;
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
    return new Response(body, {
      status: 200,
      headers: { "Content-Type": "text/event-stream" },
    });
  }
  if (path === "/api/state")
    return json({
      project: "p",
      active_chat: "c1",
      busy,
      connected: true,
      engine: "claude-code",
      pending: [],
      host: "away",
      features: ["search"],
    });
  const long = /\/chats\/(c[23])\/transcript$/.exec(path);
  if (long) {
    transcripts += 1;
    return json(
      Array.from({ length: 20 }, (_, i) =>
        i % 2 === 0
          ? {
              event: "user_message",
              text: `${long[1]} question ${i}`,
              at: "2026-12-04T21:00:00Z",
            }
          : {
              event: "assistant_message",
              model: "claude-haiku",
              blocks: [{ type: "text", text: `${long[1]} answer ${i}` }],
              stop_reason: "end_turn",
              usage: { input_tokens: 1, output_tokens: 1 },
              at: "2026-12-04T21:00:05Z",
            },
      ),
    );
  }
  if (/\/transcript$/.test(path)) {
    transcripts += 1;
    read.push(path);
    // The log never gets his new message: the turn died before writing it.
    return json([
      {
        event: "user_message",
        text: "an older question",
        at: "2026-12-04T21:00:00Z",
      },
      {
        event: "assistant_message",
        model: "claude-haiku",
        blocks: [{ type: "text", text: "an older answer" }],
        stop_reason: "end_turn",
        usage: { input_tokens: 1, output_tokens: 1 },
        at: "2026-12-04T21:00:05Z",
      },
    ]);
  }
  if (/\/chats\/c1\/act$/.test(path)) {
    acts.push(JSON.parse(String(init?.body ?? "{}")));
    return json({
      chat: "c1",
      events: [
        {
          event: "user_message",
          text: "an older question",
          at: "2026-12-04T21:00:00Z",
        },
        { event: "rewind", to: 0, at: "2026-12-04T21:01:00Z" },
      ],
    });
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
  if (path === "/api/chats" || /^\/api\/projects\/[^/]+\/chats$/.test(path))
    return json(
      ["c1", "c2", "c3"].map((id) => ({
        id,
        label: `chat ${id}`,
        modified: new Date().toISOString(),
      })),
    );
  if (path === "/api/projects") return json([]);
  if (path === "/api/search") {
    const sp = new URL(url, location.origin).searchParams;
    const key = `${sp.get("scope") ?? ""}${sp.has("from") ? `:${sp.get("from")}` : ""}`;
    return new Promise<Response>((done) => (answers[key] = (v: unknown) => done(json(v))));
  }
  return new Response("no route", { status: 404 });
}

let root: ReturnType<typeof mount> | null = null;
const settle = async (n = 20) => {
  for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};
const until = async (ok: () => boolean, ms = 3000) => {
  const end = performance.now() + ms;
  while (!ok() && performance.now() < end)
    await new Promise((r) => setTimeout(r, 10));
  flushSync();
};
const q = <T extends Element = HTMLElement>(s: string) =>
  document.querySelector(s) as T | null;

const animate = Element.prototype.animate;
Element.prototype.animate = function (
  this: Element,
  ...a: Parameters<Element["animate"]>
) {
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
  read = [];
  answers = {};
  localStorage.clear();
  run += 1;
  token = run.toString(16).padStart(32, "0");
  localStorage.setItem(
    HOSTS_KEY,
    JSON.stringify({ away: { base: location.origin, token } }),
  );
  history.replaceState(null, "", "/#chat=c1&host=away");
  Object.defineProperty(document, "visibilityState", {
    value: "visible",
    configurable: true,
  });
  document.hasFocus = () => true;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => stand(url, init)),
  );
  if (!window.matchMedia)
    (window as unknown as { matchMedia: unknown }).matchMedia = () => ({
      matches: false,
      addEventListener() {},
      removeEventListener() {},
    });
});
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const result = (chats: string[], next?: number) => ({
  ...(next === undefined ? {} : { next }),
  matches: chats.length * 2,
  messages: chats.length * 2,
  chats: chats.length,
  shown: chats.length,
  elapsed_ms: 5,
  groups: chats.map((id, i) => ({ id, title: `chat ${id}`, project: null, hits: 2, modified: `2026-12-1${9 - i}T00:00:00Z`, rows: [{ index: 0, before: "a ", matched: "spare", after: " key" }] })),
  notes: [],
});

async function searchFor(text: string) {
  history.replaceState(null, "", "/#home");
  root = mount(Remote, { target: document.body });
  flushSync();
  await until(() => !!q('[data-act="tab-search"]'));
  await settle();
  q<HTMLElement>('[data-act="tab-search"]')!.click();
  await settle();
  const box = q<HTMLInputElement>('[data-tab-page="search"] input')!;
  box.value = text;
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  await until(() => Object.keys(answers).length >= 3);
  await settle();
  await settle();
}
const page = () => q('[data-tab-page="search"]')!;

describe("1353: the first search shows each part's hits as they come", () => {
  it("This project has none; All chats answers in parts: its first part's hit shows at once, marked so far", async () => {
    await searchFor("spare");
    expect(Object.keys(answers).sort()).toEqual(["all:0", "notes:0", "this:0"]);
    answers["this:0"]!(result([]));
    answers["notes:0"]!(result([]));
    answers["all:0"]!(result(["c2"], 5));
    await until(() => !!answers["all:5"]);
    await settle();
    expect(page().querySelectorAll(".p2-hit")).toHaveLength(1);
    const sum = page().querySelector("[data-s5-sofar]")?.textContent ?? "";
    expect(sum).toContain("so far");
    expect(sum).toContain("All chats");
    expect(sum).toContain("Searching 1 place…");
    answers["all:5"]!(result(["c3"]));
    await settle();
    expect(page().querySelectorAll(".p2-hit")).toHaveLength(2);
    expect(page().querySelector("[data-s5-sofar]")).toBeNull();
    expect(page().querySelector(".s5-sum")?.textContent).toContain("4 matches in 2 chats");
  });

  it("a host that answers whole (no next) is one part, as before", async () => {
    await searchFor("spare");
    answers["this:0"]!(result([]));
    answers["notes:0"]!(result([]));
    answers["all:0"]!(result(["c2", "c3"]));
    await settle();
    expect(answers["all:2"]).toBeUndefined();
    expect(page().querySelectorAll(".p2-hit")).toHaveLength(2);
    expect(page().querySelector("[data-s5-sofar]")).toBeNull();
  });
});
