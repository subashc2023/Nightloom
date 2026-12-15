// @vitest-environment happy-dom
/*
 * Item 1286b (his bug, 2026-12-15): after his follow-up joins a reply that was only waiting on a background step,
 * "that first thinking block just immediately just spawns in". The thinking block's entrance (item 389) was decided
 * at the block's mount and only for a thinking still running then; a thinking whose words and next step came in
 * one burst (the reply takes his message at once, the Mac is loaded) mounted already closed and popped in. Now a
 * fresh thinking enters whether or not it has closed; a stale one (a chat opened on it) and a finished reply stay still.
 *
 * Mounts the REAL reply (Jarvis and Classic) and reads what is drawn: the entrance's overlay on the page and the
 * block's own inline motion (item 980: behaviour, not source text).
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

// Loaded first, as the app does (its module effect reads `app`).
await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { FRESH_MS } = await import("./thinkingArrival");
const { liveReplyProps } = await import("./thinkJoinProps1286b.svelte");
const Jarvis = (await import("./AssistantMessage.svelte")).default;
const Classic = (await import("./AssistantMessageClassic.svelte")).default;

const swallow = (e: PromiseRejectionEvent) => e.preventDefault?.();
let mounted: Record<string, unknown>[] = [];
beforeEach(() => {
  app.activeSessionId = "chat-A";
  document.body.innerHTML = "";
  window.addEventListener("unhandledrejection", swallow as never);
  // The entrance's first frame is painted at once; later frames are not needed to see it began.
  vi.stubGlobal("requestAnimationFrame", () => 1);
  vi.stubGlobal("cancelAnimationFrame", () => {});
  // Svelte's own transitions (not the entrance, which paints styles itself) run on a still animation: happy-dom's
  // rejects its `finished` when an unmount cancels it, an error that is not the reply's.
  vi.spyOn(Element.prototype, "animate").mockImplementation(
    () => ({ onfinish: null, playState: "running", effect: null, currentTime: 0, cancel() {}, finish() {} }) as never,
  );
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

let seq = 0;
/** A reply that ran a command in the background and said it would wait, then took his follow-up. */
function waitingReply(streaming = true) {
  const id = `toolu_${++seq}`;
  const p = liveReplyProps([
    { kind: "tool", call: { id, name: "Bash", input: { command: "label.py", run_in_background: true }, result: { content: "Command running in background", is_error: false } } },
    { kind: "text", text: "Waiting on the labeling run." },
    { kind: "notice", text: "his message", delivered: { text: "also check the counts", after: "after its reply ended" } },
  ] as never);
  p.streaming = streaming;
  return p;
}
const overlays = () => document.body.querySelectorAll("svg.think-arrival").length;
/** The newest thinking's block (Jarvis `.activity.trace`, Classic `.activity`). */
const lastBlock = () => {
  const all = document.body.querySelectorAll<HTMLElement>(".activity");
  return all[all.length - 1];
};

for (const [look, Comp] of [
  ["Jarvis", Jarvis],
  ["Classic", Classic],
] as const) {
  describe(`1286b ${look}: the first thinking after his follow-up enters`, () => {
    async function mountIt(p: ReturnType<typeof waitingReply>) {
      const target = document.createElement("div");
      document.body.appendChild(target);
      mounted.push(mount(Comp as never, { target, props: p }));
      await settle();
    }

    it("a thinking that arrived and closed in one burst still enters (it popped in before)", async () => {
      const p = waitingReply();
      await mountIt(p);
      expect(overlays()).toBe(0);
      // Its words and the reply's next words in one flush: closed before its block is drawn.
      p.segs.push({ kind: "thinking", text: "They want the counts too.", done: true, at: Date.now() } as never);
      p.segs.push({ kind: "text", text: "Checking the counts." } as never);
      await settle();
      expect(overlays()).toBe(1);
      expect(lastBlock().style.opacity).toBe("0"); // the block's first frame: hidden, about to drop in
    });

    it("a thinking still running when drawn enters, as before", async () => {
      const p = waitingReply();
      await mountIt(p);
      p.segs.push({ kind: "thinking", text: "They", done: false, at: Date.now() } as never);
      await settle();
      expect(overlays()).toBe(1);
    });

    it("an empty thinking the model kept to itself (the 'hidden' row), closed in the burst, enters too", async () => {
      const p = waitingReply();
      await mountIt(p);
      p.segs.push({ kind: "thinking", text: "", done: true, at: Date.now() } as never);
      p.segs.push({ kind: "text", text: "Checking." } as never);
      await settle();
      expect(overlays()).toBe(1);
    });

    it("a thinking later in a block, closed in a burst, enters on its own row", async () => {
      const p = waitingReply();
      await mountIt(p);
      p.segs.push({ kind: "thinking", text: "First.", done: true, at: Date.now() - 5_000 } as never);
      p.segs.push({ kind: "tool", call: { id: `toolu_${++seq}`, name: "Read", input: { file_path: "/tmp/a" }, result: { content: "x", is_error: false } } } as never);
      await settle();
      const before = overlays();
      p.segs.push({ kind: "thinking", text: "Second.", done: true, at: Date.now() } as never);
      p.segs.push({ kind: "text", text: "Done." } as never);
      await settle();
      expect(overlays()).toBe(before + 1);
    });

    it("controls: a stale thinking (the chat opened on it) and a finished reply stay still", async () => {
      const p = waitingReply();
      await mountIt(p);
      p.segs.push({ kind: "thinking", text: "Old.", done: true, at: Date.now() - FRESH_MS - 500 } as never);
      await settle();
      expect(overlays()).toBe(0);
      const q = waitingReply(false);
      q.segs.push({ kind: "thinking", text: "Recorded.", done: true, at: Date.now() } as never);
      await mountIt(q);
      expect(overlays()).toBe(0);
    });
  });
}
