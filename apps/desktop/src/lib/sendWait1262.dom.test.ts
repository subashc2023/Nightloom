// @vitest-environment happy-dom
/*
 * Item 1262 (his words: "i jus sent a msg so why tf is send jus haing a circle drawn aroudn it / and my msg didnt send /
 * for like 5 seconds"). The REAL Composer, mounted as edges1160 does, with the host's `send` stood in for by one
 * that holds while a reconnect runs (as `sendAgent`'s `layersBeforeTurn` did for 10.3 s on a just-updated CLI). Past
 * a second the box says why in words; the line goes when the turn starts.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
const sendMock = vi.hoisted(() => ({ fn: vi.fn() }));
vi.mock("./state.svelte", async (orig) => ({ ...(await orig<typeof import("./state.svelte")>()), send: (...a: unknown[]) => sendMock.fn(...a) }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { drafts, setDraftText } = await import("./drafts.svelte");
const Composer = (await import("./Composer.svelte")).default;

const CHAT = "chat-1262";
let mounted: Record<string, unknown>[] = [];

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
}
const waitLine = (): string | null => document.querySelector(".send-wait")?.textContent ?? null;

beforeEach(() => {
  localStorage.clear();
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.activeSessionId = CHAT;
  app.connecting = false;
  app.connection = { engine: "claude-code" } as never;
  app.busy = false;
  app.error = null;
  app.toasts = [];
  app.events = [];
  document.body.innerHTML = "";
  sendMock.fn.mockReset();
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
});

describe("1262: a Send held before its turn says why in words", () => {
  it("names the reconnect past a second, and goes when the turn starts", async () => {
    let release!: () => void;
    sendMock.fn.mockImplementation(async () => {
      app.connecting = true;
      await new Promise<void>((r) => (release = r));
      app.connecting = false;
      app.busy = true;
    });
    mounted.push(mount(Composer, { target: document.body, props: {} as never }));
    setDraftText(CHAT, "hello");
    await settle();
    document.querySelector<HTMLButtonElement>("button.send")!.click();
    await settle();
    expect(sendMock.fn).toHaveBeenCalledTimes(1);
    // Under a second: the ring alone (most connects take ~25 ms).
    expect(waitLine()).toBeNull();
    await new Promise((r) => setTimeout(r, 1300));
    await settle();
    expect(waitLine()).toMatch(/Reconnecting before your message goes — 1 s/);
    release();
    await settle();
    expect(waitLine()).toBeNull();
  });
});
