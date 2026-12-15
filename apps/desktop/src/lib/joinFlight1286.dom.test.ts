// @vitest-environment happy-dom
/*
 * Item 1286 (his bug, 2026-12-15): "there's like a bash command still running … it's waiting on the background
 * call … I no longer have any animations for like sending follow-ups, it just like immediately sends the
 * message". A follow-up sent mid-reply flies from the box onto its waiting bubble (item 924's thread); while the
 * model thinks, the turn takes it at its next step, long after the flight lands. A reply only waiting on a
 * background step is idle on the CLI's side, so it reads the message at once: the waiting bubble left mid-flight,
 * its ghost and thread went with it, and the delivered bubble just appeared. Now the delivered bubble flies the
 * rest of the way.
 *
 * Mounts the REAL MidTurnBubble — waiting, then delivered — and reads what is drawn (the ghost and the thread
 * on the page, the delivered bubble hidden under the ghost), as item 980 asks; the main chat's row and an
 * aside's row (item 1273's joins) alike.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
  Object.defineProperty(navigator, "platform", { value: "MacIntel", configurable: true });
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async () => {
    throw new Error("no backend");
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

// Loaded first, as the app does (its module effect reads `app`), the way aside1035 does.
await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { FLIGHT_MS, TOTAL_MS, QUEUED_CHANNEL, launchAt, takeHandOff } = await import("./sendMotion");
const MidTurnBubble = (await import("./MidTurnBubble.svelte")).default;

const swallow = (e: PromiseRejectionEvent) => e.preventDefault?.();
let clock = 10_000;
let frames: FrameRequestCallback[] = [];
let mounted: Record<string, unknown>[] = [];

beforeEach(() => {
  clock = 10_000;
  frames = [];
  app.activeSessionId = "chat-A";
  document.body.innerHTML = "";
  window.addEventListener("unhandledrejection", swallow as never);
  vi.spyOn(performance, "now").mockImplementation(() => clock);
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  // Every bubble drawn in view (happy-dom lays nothing out).
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(
    () => ({ top: 300, bottom: 340, left: 100, right: 400, width: 300, height: 40, x: 100, y: 300, toJSON: () => ({}) }) as DOMRect,
  );
  takeHandOff("", Number.MAX_SAFE_INTEGER); // nothing left over from another test
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  window.removeEventListener("unhandledrejection", swallow as never);
});

async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
}
/** Run the frames queued so far (a few rounds, as the browser would). */
function runFrames(rounds = 4): void {
  for (let i = 0; i < rounds; i++) {
    const now = frames;
    frames = [];
    for (const f of now) f(clock);
  }
}
const ghosts = () => document.body.querySelectorAll(".send-ghost").length;
const ghostY = () => {
  const g = document.body.querySelector<HTMLElement>(".send-ghost");
  return Number(/translate3d\([-\d.]+px, ([-\d.]+)px/.exec(g?.style.transform ?? "")?.[1] ?? NaN);
};

const TEXT = "and also check the labels once it finishes";
type AsideProp = { busy: boolean; blocked: "engine" | null; joins?: boolean } | null;

/** He sends mid-reply: the box's launch, then the waiting bubble mounts and starts its flight. */
async function sendMidReply(aside: AsideProp) {
  launchAt({ channel: QUEUED_CHANNEL, at: clock, x: 100, y: 700, w: 300, h: 20 });
  const waiting = mount(MidTurnBubble, { target: document.body, props: { row: { id: 7, text: TEXT, attachments: [] }, chatKey: "chat-A", aside } });
  await settle();
  runFrames(1); // the arrive's one frame: the flight starts
  expect(ghosts()).toBe(1);
  return waiting;
}
/** The turn takes it: the waiting bubble goes and the delivered one is drawn in the reply, in the same redraw. */
async function delivered() {
  mounted.push(mount(MidTurnBubble, { target: document.body, props: { delivered: { text: TEXT, after: "after its background step" } } }));
  await settle();
  runFrames();
}

for (const [where, aside] of [
  ["the main chat", null],
  ["a pinned aside's running answer", { busy: true, blocked: null, joins: true }],
] as const) {
  describe(`1286: a follow-up the turn takes at once still flies — ${where}`, () => {
    it("taken mid-flight (a reply waiting on a background step): the delivered bubble flies on from where the ghost was", async () => {
      const waiting = await sendMidReply(aside);
      clock += 100;
      runFrames(1);
      const before = ghostY();
      unmount(waiting);
      expect(ghosts()).toBe(0); // the waiting bubble's ghost went with it
      await delivered();
      // The flight goes on: a ghost and its thread are on the page, the bubble hidden under the ghost until it lands.
      expect(ghosts()).toBe(1);
      expect(document.body.querySelectorAll("svg").length).toBeGreaterThanOrEqual(1);
      const node = document.body.querySelector<HTMLElement>('[data-midturn="delivered"] .mt-bubble')!;
      expect(node.style.opacity).toBe("0");
      // Not restarted from the box: at least as far along as when the waiting bubble left.
      expect(ghostY()).toBeLessThanOrEqual(before);
      // And it lands and cleans up.
      clock += TOTAL_MS;
      runFrames();
      expect(ghosts()).toBe(0);
      expect(node.style.opacity).toBe("");
    });

    it("taken after the flight landed (the model was thinking): no second flight — the brighten is the motion", async () => {
      const waiting = await sendMidReply(aside);
      clock += TOTAL_MS + 10;
      runFrames();
      expect(ghosts()).toBe(0);
      unmount(waiting);
      await delivered();
      expect(ghosts()).toBe(0);
    });
  });
}

describe("1286: the hand-off is only that message's, and only fresh", () => {
  it("another message's delivered bubble never takes it", async () => {
    const waiting = await sendMidReply(null);
    clock += 50;
    unmount(waiting);
    mounted.push(mount(MidTurnBubble, { target: document.body, props: { delivered: { text: "something else", after: "x" } } }));
    await settle();
    runFrames();
    expect(ghosts()).toBe(0);
  });

  it("a cancel mid-flight leaves a hand-off that expires unseen", async () => {
    const waiting = await sendMidReply(null);
    clock += 50;
    unmount(waiting);
    clock += 5_000;
    expect(takeHandOff(TEXT)).toBeNull();
  });

  it("a flight that would have landed by the time the delivered bubble comes is not replayed", async () => {
    const waiting = await sendMidReply(null);
    clock += 100;
    unmount(waiting);
    clock += FLIGHT_MS;
    expect(takeHandOff(TEXT)).toBeNull();
  });
});
