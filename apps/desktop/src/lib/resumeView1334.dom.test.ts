// @vitest-environment happy-dom
/*
 * Item 1334 (his PoC 7 chat, 6:03 PM 2026-12-16: "why the fuck did it handoff"): a resume sent off screen, opened
 * mid-turn, showed the chat's birth banner ("Continued from … · HANDOFF.md") directly over the resume message, its
 * history hidden — it read as a hand-off. The banner stands only at the history's true top: the log's own
 * `session_created` line drawn first.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ =
    "macos";
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async () => Promise.reject(new Error("no backend")),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async () => () => {},
  emit: async () => {},
}));
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
};

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const Transcript = (await import("./Transcript.svelte")).default;
const TranscriptClassic = (await import("./TranscriptClassic.svelte")).default;

const CHAT = "chat-1334";
const born = {
  event: "session_created",
  id: CHAT,
  at: "2026-12-02T16:29:37Z",
  forked_from: { session: "old-1334", index: 259, reason: "handoff" },
};
const earlier = [
  { event: "user_message", text: "the plan", at: "2026-12-02T16:30:00Z" },
  {
    event: "assistant_message",
    blocks: [{ type: "text", text: "Here it is." }],
    model: "claude-opus-5",
    at: "2026-12-02T16:30:05Z",
  },
  { event: "turn_end", at: "2026-12-02T16:30:06Z" },
];
const resume = {
  event: "user_message",
  text: "Continue where you stopped.",
  at: "2026-12-17T02:03:29Z",
};

let mounted: ReturnType<typeof mount>[] = [];
async function draw(classic: boolean): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.appendChild(host);
  mounted.push(
    mount(classic ? TranscriptClassic : Transcript, {
      target: host,
      props: {},
    }),
  );
  for (let i = 0; i < 4; i++) {
    flushSync();
    await tick();
  }
  return host;
}

beforeEach(() => {
  localStorage.clear();
  document.body.innerHTML = "";
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.sessions = [
    { id: CHAT, title: "PoC 7", forked_from: born.forked_from } as never,
    { id: "old-1334", title: "PoC 6" } as never,
  ];
  app.live = null;
  app.busy = false;
});
afterEach(() => {
  for (const m of mounted) unmount(m);
  mounted = [];
  app.events = [];
  app.sessions = [];
});

describe("the birth banner stands only at the history's true top (item 1334)", () => {
  for (const classic of [false, true]) {
    const look = classic ? "Classic" : "Jarvis";
    it(`${look}: drawn over the whole chat`, async () => {
      app.events = [born, ...earlier, resume] as never[];
      const host = await draw(classic);
      expect(host.querySelector(".continued")?.textContent).toContain("PoC 6");
    });
    it(`${look}: never over a copy that holds only the resume message`, async () => {
      app.events = [resume] as never[];
      const host = await draw(classic);
      expect(host.querySelector(".continued")).toBeNull();
    });
  }
});
