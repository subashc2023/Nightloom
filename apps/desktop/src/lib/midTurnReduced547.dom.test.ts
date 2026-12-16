// @vitest-environment happy-dom
/*
 * Item 547 (980 fix): Send now under reduced motion sets no flight mark and nothing flies — in both looks, drawn by
 * mounting the real MidTurnBubble and pressing its Send now, not read as source text (item 980).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { drafts, enqueueMessage } = await import("./drafts.svelte");
const pb = await import("./pendingBubble.svelte");
const { layout } = await import("./layout.svelte");
const MidTurnBubble = (await import("./MidTurnBubble.svelte")).default;

const KEY = "chat-547-reduced";
const w = window as unknown as { __sendMotionReduce?: boolean };
let mounted: ReturnType<typeof mount>[] = [];

async function settle(): Promise<void> {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await tick();
  }
}
/** Mount a waiting row (a prompt waits on him, so its Send now answers in place) and press Send now. */
async function pressSendNow(): Promise<number> {
  const row = enqueueMessage(KEY, "go on", []);
  const m = mount(MidTurnBubble, { target: document.body, props: { row, chatKey: KEY, waiting: true } });
  mounted.push(m);
  await settle();
  const btn = document.querySelector<HTMLElement>('[data-mt="send-reply"]');
  expect(btn).not.toBeNull();
  btn!.click();
  await settle();
  return row.id;
}

beforeEach(() => {
  localStorage.clear();
  document.body.innerHTML = "";
  for (const k of Object.keys(drafts)) delete drafts[k];
  for (const k of Object.keys(pb.flying)) delete pb.flying[Number(k)];
  app.activeSessionId = KEY;
  app.connection = { engine: "claude-code" } as never;
  app.busy = true;
  app.parked = null;
  app.toasts = [];
});
afterEach(() => {
  for (const m of mounted) unmount(m);
  mounted = [];
  w.__sendMotionReduce = false;
  layout.value = "filament";
});

describe("547: reduced motion — Send now flies nothing", () => {
  for (const look of ["filament", "classic"] as const) {
    it(`${look}: no flight mark is set when reduced motion is on`, async () => {
      layout.value = look;
      w.__sendMotionReduce = true;
      const id = await pressSendNow();
      expect(pb.flying[id]).toBeUndefined();
    });
    it(`${look}: the mark is set when motion is allowed (the test can see a flight)`, async () => {
      layout.value = look;
      w.__sendMotionReduce = false;
      const id = await pressSendNow();
      expect(pb.flying[id]).toBe(true);
    });
  }
  it("a delivered bubble takes no landing under reduced motion (the landing stays unclaimed)", async () => {
    w.__sendMotionReduce = true;
    const row = enqueueMessage(KEY, "landed", []);
    pb.flying[row.id] = true;
    const el = document.body.appendChild(document.createElement("div"));
    el.getBoundingClientRect = () => ({ left: 1, top: 2, width: 300, height: 40 }) as DOMRect;
    pb.trackFlight(row.id, row.text, el);
    pb.flightLeft(row.id, false, () => {});
    const m = mount(MidTurnBubble, { target: document.body, props: { delivered: { text: "landed", after: "a step" }, chatKey: KEY } });
    mounted.push(m);
    await settle();
    await new Promise((r) => setTimeout(r, 80));
    expect(pb.hasMidLanding()).toBe(true);
  });
});
