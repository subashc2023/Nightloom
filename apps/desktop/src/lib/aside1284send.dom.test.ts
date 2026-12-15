// @vitest-environment happy-dom
/*
 * Item 1284 (his "What the fuck happened to my side, bro?"): a running aside tab went blank but for its header until
 * he switched tabs and back. At 10:33 PM the window logged `null is not an object (evaluating 's().model')` (the
 * rail's ProviderRail, a stale `{#if aside}` branch) and `(evaluating 'n(b).session')` (App's rail column, a stale
 * `{#if railAsideTab}` branch): the aside read null for a tick, an effect threw, the failed flush left the view
 * undrawn. These guards reproduce the null-for-a-tick and fail if a view blanks or throws on it again.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
const logged: string[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args?: { text?: string }) => {
    if (cmd === "frontend_error_log" && args?.text) logged.push(args.text);
    return Promise.reject(new Error("no backend"));
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const AsideView = (await import("./AsideView.svelte")).default;
const { readDraft, setDraftText } = await import("./drafts.svelte");
const { asideDraftKey } = await import("./asides");

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1284";
function running() {
  return {
    id: 1279,
    uid: "uid-1279",
    quote: null,
    draft: false,
    anchor: null,
    model: "claude-opus-5",
    turns: [
      {
        seq: 127_900,
        question: "what is the step waiting on?",
        attachments: [],
        partial: "the build",
        answer: "the build",
        error: null,
        cancelled: false,
        cacheRead: 0,
        startedAt: 1,
        model: "claude-opus-5",
        usage: { input_tokens: 1, output_tokens: 1 },
        at: "1970-01-01T00:00:00.002Z",
      },
    ],
  } as never;
}

let mounted: ReturnType<typeof mount>[] = [];
async function settle(): Promise<void> {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await tick();
  }
  flushSync();
}
const frame = () => new Promise((r) => setTimeout(r, 60));

beforeEach(() => {
  localStorage.clear();
  document.body.innerHTML = "";
  logged.length = 0;
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = [];
  app.busy = false;
  app.asides = [running()];
  app.tabs.floating = null;
});
afterEach(() => {
  for (const m of mounted) unmount(m);
  mounted = [];
  app.asides = [];
});

describe("1284: Enter in a running pinned aside queues (or joins) as the chat's box does", () => {
  for (const [open, connected] of [[true, true], [false, true], [true, false], [false, false]] as const) {
    it(`queues his message while the answer waits on a step (${open ? "its chat open" : "another chat open"}${connected ? "" : ", the open chat's connection gone"})`, async () => {
      if (!connected) {
        app.connection = null;
        app.connecting = false;
      }
      const a = running() as unknown as { uid: string; turns: Record<string, unknown>[]; cli?: unknown };
      a.uid = `uid-1284-${open}-${connected}`;
      const t = a.turns[0]!;
      t.answer = null;
      t.pinned = true;
      a.cli = { session: "sess-1284" };
      t.startedAt = Date.now() - 170_000;
      t.heardAt = Date.now() - 160_000;
      t.segments = [{ kind: "tool", call: { id: "tu_1", name: "Bash", input: { command: "sleep 600", run_in_background: true }, result: "started" } }];
      if (!open) {
        app.activeSessionId = "another-chat";
        app.asides = [];
        const { asideStash } = await import("./state.svelte");
        asideStash.set(CHAT, [a as never]);
      } else app.asides = [a as never];
      const host = document.createElement("div");
      document.body.appendChild(host);
      mounted.push(mount(AsideView, { target: host, props: { session: CHAT, thread: 1279 } }));
      await settle();
      const key = asideDraftKey(a as never);
      setDraftText(key, "and also check the logs");
      await settle();
      const box = host.querySelector<HTMLElement>(".aside-view-foot textarea, .aside-view-foot [contenteditable=true]");
      expect(box, "the aside's box is drawn").toBeTruthy();
      expect((box as HTMLTextAreaElement).disabled ?? false, "the box is not locked").toBe(false);
      box!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
      await settle();
      await frame();
      await settle();
      expect(readDraft(key).queue.map((q) => q.text)).toEqual(["and also check the logs"]);
    });
  }
});
