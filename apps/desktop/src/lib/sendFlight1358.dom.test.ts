// @vitest-environment happy-dom
/*
 * Item 1358 (his words: "if you were close to like the bottom of the scroll view and you send a message, it's
 * supposed to like automatically push you to the bottom … check that the animation still is actually sending …
 * if you are slightly above the bottom of the scroll, and you send a cued message, it doesn't send you to the bottom
 * and show you the cued message with the animation"; and "it seems like quite a often it does not send").
 *
 * The REAL Transcript and the REAL `send()` (Claude Code engine; the CLI and the reconnect stood in for), so the
 * early-drawn bubble of item 1262 — pushed before the turn goes live — is what the transcript sees, as in the app.
 * happy-dom lays nothing out: the scroller's geometry is modelled from its DOM (1206's model), and the sent bubble
 * (the last `.user-bubble`) is drawn `distance` px below the view's foot, so a view that did not land at the end
 * leaves it out of view and the flight is skipped, as in WebKit.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(() => new Promise(() => {})),
}));
// A warm chat: no reconnect, but `sendAgent` still awaits it (one microtask) — the gap item 1262 opened.
vi.mock("./state/layers.svelte", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./state/layers.svelte")>()),
  layersBeforeTurn: vi.fn(async () => {}),
}));

class StubRO {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = StubRO;

await import("./asides.svelte");
const { app, send } = await import("./state.svelte");
const { enqueueMessage, drafts } = await import("./drafts.svelte");
const { openChatKey } = await import("./state/queue.svelte");
const { launchAt, QUEUED_CHANNEL, takeLaunch } = await import("./sendMotion");
const Transcript = (await import("./Transcript.svelte")).default;

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1358";
const VIEW = 600;

function chatEvents() {
  return [
    { event: "user_message", text: "what next?", at: "2026-12-18T08:00:00Z" },
    { event: "assistant_message", blocks: [{ type: "text", text: "Two ways to go." }], model: "claude-opus-5", at: "2026-12-18T08:00:01Z" },
    { event: "turn_end", at: "2026-12-18T08:00:02Z" },
  ] as never[];
}

let distance = () => 0;
function model(vp: HTMLElement): { top: () => number; distance: () => number; scrollTo: (top: number) => void } {
  const content = () => 2000 + 60 * vp.querySelectorAll(".user-bubble").length;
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
  const d = () => max() - Math.min(top, max());
  distance = d;
  return { top: () => Math.min(top, max()), distance: d, scrollTo: (t) => (vp.scrollTop = t) };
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
const ghosts = () => document.body.querySelectorAll(".send-ghost").length;

async function draw(): Promise<{ vp: HTMLElement; m: ReturnType<typeof model> }> {
  const host = document.createElement("div");
  document.body.appendChild(host);
  mounted.push(mount(Transcript, { target: host, props: {} }));
  await settle();
  const vp = host.querySelector<HTMLElement>(".transcript")!;
  return { vp, m: model(vp) };
}

/** His place: at the foot, then (when asked) his own scroll up to `from` px above it. */
async function place(vp: HTMLElement, m: ReturnType<typeof model>, from: number): Promise<void> {
  m.scrollTo(1e9);
  await frames();
  if (from > 0) {
    vp.dispatchEvent(new WheelEvent("wheel", { deltaY: -40 }));
    m.scrollTo(m.top() - from);
    await frames();
  }
  expect(m.distance()).toBe(from);
}

/** The box's launch, as the composer records it the moment it clears. */
const boxLaunch = (channel: string) => launchAt({ channel, at: performance.now(), x: 100, y: 900, w: 300, h: 20 });

/** A plain Send from the box: the composer's launch, then the real `send()` (item 1262's early bubble first). */
async function plainSend(words: string, images = false): Promise<void> {
  boxLaunch("chat");
  void send(words, images ? [{ name: "shot.png", media_type: "image/png", data: "AAAA" } as never] : []);
  await settle();
  await frames(3);
}
/** A message sent while a reply runs (or held with none running): the composer's queue and its launch. */
async function queuedSend(words: string): Promise<void> {
  enqueueMessage(openChatKey(), words, []);
  boxLaunch(QUEUED_CHANNEL);
  await settle();
  await frames(3);
}

beforeEach(() => {
  localStorage.clear();
  for (const k of Object.keys(drafts)) delete drafts[k];
  document.body.innerHTML = "";
  Object.defineProperty(window, "innerHeight", { configurable: true, value: VIEW });
  // The sent (last) bubble sits at the view's foot when the view is at the end, `distance` px lower otherwise.
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const all = document.querySelectorAll(".user-bubble");
    const last = all[all.length - 1];
    const top = this === last ? VIEW - 60 + distance() : 0;
    const h = this === last ? 40 : VIEW;
    return { top, bottom: top + h, left: 100, right: 400, width: 300, height: h, x: 100, y: top, toJSON: () => ({}) } as DOMRect;
  });
  takeLaunch("chat", Number.MAX_SAFE_INTEGER);
  takeLaunch(QUEUED_CHANNEL, Number.MAX_SAFE_INTEGER);
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code", contextLimit: 200_000 } as never;
  app.connecting = false;
  app.events = chatEvents();
  app.live = null;
  app.busy = false;
  app.parked = null;
  app.error = null;
  app.asides = [];
});
afterEach(() => {
  for (const m of mounted) unmount(m);
  mounted = [];
  vi.restoreAllMocks();
  for (const g of document.body.querySelectorAll(".send-ghost")) g.remove();
  app.events = [];
  app.live = null;
  app.busy = false;
});

describe("1358: a plain Send flies, at and near the foot", () => {
  it("at the foot: lands at the end and the flight plays", async () => {
    const { vp, m } = await draw();
    await place(vp, m, 0);
    await plainSend("hello");
    expect(m.distance()).toBe(0);
    expect(ghosts()).toBe(1);
  }, 30_000);

  for (const from of [100, 300, 600]) {
    it(`${from} px above the foot (within a screen): pins to the end and the flight plays`, async () => {
      const { vp, m } = await draw();
      await place(vp, m, from);
      await plainSend("near the bottom");
      expect(m.distance()).toBe(0);
      expect(ghosts()).toBe(1);
    }, 30_000);
  }

  it("with a photo, near the foot: the same", async () => {
    const { vp, m } = await draw();
    await place(vp, m, 250);
    await plainSend("look", true);
    expect(m.distance()).toBe(0);
    expect(ghosts()).toBe(1);
  }, 30_000);

  it("further up than a screen: his place is kept (313), no flight below the view", async () => {
    const { vp, m } = await draw();
    await place(vp, m, 1200);
    const top = m.top();
    await plainSend("far up");
    expect(m.top()).toBe(top);
    expect(ghosts()).toBe(0);
    // The ⌄ says it went: a count of his sends below, until he is back at the foot.
    expect(document.querySelector(".jump-down.shown .jd-sent")?.textContent).toBe("1");
    m.scrollTo(1e9);
    await frames();
    await settle();
    expect(document.querySelector(".jd-sent")).toBeNull();
  }, 30_000);
});

describe("1358: a queued Send (a reply running) lands and flies from near the foot", () => {
  beforeEach(() => {
    app.events = [...chatEvents(), { event: "user_message", text: "go on", at: "2026-12-18T08:01:00Z" } as never];
    app.live = { segments: [{ kind: "text", text: "Working on it" }] } as never;
    app.busy = true;
  });

  it("at the foot: stays at the end and the queued bubble flies", async () => {
    const { vp, m } = await draw();
    await place(vp, m, 0);
    await queuedSend("and the tests too");
    expect(m.distance()).toBe(0);
    expect(ghosts()).toBe(1);
  }, 30_000);

  for (const from of [100, 300, 600]) {
    it(`${from} px above the foot: pins to the end and the queued bubble flies`, async () => {
      const { vp, m } = await draw();
      await place(vp, m, from);
      await queuedSend("and the tests too");
      expect(m.distance()).toBe(0);
      expect(ghosts()).toBe(1);
    }, 30_000);
  }

  it("further up than a screen: his place is kept", async () => {
    const { vp, m } = await draw();
    await place(vp, m, 1200);
    const top = m.top();
    await queuedSend("later");
    expect(m.top()).toBe(top);
    expect(document.querySelector(".jump-down.shown .jd-sent")?.textContent).toBe("1");
  }, 30_000);
});

describe("1358: a held Send (no reply running: it waits) lands and flies from near the foot", () => {
  it("300 px above the foot: pins to the end and the held bubble flies", async () => {
    const { vp, m } = await draw();
    await place(vp, m, 300);
    await queuedSend("held for later");
    expect(m.distance()).toBe(0);
    expect(ghosts()).toBe(1);
  }, 30_000);
});

describe("1358: a rail jump still easing does not take the Send's landing (the phone's issue 20 on the Mac)", () => {
  it("a jump up started just before the Send ends; the view lands at the end and flies", async () => {
    const { animateScroll } = await import("./navigator");
    const { vp, m } = await draw();
    await place(vp, m, 200);
    // A 400 ms eased jump toward a place far up, as ⌥↑ starts, still running when he sends.
    animateScroll(vp, () => 100, 400);
    await plainSend("right after the jump");
    await frames(10);
    expect(m.distance()).toBe(0);
    expect(ghosts()).toBe(1);
  }, 30_000);
});

describe("1358: in an aside (tab and card), a queued follow-up from near the foot lands and flies", () => {
  const AsideTranscript = () => import("./AsideTranscript.svelte").then((m) => m.default);
  const asideOf = (asking: boolean) =>
    ({
      id: 1358,
      uid: "uid-1358",
      quote: null,
      draft: false,
      anchor: null,
      turns: [
        { seq: 135_800, question: "what next?", attachments: [], partial: "Two ways.", answer: "Two ways.", error: null, cancelled: false, cacheRead: 0, startedAt: 1, model: "claude-opus-5", usage: { input_tokens: 1, output_tokens: 1 }, at: "1970-01-01T00:00:00.002Z" },
        ...(asking ? [{ seq: 135_801, question: "and then?", attachments: [], partial: "Work", answer: null, error: null, cancelled: false, cacheRead: 0, startedAt: Date.now() }] : []),
      ],
    }) as never;
  for (const frame of ["full", "compact"] as const) {
    it(`${frame === "full" ? "tab" : "card"}: 300 px above the foot, the queued follow-up pins to the end and flies`, async () => {
      const { asideDraftKey } = await import("./asides");
      app.asides = [asideOf(true)];
      const host = document.createElement("div");
      document.body.appendChild(host);
      const aside = app.asides[0]!;
      mounted.push(mount(await AsideTranscript(), { target: host, props: { aside, open: true, owner: CHAT, frame, scrollKey: `t-1358-${frame}` } }));
      await settle();
      const vp = host.querySelector<HTMLElement>(".transcript")!;
      const m = model(vp);
      await place(vp, m, 300);
      enqueueMessage(asideDraftKey(aside as never), "and the tests too", []);
      boxLaunch(QUEUED_CHANNEL);
      await settle();
      await frames(3);
      expect(vp.querySelector(".midturn"), "the waiting bubble is drawn").not.toBeNull();
      expect(m.distance()).toBe(0);
      expect(ghosts()).toBe(1);
    }, 30_000);
  }
});
