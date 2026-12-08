// @vitest-environment happy-dom
/*
 * Item 1206 (his words: "if im like scrolled at or near the bottom and there's an ask user question, then like either
 * from clicking one of the ask user question optiosn and clicking send, or even jus like typing my own msg in and
 * clicking send, it doesn't keep me at the bottom like it does for normal texts that i send").
 *
 * The cause: a Send at (or within a screen of) the foot was followed once, on the tick its bubble was drawn. A frame
 * later the reply's own `<ask>` box — hidden ("live") while the card under the transcript stood for it — settled
 * into its answered card (`askSettled`, on a requestAnimationFrame) and grew the transcript above the foot by its
 * height; the view kept its scrollTop, so his bubble went below the view. Both of his paths (an option + Send on the
 * card: answerAsk → sendInChat → send; his own words + Send: the composer → send) reach the same optimistic push
 * (`user_message` + `app.live`), which this test makes; an aside's follow-up pushes an asking turn.
 *
 * happy-dom lays nothing out, so the transcript's geometry is modelled from its DOM: a base, 60 px per bubble of his,
 * 400 px for the card under the transcript, 400 px for each `<ask>` box not hidden as "live". ResizeObserver is a
 * stub the test fires after the frame in which the box settles (a browser fires it after that frame's layout).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

// The stub ResizeObserver: every observer made, fired by hand.
const observers: { cb: ResizeObserverCallback; self: ResizeObserver }[] = [];
class StubRO {
  constructor(cb: ResizeObserverCallback) {
    observers.push({ cb, self: this as unknown as ResizeObserver });
  }
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {
    const i = observers.findIndex((o) => o.self === (this as unknown as ResizeObserver));
    if (i >= 0) observers.splice(i, 1);
  }
}
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = StubRO;
function fireResize(): void {
  for (const o of [...observers]) o.cb([], o.self);
}

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const Transcript = (await import("./Transcript.svelte")).default;
const AsideTranscript = (await import("./AsideTranscript.svelte")).default;

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1206";
const Q = "Which one should I build first?";
const REPLY = `Two ways to go.\n\n<ask>\n${Q}\n- The fix\n- The test\n</ask>`;
const VIEW = 600;

function chatEvents() {
  return [
    { event: "user_message", text: "what next?", at: "2026-12-07T08:00:00Z" },
    { event: "assistant_message", blocks: [{ type: "text", text: REPLY }], model: "claude-opus-5", at: "2026-12-07T08:00:01Z" },
    { event: "turn_end", at: "2026-12-07T08:00:02Z" },
  ] as never[];
}
function asideOf() {
  return {
    id: 1206,
    uid: "uid-1206",
    quote: null,
    draft: false,
    anchor: null,
    turns: [
      {
        seq: 120_600,
        question: "what next?",
        attachments: [],
        partial: REPLY,
        answer: REPLY,
        error: null,
        cancelled: false,
        cacheRead: 0,
        startedAt: 1,
        model: "claude-opus-5",
        usage: { input_tokens: 1, output_tokens: 1 },
        at: "1970-01-01T00:00:00.002Z",
      },
    ],
  } as never;
}

/** The modelled layout of a transcript scroller: scrollHeight read off its DOM, scrollTop clamped, a scroll
 *  event raised (later, as a browser does) when the position changes. */
function model(vp: HTMLElement): { top: () => number; distance: () => number; scrollBy: (top: number) => void } {
  const content = () => {
    let h = 2000;
    h += 60 * vp.querySelectorAll(".user-bubble").length;
    for (const el of vp.querySelectorAll("[data-turn-ask]")) if (!el.closest(".nl-ask") && el.matches(".turn-ask")) h += 400;
    for (const b of vp.querySelectorAll<HTMLElement>(".nl-ask")) if (b.dataset.state !== "live") h += 400;
    return h;
  };
  let top = 0;
  const max = () => Math.max(0, content() - VIEW);
  Object.defineProperty(vp, "clientHeight", { configurable: true, get: () => VIEW });
  Object.defineProperty(vp, "scrollHeight", { configurable: true, get: content });
  Object.defineProperty(vp, "scrollTop", {
    configurable: true,
    get: () => Math.min(top, max()),
    set: (v: number) => {
      const was = Math.min(top, max());
      top = Math.max(0, Math.min(v, max()));
      if (top !== was) setTimeout(() => vp.dispatchEvent(new Event("scroll")), 0);
    },
  });
  return {
    top: () => Math.min(top, max()),
    distance: () => max() - Math.min(top, max()),
    // His own scroll: the position, then the scroll event the transcript reads.
    scrollBy: (t: number) => {
      vp.scrollTop = t;
    },
  };
}

let mounted: ReturnType<typeof mount>[] = [];
async function settle(): Promise<void> {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await tick();
  }
  flushSync();
}
const frames = (n = 3) => new Promise<void>((r) => setTimeout(r, 20 * n));

async function drawChat(): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.appendChild(host);
  mounted.push(mount(Transcript, { target: host, props: {} }));
  await settle();
  return host.querySelector<HTMLElement>(".transcript")!;
}
async function drawAside(frame: "full" | "compact"): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const aside = app.asides[0]!;
  mounted.push(mount(AsideTranscript, { target: host, props: { aside, open: true, owner: CHAT, frame, scrollKey: `t-1206-${frame}` } }));
  await settle();
  return host.querySelector<HTMLElement>(".transcript")!;
}

/** The send both of his paths make in the chat: the optimistic bubble and the live turn, in one flush. */
function sendInChat(words: string): void {
  app.events = [...app.events, { event: "user_message", text: words, at: new Date().toISOString() } as never];
  app.live = { segments: [] };
  app.busy = true;
}
/** An aside's follow-up: an asking turn on the thread. */
function sendInAside(words: string): void {
  const a = app.asides[0] as unknown as { turns: unknown[] };
  a.turns.push({ seq: 120_601, question: words, attachments: [], partial: "", answer: null, error: null, cancelled: false, cacheRead: 0, startedAt: Date.now() });
}

/** The card shown, the view placed `from` px above the foot by his own scroll, then the send; returns the
 *  distance from the foot once the reply's box has settled and the layout's resize has been seen. */
async function run(vp: HTMLElement, from: number, send: () => void): Promise<{ before: number; after: number; box: string | undefined }> {
  const m = model(vp);
  // His place: at the foot, then (when asked) scrolled up to `from` px above it.
  m.scrollBy(1e9);
  await frames();
  if (from > 0) {
    // Upward input first (a wheel tick up unpins, as in the app), then the position.
    vp.dispatchEvent(new WheelEvent("wheel", { deltaY: -40 }));
    m.scrollBy(m.top() - from);
    await frames();
  }
  fireResize();
  await frames();
  const before = m.distance();
  // The card stands for the question: the reply's box is hidden ("live") until he answers.
  expect(vp.querySelector<HTMLElement>(".nl-ask")?.dataset.state).toBe("live");
  send();
  await settle();
  // The frame in which askSettled turns the box into its answered card, then the layout's resize.
  await frames(4);
  fireResize();
  await frames();
  const box = vp.querySelector<HTMLElement>(".nl-ask")?.dataset.state;
  return { before, after: m.distance(), box };
}

beforeEach(() => {
  localStorage.clear();
  document.body.innerHTML = "";
  observers.length = 0;
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = chatEvents();
  app.live = null;
  app.busy = false;
  app.asides = [];
  app.tabs.floating = null;
});
afterEach(() => {
  for (const m of mounted) unmount(m);
  mounted = [];
  app.asides = [];
  app.events = [];
  app.live = null;
  app.busy = false;
});

describe("1206: a send with the question card open keeps him at the bottom (main chat)", () => {
  it("the card is drawn and the reply's box is hidden for it", async () => {
    const vp = await drawChat();
    await frames();
    expect(vp.querySelector(".turn-ask[data-turn-ask]")).not.toBeNull();
    expect(vp.querySelector<HTMLElement>(".nl-ask")?.dataset.state).toBe("live");
  }, 30_000);

  it("at the bottom: the send lands at the bottom, after the box settles above", async () => {
    const vp = await drawChat();
    const r = await run(vp, 0, () => sendInChat("The fix"));
    expect(r.before).toBe(0);
    expect(r.box).toBe("answered");
    expect(r.after).toBe(0);
  }, 30_000);

  it("near the bottom (within a screen): the send lands at the bottom", async () => {
    const vp = await drawChat();
    const r = await run(vp, 250, () => sendInChat("my own words instead"));
    expect(r.before).toBe(250);
    expect(r.box).toBe("answered");
    expect(r.after).toBe(0);
  }, 30_000);

  it("scrolled far up: his place is kept", async () => {
    const vp = await drawChat();
    const r = await run(vp, 1600, () => sendInChat("The test"));
    expect(r.before).toBe(1600);
    expect(r.after).toBeGreaterThan(VIEW);
  }, 30_000);
});

describe("1206: the same in an aside (tab and card)", () => {
  for (const frame of ["full", "compact"] as const) {
    it(`${frame === "full" ? "tab" : "card"}: at and near the bottom the follow-up lands at the bottom`, async () => {
      app.asides = [asideOf()];
      const vp = await drawAside(frame);
      expect(vp.querySelector(".turn-ask[data-turn-ask]"), "the aside's card is drawn").not.toBeNull();
      const r = await run(vp, 250, () => sendInAside("The fix"));
      expect(r.box).toBe("answered");
      expect(r.after).toBe(0);
    }, 30_000);
  }
});
