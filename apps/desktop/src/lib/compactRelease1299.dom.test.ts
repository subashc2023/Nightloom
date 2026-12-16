// @vitest-environment happy-dom
/*
 * Item 1299, full review 2026-12-16 (mac-ui #2, #3): the REAL Composer, mounted as sendWait1262 does. A Send while
 * the chat compacts waits in the queue with its line; when the compaction lands that message goes — and only it:
 * a message already held ahead of it (by a Stop, by a wrap-up) is never sent unasked (practices §7).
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
// Pre-merge review 2026-12-16 (w-fr-mac must-fix): the compacted transcript's reload, where a test can switch chats.
const reloadMock = vi.hoisted(() => ({ fn: async (_chat: string): Promise<void> => {} }));
vi.mock("./autoCompact.svelte", async (orig) => ({ ...(await orig<typeof import("./autoCompact.svelte")>()), reloadChat: (c: string) => reloadMock.fn(c) }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { drafts, enqueueMessage, readDraft, setDraftText } = await import("./drafts.svelte");
const { compacting } = await import("./compactCc.svelte");
const Composer = (await import("./Composer.svelte")).default;

const CHAT = "chat-1299r";
let mounted: Record<string, unknown>[] = [];

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
}
const sentTexts = (): string[] => sendMock.fn.mock.calls.map((c) => String(c[0]));

beforeEach(() => {
  localStorage.clear();
  for (const k of Object.keys(drafts)) delete drafts[k];
  for (const k of Object.keys(compacting)) delete compacting[k];
  app.activeSessionId = CHAT;
  app.connecting = false;
  app.connection = { engine: "claude-code" } as never;
  app.busy = false;
  app.error = null;
  app.toasts = [];
  app.events = [];
  app.limitPause = null;
  document.body.innerHTML = "";
  sendMock.fn.mockReset();
  reloadMock.fn = async () => {};
  // The message's turn starts and runs: nothing else leaves behind it (the turn's end would drain, by its own rule).
  sendMock.fn.mockImplementation(async () => {
    app.busy = true;
  });
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  for (const k of Object.keys(compacting)) delete compacting[k];
});

describe("1299: a message sent while the chat compacts", () => {
  it("waits with its line, then goes when the compaction lands", async () => {
    mounted.push(mount(Composer, { target: document.body, props: {} as never }));
    compacting[CHAT] = { stage: "running", message: "" } as never;
    setDraftText(CHAT, "after the summary");
    await settle();
    document.querySelector<HTMLButtonElement>("button.send")!.click();
    await settle();
    expect(sendMock.fn).not.toHaveBeenCalled();
    expect(readDraft(CHAT).queue.map((q) => [q.text, q.compactWait ?? false])).toEqual([["after the summary", true]]);
    compacting[CHAT] = { stage: "done", message: "" } as never;
    await settle();
    expect(sentTexts()).toEqual(["after the summary"]);
  });

  it("sends only what the compaction held — never a message held ahead of it", async () => {
    // A message already held in this chat (a Stop's hold, a wrap-up's), then his Send during the compaction.
    enqueueMessage(CHAT, "held by his Stop", []);
    mounted.push(mount(Composer, { target: document.body, props: {} as never }));
    compacting[CHAT] = { stage: "running", message: "" } as never;
    setDraftText(CHAT, "sent while it compacted");
    await settle();
    document.querySelector<HTMLButtonElement>("button.send")!.click();
    await settle();
    expect(sendMock.fn).not.toHaveBeenCalled();
    compacting[CHAT] = { stage: "failed", message: "" } as never;
    await settle();
    expect(sentTexts()).toEqual(["sent while it compacted"]);
    expect(readDraft(CHAT).queue.map((q) => q.text)).toEqual(["held by his Stop"]);
  });

  it("a chat switch while the compacted transcript reloads never sends the other chat's held row", async () => {
    const OTHER = "chat-1299r-other";
    enqueueMessage(OTHER, "the other chat's held row", []);
    mounted.push(mount(Composer, { target: document.body, props: {} as never }));
    compacting[CHAT] = { stage: "running", message: "" } as never;
    setDraftText(CHAT, "sent while it compacted");
    await settle();
    document.querySelector<HTMLButtonElement>("button.send")!.click();
    await settle();
    expect(sendMock.fn).not.toHaveBeenCalled();
    // He switches chats while the reload is in flight.
    reloadMock.fn = async () => {
      app.activeSessionId = OTHER;
    };
    compacting[CHAT] = { stage: "done", message: "" } as never;
    await settle();
    expect(sentTexts()).toEqual([]);
    expect(readDraft(OTHER).queue.map((q) => q.text)).toEqual(["the other chat's held row"]);
    // His compaction-held message is kept, still marked, for when the chat is shown again.
    expect(readDraft(CHAT).queue.map((q) => [q.text, q.compactWait ?? false])).toEqual([["sent while it compacted", true]]);
    // Back on the chat: it goes then.
    reloadMock.fn = async () => {};
    app.activeSessionId = CHAT;
    await settle();
    await vi.waitFor(() => expect(sentTexts()).toEqual(["sent while it compacted"]));
  });

  it("a compaction that ends with nothing it held sends nothing", async () => {
    enqueueMessage(CHAT, "held by his Stop", []);
    mounted.push(mount(Composer, { target: document.body, props: {} as never }));
    compacting[CHAT] = { stage: "running", message: "" } as never;
    await settle();
    compacting[CHAT] = { stage: "done", message: "" } as never;
    await settle();
    expect(sendMock.fn).not.toHaveBeenCalled();
  });
});
