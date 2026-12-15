// @vitest-environment happy-dom
/*
 * Item 1282 (2026-12-14, load ~200): in the BlueDot chat he stopped a reply mid-way with a message ("dont"), got its
 * answer, then sent "i can do it myself bro" — the stopped reply, his message and its answer left the screen. The
 * turn's-end read had been refused (the log's lock held), so the finished turn stood on screen only as its ghost, and
 * his next Send dropped the ghost twice over: his early-drawn message (1262) counted as "the record landed", and a new
 * live reply dropped any ghost. Here the same sequence, with the read never landing until the end.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
};
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const Transcript = (await import("./Transcript.svelte")).default;
const TranscriptClassic = (await import("./TranscriptClassic.svelte")).default;

const CHAT = "chat-1282";
const STOPPED = "Basis was my word for how each number was worked out";
const ANSWER = "Okay, I've left the spreadsheet as it is";
const at = (s: number) => `2026-12-15T06:3${s}:00Z`;
const BEFORE = [
  { event: "session_created", id: CHAT, at: at(0) },
  { event: "user_message", text: "make the budget", at: at(0) },
  { event: "assistant_message", blocks: [{ type: "text", text: "Here it is." }], model: "claude-opus-5", at: at(1) },
] as never[];
const BASIS = { event: "user_message", text: 'why are you saying "basis"', at: at(5) } as never;
const MYSELF = { event: "user_message", text: "i can do it myself bro", at: at(7) } as never;
const RECORD = [
  { event: "assistant_message", blocks: [{ type: "text", text: STOPPED }], model: "claude-opus-5", at: at(7) },
  { event: "user_message", text: "dont ", at: at(7) },
  { event: "assistant_message", blocks: [{ type: "text", text: ANSWER }], model: "claude-opus-5", at: at(7) },
] as never[];

const mounted: ReturnType<typeof mount>[] = [];
afterEach(() => {
  for (const m of mounted.splice(0)) unmount(m);
  document.body.innerHTML = "";
  app.live = null;
  app.busy = false;
  app.events = [];
});

async function settle(): Promise<void> {
  flushSync();
  await tick();
  flushSync();
}

for (const [look, C] of [
  ["Jarvis", Transcript],
  ["Classic", TranscriptClassic],
] as const) {
  describe(`1282 (${look}): a finished turn whose record has not landed survives his next Send`, () => {
    it("stays on screen through the next turn, and leaves only when a read holds it", async () => {
      app.activeSessionId = CHAT;
      app.connection = { engine: "claude-code" } as never;
      app.events = [...BEFORE, BASIS];
      const host = document.createElement("div");
      document.body.appendChild(host);
      mounted.push(mount(C, { target: host, props: {} }));
      // The turn streams: the reply, his mid-reply message (a notice), its answer.
      app.live = {
        segments: [
          { kind: "text", text: STOPPED, ended: true },
          { kind: "notice", text: "dont ", delivered: { text: "dont ", after: "" } },
          { kind: "text", text: ANSWER },
        ],
      };
      app.busy = true;
      await settle();
      expect(host.textContent).toContain(ANSWER);
      // The turn ends; its read is refused (nothing replaces app.events) — the ghost stands.
      app.live = null;
      app.busy = false;
      await settle();
      expect(host.textContent).toContain(STOPPED);
      expect(host.textContent).toContain(ANSWER);
      // His next Send: his message drawn at once (1262), then the new turn's live reply.
      app.events = [...app.events, MYSELF];
      await settle();
      expect(host.textContent).toContain(ANSWER);
      app.live = { segments: [] };
      app.busy = true;
      await settle();
      expect(host.textContent).toContain(STOPPED);
      expect(host.textContent).toContain(ANSWER);
      expect(host.querySelectorAll("[data-held-reply]")).toHaveLength(1);
      // That turn ends too and its read lands: the whole log, the held reply gone, its record in its place.
      app.live = null;
      app.busy = false;
      app.events = [
        ...BEFORE,
        BASIS,
        ...RECORD,
        MYSELF,
        { event: "assistant_message", blocks: [{ type: "text", text: "Got it." }], model: "claude-opus-5", at: at(9) } as never,
      ];
      await settle();
      expect(host.querySelectorAll("[data-held-reply]")).toHaveLength(0);
      expect(host.textContent).toContain(STOPPED);
      expect(host.textContent).toContain(ANSWER);
      expect(host.textContent).toContain("Got it.");
    });

    it("another chat on screen drops what was held", async () => {
      app.activeSessionId = CHAT;
      app.connection = { engine: "claude-code" } as never;
      app.events = [...BEFORE, BASIS];
      const host = document.createElement("div");
      document.body.appendChild(host);
      mounted.push(mount(C, { target: host, props: {} }));
      app.live = { segments: [{ kind: "text", text: STOPPED }] };
      app.busy = true;
      await settle();
      app.live = null;
      app.busy = false;
      await settle();
      app.events = [...app.events, MYSELF];
      app.live = { segments: [] };
      app.busy = true;
      await settle();
      expect(host.querySelectorAll("[data-held-reply]")).toHaveLength(1);
      app.live = null;
      app.busy = false;
      app.activeSessionId = "another-chat";
      app.events = [...BEFORE];
      await settle();
      expect(host.querySelectorAll("[data-held-reply]")).toHaveLength(0);
      expect(host.textContent).not.toContain(STOPPED);
    });
  });
}
