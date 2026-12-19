// @vitest-environment happy-dom
/*
 * Item 1340b (his words, 2026-12-18 4:02 PM: "bro why the fuck is this shit still flying veerywehre bro" — the card sat
 * over the Context column's Plan use; 1328: it covered the note's Save; 1340: it bounced between heights). Blocker
 * 2762's default: the REAL LeftItCard, a kept-warm chat's card, in a laid-out window at his sizes (1512×982 and
 * 1728×1117): (a) never over the Context column or a full-window panel, (b) a bar in its place makes it the tab
 * strip's chip, not a lifted card, (c) ten page mutations do not move it.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock("./keepWarm.svelte", async (orig) => ({ ...(await orig<typeof import("./keepWarm.svelte")>()), loadAllKeepWarm: async () => {} }));
vi.mock("./leftBehind.svelte", async (orig) => ({ ...(await orig<typeof import("./leftBehind.svelte")>()), refreshLeftBehind: async () => {} }));

await import("./asides.svelte");
const { keepWarm } = await import("./keepWarm.svelte");
const { CARD_DELAY_MS } = await import("./leftBehind");
const LeftItCard = (await import("./LeftItCard.svelte")).default;

type R = { left: number; top: number; right: number; bottom: number };
const rect = (el: Element, r: () => R) => {
  (el as HTMLElement).getBoundingClientRect = () => {
    const b = r();
    return { ...b, x: b.left, y: b.top, width: b.right - b.left, height: b.bottom - b.top, toJSON() {} } as DOMRect;
  };
};
const hit = (a: R, b: R) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;

/** His window: the sidebar, one chat pane, the Context column (330 px) on the right, the composer at the pane's foot. */
function windowAt(W: number, H: number) {
  document.body.innerHTML = "";
  Object.defineProperty(window, "innerWidth", { value: W, configurable: true });
  Object.defineProperty(window, "innerHeight", { value: H, configurable: true });
  const strip = document.createElement("div");
  strip.innerHTML = `<span class="needs">2 need you</span><span class="left-chip-slot" data-left-chip-slot></span>`;
  const split = document.createElement("div");
  split.className = "split";
  const pane = document.createElement("section");
  pane.className = "pane";
  const composer = document.createElement("div");
  composer.className = "composer";
  composer.setAttribute("data-corner-avoid", "");
  pane.append(composer);
  const rail = document.createElement("aside");
  rail.className = "rail-col";
  split.append(pane, rail);
  const host = document.createElement("div");
  document.body.append(strip, split, host);
  const railW = 330;
  const paneBox = { left: 260, top: 40, right: W - railW, bottom: H };
  const railBox = { left: W - railW, top: 40, right: W, bottom: H };
  let composerH = 150;
  rect(pane, () => paneBox);
  rect(rail, () => railBox);
  rect(composer, () => ({ left: paneBox.left + 20, top: H - composerH, right: paneBox.right - 20, bottom: H - 10 }));
  return { host, rail, railBox, paneBox, setComposerH: (h: number) => (composerH = h) };
}

let root: ReturnType<typeof mount> | null = null;
async function open(host: HTMLElement) {
  root = mount(LeftItCard, { target: host });
  flushSync();
  await vi.advanceTimersByTimeAsync(CARD_DELAY_MS + 50);
  flushSync();
  await tick();
  await vi.advanceTimersByTimeAsync(200);
  flushSync();
}
const placed = (): R | null => {
  const el = document.querySelector<HTMLElement>("[data-left-place]");
  if (!el || !el.style.left || !el.style.top) return null;
  const left = parseFloat(el.style.left);
  const top = parseFloat(el.style.top);
  return { left, top, right: left + 300, bottom: top + 132 };
};

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"] });
  vi.setSystemTime(new Date("2026-12-18T23:00:00Z"));
  document.hasFocus = () => true;
  const now = Date.now();
  keepWarm.byChat = {
    "chat-warm": {
      chat: "chat-warm",
      mode: "on",
      scheduled: true,
      warm_until_ms: now + 3_600_000,
      touched_ms: now - 60_000,
      next_ping_ms: now + 240_000,
      why: null,
      spent: { pings: 2, cache_read: 0, cache_write: 0, output: 0, cost_usd: 0.4 },
      policy: { every_ms: 270_000, cap_ms: 7_200_000, min_context: 0 },
    } as never,
  };
});
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
  vi.useRealTimers();
});

for (const [W, H] of [
  [1512, 982],
  [1728, 1117],
] as const) {
  describe(`1340b at ${W}×${H}`, () => {
    it("(a) sits in the chat column's bottom-right above the composer, never over the Context column", async () => {
      const w = windowAt(W, H);
      await open(w.host);
      const r = placed();
      expect(r, "the card has a fixed place").not.toBeNull();
      expect(hit(r!, w.railBox), `card ${JSON.stringify(r)} vs Context column ${JSON.stringify(w.railBox)}`).toBe(false);
      expect(r!.right).toBe(w.paneBox.right - 12);
      expect(r!.bottom).toBe(H - 150 - 12);
      console.log(`1340b ${W}x${H}: card at left ${r!.left}, top ${r!.top}, right ${r!.right}, bottom ${r!.bottom}; Context column from x=${w.railBox.left}`);
    });

    it("(a) with the Context panel open over the window it is a chip, not over the panel", async () => {
      const w = windowAt(W, H);
      const overlay = document.createElement("div");
      overlay.className = "settings-overlay";
      rect(overlay, () => ({ left: 0, top: 0, right: W, bottom: H }));
      document.body.append(overlay);
      await open(w.host);
      expect(placed()).toBeNull();
      expect(document.querySelector("[data-left-chip-slot] [data-left-chip]")).toBeTruthy();
    });

    it("(b) a bar in its place makes it the tab strip's chip, not a lifted card; the chip opens the same card", async () => {
      const w = windowAt(W, H);
      const save = document.createElement("div");
      save.setAttribute("data-corner-avoid", "");
      rect(save, () => ({ left: w.paneBox.right - 200, top: H - 230, right: w.paneBox.right - 20, bottom: H - 160 }));
      document.body.append(save);
      await open(w.host);
      expect(placed(), "no card in the corner").toBeNull();
      const chip = document.querySelector<HTMLElement>("[data-left-chip-slot] [data-left-chip]");
      expect(chip?.textContent).toContain("Kept warm");
      chip!.click();
      flushSync();
      const pop = document.querySelector("[data-left-pop]");
      expect(pop?.textContent).toContain("Stop keeping warm");
      expect(pop?.textContent).toContain("Not now");
    });

    it("(c) ten mutations (the composer growing and shrinking, streaming text) never move it", async () => {
      const w = windowAt(W, H);
      await open(w.host);
      const first = placed();
      expect(first).not.toBeNull();
      const seen = new Set<string>();
      for (let i = 0; i < 10; i++) {
        w.setComposerH(150 - (i % 3) * 20);
        const p = document.createElement("p");
        p.className = `stream-${i}`;
        document.body.append(p);
        await vi.advanceTimersByTimeAsync(200);
        flushSync();
        seen.add(JSON.stringify(placed()));
      }
      expect([...seen]).toEqual([JSON.stringify(first)]);
    });
  });
}
