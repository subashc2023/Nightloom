// @vitest-environment happy-dom
/*
 * Item 1277 (980 fix): in either rail look, the dial's row where "Hand-off line" stood is "Compaction" in a main chat and
 * absent in an aside (it never hands off) — drawn by mounting the real rail, not read as source text (item 980).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const RightRail = (await import("./RightRail.svelte")).default;
const RightRailClassic = (await import("./RightRailClassic.svelte")).default;

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1277";
const anAside = () =>
  ({ id: 1, uid: "uid-1277", quote: null, draft: false, anchor: null, model: "claude-opus-5", turns: [{ seq: 1, question: "q", partial: "a", answer: "a", error: null, cancelled: false, cacheRead: 0, startedAt: 1, model: "claude-opus-5", usage: { input_tokens: 10, output_tokens: 5 }, at: "1970-01-01T00:00:00.002Z" }] }) as never;

let mounted: ReturnType<typeof mount>[] = [];
async function settle(): Promise<void> {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await tick();
  }
}
beforeEach(() => {
  localStorage.clear();
  document.body.innerHTML = "";
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = [{ type: "session", sessionId: "s1" } as never, { type: "user", text: "hi" } as never, { type: "assistant", text: "yo", model: "claude-opus-5", usage: { input_tokens: 1000, output_tokens: 10 } } as never];
  app.busy = false;
  app.asides = [];
});
afterEach(() => {
  for (const m of mounted) unmount(m);
  mounted = [];
});

const labels = (host: HTMLElement) => [...host.querySelectorAll(".dk span")].map((s) => s.textContent);

for (const [name, Rail] of [["Jarvis", RightRail], ["Classic", RightRailClassic]] as const) {
  describe(`1277: the ${name} rail's compaction row`, () => {
    it("a main chat's dial has a Compaction row and no Hand-off line", async () => {
      const host = document.createElement("div");
      document.body.appendChild(host);
      mounted.push(mount(Rail, { target: host, props: { column: true } }));
      await settle();
      expect(labels(host)).toContain("Compaction");
      expect(labels(host)).not.toContain("Hand-off line");
    });
    it("an aside's dial has neither", async () => {
      app.asides = [anAside()];
      const host = document.createElement("div");
      document.body.appendChild(host);
      mounted.push(mount(Rail, { target: host, props: { column: true, aside: app.asides[0] as never, asideChat: CHAT } }));
      await settle();
      expect(host.querySelector(".dk"), "the dial's rows are drawn").toBeTruthy();
      expect(labels(host)).not.toContain("Compaction");
      expect(labels(host)).not.toContain("Hand-off line");
    });
  });
}
