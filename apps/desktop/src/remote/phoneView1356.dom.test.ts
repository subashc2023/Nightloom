// @vitest-environment happy-dom
/*
 * Item 1356, the phone (his words: "if I'm on a certain scrollable section of [Whole] Chat, and then I go into model
 * view and then [Whole] chat back, it should be putting me back into the same section of the scroll"). The whole
 * phone page (phone1239's fetch stand-in) on a compacted chat, 12 turns before the compaction and 3 after, switched by
 * tapping the switch on the compaction's line. happy-dom lays nothing out: a 390x844 window; the list's view 680 px;
 * every drawn row (`[data-row]`) 200 px tall, in order, under a 100 px head.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";
import { clearViewPlaces } from "../lib/viewPlace";
import { setView } from "../lib/fullHistory.svelte";

let streams: ReadableStreamDefaultController<Uint8Array>[];
const enc = new TextEncoder();
const emit = (name: string, data: string) =>
  streams[streams.length - 1]!.enqueue(
    enc.encode(`event: ${name}\ndata: ${data}\n\n`),
  );
const json = (v: unknown) =>
  new Response(JSON.stringify(v), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });

const AT = "2026-12-18T20:00:00Z";
const pair = (i: number) => [
  { event: "user_message", text: `question ${i}`, at: AT },
  {
    event: "assistant_message",
    model: "claude-opus-5-5",
    blocks: [{ type: "text", text: `answer ${i}` }],
    stop_reason: "end_turn",
    usage: { input_tokens: 1000, output_tokens: 10 },
    at: AT,
  },
];
const handOff = {
  event: "hand_off",
  reason: "compact",
  brief: "## 1. Goal\n- the run",
  context: 200_000,
  at: AT,
  compact: { from_session: "s1", record: "r", turn: "t", trigger: "click" },
};
function chatEvents(): unknown[] {
  const evs: unknown[] = [];
  for (let i = 0; i < 12; i++) evs.push(...pair(i));
  evs.push(handOff);
  for (let i = 12; i < 15; i++) evs.push(...pair(i));
  return evs;
}

let token = "";
let run = 0;
let log: unknown[] = [];
let transcripts = 0;

function stand(url: string, init?: RequestInit): Response {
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
      busy: false,
      connected: true,
      engine: "claude-code",
      pending: [],
      host: "away",
      features: [],
    });
  if (/\/chats\/c1\/transcript$/.test(path)) {
    transcripts += 1;
    return json(log);
  }
  if (path === "/api/push/viewing") return new Response(null, { status: 204 });
  if (path === "/api/chats" || /^\/api\/projects\/[^/]+\/chats$/.test(path))
    return json([
      { id: "c1", label: "chat c1", modified: new Date().toISOString() },
    ]);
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
  while (!ok() && performance.now() < end)
    await new Promise((r) => setTimeout(r, 10));
  flushSync();
};
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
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

const VIEW = 680;
const HEAD = 100;
const ROW = 200;
const rect = HTMLElement.prototype.getBoundingClientRect;
let top = 0;
const rowsDrawn = (vp: HTMLElement) => [
  ...vp.querySelectorAll<HTMLElement>("[data-row]"),
];
const content = (vp: HTMLElement) => HEAD + ROW * rowsDrawn(vp).length + 100;
const max = (vp: HTMLElement) => Math.max(0, content(vp) - VIEW);

/** The modelled list: heights from the rows drawn, rects from scrollTop. */
function model(vp: HTMLElement) {
  top = 0;
  Object.defineProperty(vp, "clientHeight", {
    configurable: true,
    get: () => VIEW,
  });
  Object.defineProperty(vp, "scrollHeight", {
    configurable: true,
    get: () => content(vp),
  });
  Object.defineProperty(vp, "scrollTop", {
    configurable: true,
    // A real list clamps its scrollTop for good when what it draws gets shorter.
    get: () => (top = Math.min(top, max(vp))),
    set: (v: number) => {
      top = Math.max(0, Math.min(v, max(vp)));
    },
  });
  vp.getBoundingClientRect = () =>
    ({
      left: 0,
      top: 0,
      right: 390,
      bottom: VIEW,
      width: 390,
      height: VIEW,
      x: 0,
      y: 0,
      toJSON() {},
    }) as DOMRect;
  HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
    if (this.hasAttribute("data-row") && vp.contains(this)) {
      const i = rowsDrawn(vp).indexOf(this);
      const t = HEAD + i * ROW - vp.scrollTop;
      return {
        left: 0,
        top: t,
        right: 390,
        bottom: t + ROW,
        width: 390,
        height: ROW,
        x: 0,
        y: t,
        toJSON() {},
      } as DOMRect;
    }
    return rect.call(this);
  };
}
/** The turn (log index) at the view's top and its offset, read off the model. */
function reading(vp: HTMLElement) {
  const list = rowsDrawn(vp);
  const s = vp.scrollTop;
  const i = list.findIndex((_, j) => HEAD + j * ROW + ROW - s > 1);
  return { turn: Number(list[i]?.dataset.turn), offset: HEAD + i * ROW - s };
}
const turnOfRow = (vp: HTMLElement, k: number) =>
  Number(rowsDrawn(vp)[k]?.dataset.turn);

beforeEach(() => {
  streams = [];
  transcripts = 0;
  log = chatEvents();
  clearViewPlaces();
  setView("c1", "whole"); // a test before may have left the chat in Model's view
  localStorage.clear();
  run += 1;
  token = run.toString(16).padStart(32, "0");
  localStorage.setItem(
    HOSTS_KEY,
    JSON.stringify({ away: { base: location.origin, token } }),
  );
  history.replaceState(null, "", "/#chat=c1&host=away");
  Object.defineProperty(window, "innerWidth", {
    value: 390,
    configurable: true,
  });
  Object.defineProperty(window, "innerHeight", {
    value: 844,
    configurable: true,
  });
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
  HTMLElement.prototype.getBoundingClientRect = rect;
  document.body.innerHTML = "";
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function open() {
  root = mount(Remote, { target: document.body });
  flushSync();
  await until(
    () =>
      transcripts >= 1 &&
      (q("main.chat")?.textContent ?? "").includes("answer 14"),
  );
  await settle();
  const vp = q("main.chat")!;
  model(vp);
  await wait(1000); // the open's own pins (900 ms) are done
  return vp;
}
/** His scroll to `px`, by his hand, then his hands' grace passes. */
async function scrollTo(vp: HTMLElement, px: number) {
  vp.dispatchEvent(new Event("touchstart"));
  vp.scrollTop = px;
  vp.dispatchEvent(new Event("scroll"));
  vp.dispatchEvent(new Event("touchend"));
  await wait(950);
}
/** His tap on the switch on the compaction's line (inside the list: a pointer down and up on it, then the click). */
async function tap(view: "model" | "whole") {
  const btn = q<HTMLButtonElement>(
    `.fh-switch button:nth-of-type(${view === "model" ? 1 : 2})`,
  );
  expect(btn, "the switch is drawn").not.toBeNull();
  btn!.dispatchEvent(new Event("pointerdown", { bubbles: true }));
  btn!.dispatchEvent(new Event("pointerup", { bubbles: true }));
  btn!.click();
  await settle();
  await wait(1000); // the place is held while the rows settle
  flushSync();
}
/** New log from the host (a re-read on the stream's hello). */
async function arrive(next: unknown[], drawn: string) {
  log = next;
  const n = transcripts;
  emit("hello", "{}");
  await until(
    () =>
      transcripts > n && (q("main.chat")?.textContent ?? "").includes(drawn),
  );
  await settle();
  await wait(50);
}

describe("1356 (phone): each view keeps its own place across Whole chat ↔ Model's view", () => {
  it("mid-scroll before the compaction: Model's view opens at its top; back in Whole chat, the same turn ±4 px", async () => {
    const vp = await open();
    expect(rowsDrawn(vp).length, "the whole chat drawn").toBe(30);
    await scrollTo(vp, HEAD + 9 * ROW + 37);
    const before = reading(vp);
    await tap("model");
    expect(
      rowsDrawn(vp).length,
      "Model's view draws only what follows the compaction",
    ).toBe(6);
    expect(vp.scrollTop, "Model's view at the Summary (its top)").toBe(0);
    await tap("whole");
    const after = reading(vp);
    expect(after.turn).toBe(before.turn);
    expect(Math.abs(after.offset - before.offset)).toBeLessThanOrEqual(4);
  });

  it("mid-scroll after the compaction: the same turn at the same offset in Model's view, and back", async () => {
    const vp = await open();
    await scrollTo(vp, HEAD + 25 * ROW + 60);
    const before = reading(vp);
    await tap("model");
    const there = reading(vp);
    expect(there.turn).toBe(before.turn);
    expect(Math.abs(there.offset - before.offset)).toBeLessThanOrEqual(4);
    await tap("whole");
    const after = reading(vp);
    expect(after.turn).toBe(before.turn);
    expect(Math.abs(after.offset - before.offset)).toBeLessThanOrEqual(4);
  });

  it("three messages arrive while in Model's view: back in Whole chat, still the same turn at the same offset", async () => {
    const vp = await open();
    await scrollTo(vp, HEAD + 7 * ROW + 90);
    const before = reading(vp);
    await tap("model");
    await arrive(
      [
        ...chatEvents(),
        ...pair(15),
        { event: "user_message", text: "and another", at: AT },
      ],
      "and another",
    );
    await tap("whole");
    const after = reading(vp);
    expect(after.turn).toBe(before.turn);
    expect(Math.abs(after.offset - before.offset)).toBeLessThanOrEqual(4);
  });

  it("pinned at the end: back at the end, the new messages included", async () => {
    const vp = await open();
    await scrollTo(vp, 1e9);
    await tap("model");
    await arrive(
      [
        ...chatEvents(),
        ...pair(15),
        { event: "user_message", text: "one more", at: AT },
      ],
      "one more",
    );
    await tap("whole");
    expect(rowsDrawn(vp).length).toBe(33);
    expect(max(vp) - vp.scrollTop).toBeLessThan(8);
  });

  it("each view keeps its own place: Model's view's own scroll comes back too", async () => {
    const vp = await open();
    await scrollTo(vp, HEAD + 5 * ROW + 20);
    const whole = reading(vp);
    await tap("model");
    await scrollTo(vp, HEAD + 1 * ROW + 50);
    const mine = reading(vp);
    await tap("whole");
    expect(reading(vp).turn).toBe(whole.turn);
    await tap("model");
    const again = reading(vp);
    expect(again.turn).toBe(mine.turn);
    expect(Math.abs(again.offset - mine.offset)).toBeLessThanOrEqual(4);
  });

  it("an Undo between switches (his turn gone): the nearest surviving turn", async () => {
    const vp = await open();
    await scrollTo(vp, HEAD + 26 * ROW + 30);
    const before = reading(vp);
    await tap("model");
    // Rewound to before his turn's message, then new exchanges (enough below for his place to be reachable): his turn is gone; the next one after it is the new one.
    const evs = chatEvents();
    const to = before.turn;
    const kept = [
      ...evs,
      { event: "rewind", to, at: AT },
      ...pair(20),
      ...pair(21),
      ...pair(22),
    ];
    await arrive(kept, "answer 22");
    await tap("whole");
    const after = reading(vp);
    expect(after.turn, "the first turn after his, the old one gone").toBe(
      evs.length + 1,
    );
  });

  it("a new compaction between switches: Model's view's old place, now under its floor, opens at its top", async () => {
    const vp = await open();
    await scrollTo(vp, HEAD + 25 * ROW + 10);
    await tap("model");
    await scrollTo(vp, HEAD + 1 * ROW + 10); // Model's view's own place: a turn after the first compaction
    await tap("whole");
    const whole = reading(vp);
    await arrive(
      [
        ...chatEvents(),
        { ...handOff, at: "2026-12-18T21:00:00Z" },
        ...pair(16),
        ...pair(17),
      ],
      "answer 17",
    );
    await tap("model");
    expect(
      rowsDrawn(vp).length,
      "Model's view now draws what follows the new compaction",
    ).toBe(4);
    expect(vp.scrollTop).toBe(0);
    await tap("whole");
    expect(reading(vp).turn).toBe(whole.turn);
    expect(turnOfRow(vp, 0)).toBe(0);
  });
});
