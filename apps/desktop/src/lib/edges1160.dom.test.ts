// @vitest-environment happy-dom
/*
 * Item 1160 (edges of 1151's Add to reply, from the 1147+1151 review): the answered blocker is filed exactly once,
 * when the message that carries the answer actually goes. The REAL Composer, mounted (as asideSendNow1039 does),
 * with the host's `send` stood in for so a turn can fail and then go.
 */
import { afterEach, beforeEach, describe, expect, it, vi, type MockInstance } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
const sendMock = vi.hoisted(() => ({ fn: vi.fn() }));
vi.mock("./state.svelte", async (orig) => ({ ...(await orig<typeof import("./state.svelte")>()), send: (...a: unknown[]) => sendMock.fn(...a) }));

await import("./asides.svelte");
const { app, runDrainNow } = await import("./state.svelte");
const api = await import("./api");
const { drafts, readDraft, setDraftText } = await import("./drafts.svelte");
const { resetStagedForTest, stageAnswer, stagedIn } = await import("./stagedAnswers.svelte");
const Composer = (await import("./Composer.svelte")).default;

const CHAT = "chat-1160";
const FILE = { chat: CHAT, name: "A chat", project: "p1", projectName: "Proj" };
let mounted: Record<string, unknown>[] = [];
let filed: MockInstance<typeof api.askFileAnswer>;

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
}
function stage(): void {
  stageAnswer(CHAT, {
    whose: CHAT, index: 1, question: "Which?", options: ["A", "B"], answer: "A", picks: ["A"], other: "", notes: {}, files: [], file: FILE,
  });
}
function clickQueue(): void {
  const b = [...document.querySelectorAll<HTMLButtonElement>("button")].find((x) => x.textContent?.trim() === "Queue");
  if (!b) throw new Error("no queue button");
  b.click();
}
function clickSend(): void {
  const b = document.querySelector<HTMLButtonElement>("button.send");
  if (!b) throw new Error("no send button");
  b.click();
}

beforeEach(() => {
  localStorage.clear();
  for (const k of Object.keys(drafts)) delete drafts[k];
  resetStagedForTest();
  app.activeSessionId = CHAT;
  app.connecting = false;
  app.connection = { engine: "claude-code" } as never;
  app.busy = false;
  app.error = null;
  app.toasts = [];
  app.events = [];
  document.body.innerHTML = "";
  sendMock.fn.mockReset();
  filed = vi.spyOn(api, "askFileAnswer").mockResolvedValue({ id: "3001", file: "x" } as never);
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  filed.mockRestore();
});

describe("1160: the blocker is filed once, when the message goes", () => {
  it("a send that fails files nothing; the resend files it once", async () => {
    sendMock.fn.mockImplementationOnce(async () => void (app.error = "offline")).mockImplementationOnce(async () => void (app.error = null));
    mounted.push(mount(Composer, { target: document.body, props: {} as never }));
    setDraftText(CHAT, "hello");
    stage();
    await settle();
    clickSend();
    await settle();
    expect(sendMock.fn).toHaveBeenCalledTimes(1);
    expect(filed).not.toHaveBeenCalled();
    // The words are back in the box; sending again goes.
    app.error = null;
    expect(readDraft(CHAT).text).toContain("Which?");
    clickSend();
    await settle();
    expect(sendMock.fn).toHaveBeenCalledTimes(2);
    expect(filed).toHaveBeenCalledTimes(1);
  });

  it("a send that goes files once", async () => {
    sendMock.fn.mockImplementation(async () => void (app.error = null));
    mounted.push(mount(Composer, { target: document.body, props: {} as never }));
    setDraftText(CHAT, "hello");
    stage();
    await settle();
    clickSend();
    await settle();
    expect(stagedIn(CHAT)).toEqual([]);
    expect(filed).toHaveBeenCalledTimes(1);
  });

  it("queued behind a running turn: nothing filed at queue time; filed once when the row sends", async () => {
    sendMock.fn.mockImplementation(async () => void (app.error = null));
    app.busy = true;
    mounted.push(mount(Composer, { target: document.body, props: {} as never }));
    setDraftText(CHAT, "hello");
    stage();
    await settle();
    clickQueue();
    await settle();
    expect(drafts[CHAT]?.queue.length).toBe(1);
    expect(drafts[CHAT]?.queue[0]?.staged?.length).toBe(1);
    expect(filed).not.toHaveBeenCalled();
    // The turn ends: the row goes, and files then.
    app.busy = false;
    await runDrainNow();
    await settle();
    expect(sendMock.fn).toHaveBeenCalledTimes(1);
    expect(filed).toHaveBeenCalledTimes(1);
  });

  it("a queued row taken back files nothing", async () => {
    app.busy = true;
    mounted.push(mount(Composer, { target: document.body, props: {} as never }));
    setDraftText(CHAT, "hello");
    stage();
    await settle();
    clickQueue();
    await settle();
    expect(drafts[CHAT]?.queue.length).toBe(1);
    drafts[CHAT]!.queue = [];
    app.busy = false;
    await runDrainNow();
    await settle();
    expect(sendMock.fn).not.toHaveBeenCalled();
    expect(filed).not.toHaveBeenCalled();
  });

  it("a queued row that fails keeps its answers owed: the resend files them once", async () => {
    sendMock.fn.mockImplementationOnce(async () => void (app.error = "offline")).mockImplementationOnce(async () => void (app.error = null));
    app.busy = true;
    mounted.push(mount(Composer, { target: document.body, props: {} as never }));
    setDraftText(CHAT, "");
    stage();
    await settle();
    clickQueue();
    await settle();
    app.busy = false;
    await runDrainNow();
    await settle();
    expect(filed).not.toHaveBeenCalled();
    app.error = null;
    setDraftText(CHAT, "again");
    clickSend();
    await settle();
    expect(filed).toHaveBeenCalledTimes(1);
  });
});
