// @vitest-environment happy-dom
/*
 * Item 1311: Classic's half of item 1286 — the same flights as Jarvis's, through the REAL MidTurnBubble under the
 * Classic layout (~~its delivered bubble never moved: no hand-off, no Send-now landing, no brighten~~).
 *
 * (The 1286 header, kept:) Item 1286 (his bug, 2026-12-15): "there's like a bash command still running … it's waiting on the background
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
const { TOTAL_MS, QUEUED_CHANNEL, launchAt, takeHandOff } = await import("./sendMotion");
const { setLayout } = await import("./layout.svelte");
const { flying, trackFlight, flightLeft } = await import("./pendingBubble.svelte");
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
  setLayout("classic");
});
afterEach(() => {
  setLayout("filament");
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

async function sendMidReply() {
  launchAt({ channel: QUEUED_CHANNEL, at: clock, x: 100, y: 700, w: 300, h: 20 });
  const waiting = mount(MidTurnBubble, { target: document.body, props: { row: { id: 7, text: TEXT, attachments: [] }, chatKey: "chat-A" } });
  await settle();
  runFrames(1);
  expect(document.body.querySelector(".midturn.fil")).toBeNull(); // Classic's bubble, not Jarvis's
  expect(ghosts()).toBe(1);
  return waiting;
}
async function delivered() {
  mounted.push(mount(MidTurnBubble, { target: document.body, props: { delivered: { text: TEXT, after: "after its background step" } } }));
  await settle();
  runFrames();
}

describe("1311: Classic's follow-up flies as Jarvis's", () => {
  it("taken mid-flight: the delivered bubble flies on from where the ghost was", async () => {
    const waiting = await sendMidReply();
    clock += 100;
    runFrames(1);
    const before = ghostY();
    unmount(waiting);
    expect(ghosts()).toBe(0);
    await delivered();
    expect(ghosts()).toBe(1);
    const node = document.body.querySelector<HTMLElement>('[data-midturn="delivered"] .mt-bubble')!;
    expect(node.style.opacity).toBe("0");
    expect(ghostY()).toBeLessThanOrEqual(before);
    clock += TOTAL_MS;
    runFrames();
    expect(ghosts()).toBe(0);
    expect(node.style.opacity).toBe("");
  });

  it("taken after it landed: no second flight — it brightens from the dim (item 1084)", async () => {
    const anim = vi.fn(() => ({ finished: Promise.resolve(), cancel() {} }) as unknown as Animation);
    (HTMLElement.prototype as unknown as { animate: unknown }).animate = anim;
    const waiting = await sendMidReply();
    clock += TOTAL_MS + 10;
    runFrames();
    unmount(waiting);
    await delivered();
    expect(ghosts()).toBe(0);
    expect(anim).toHaveBeenCalled();
  });

  it("Send now's landing (item 547): the delivered bubble flies from the waiting bubble's place", async () => {
    flying[9] = true;
    trackFlight(9, TEXT, document.body);
    flightLeft(9, false, () => {});
    await delivered();
    expect(ghosts()).toBe(1);
  });
});
