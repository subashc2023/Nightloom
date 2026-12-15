// @vitest-environment happy-dom
/*
 * Item 1279 (his "What the fuck happened to my side, bro?"): a running aside tab went blank but for its header until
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
const ProviderRail = (await import("./ProviderRail.svelte")).default;
const { shownAside, holdKey } = await import("./asideHold");
const { redrawOnError } = await import("./errorWatch.svelte");

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1279";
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

describe("1279: an aside view never blanks on a null for a tick", () => {
  it("shownAside keeps the last thread for the same key until the null is gone", () => {
    const a = { id: 1 };
    const k = holdKey(CHAT, 1);
    expect(shownAside(a, null, k, false)).toBe(a);
    expect(shownAside(null, { key: k, value: a }, k, false)).toBe(a);
    expect(shownAside(null, { key: k, value: a }, k, true)).toBeNull();
    expect(shownAside(null, { key: holdKey(CHAT, 2), value: a }, k, false)).toBeNull();
  });

  it("redrawOnError draws again next frame, backs off, and logs a lasting fault only a few times", () => {
    const waits: number[] = [];
    let resets = 0;
    const on = redrawOnError("test", (fn, ms) => {
      waits.push(ms);
      fn();
    });
    for (let i = 0; i < 12; i++) on(new Error("boom"), () => resets++);
    expect(resets).toBe(12);
    expect(waits[0]).toBe(16);
    expect(waits[waits.length - 1]).toBe(5000);
  });

  it("the aside tab keeps its thread through a null tick, and shows the hint only once the thread is really gone", async () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    mounted.push(mount(AsideView, { target: host, props: { session: CHAT, thread: 1279 } }));
    await settle();
    expect(host.querySelector(".user-bubble"), "the thread is drawn").toBeTruthy();

    // The store reads null for a tick (a list swapped mid-flush), then comes back.
    const keep = app.asides;
    app.asides = [];
    flushSync();
    expect(host.querySelector(".aside-view-hint"), "no blank page on a null tick").toBeNull();
    expect(host.querySelector(".user-bubble"), "the last thread stays drawn").toBeTruthy();
    app.asides = keep;
    await settle();
    await frame();
    await settle();
    expect(host.querySelector(".user-bubble"), "still drawn after the null").toBeTruthy();
    expect(host.querySelector(".aside-view-hint")).toBeNull();

    // A null that lasts past a frame is the thread gone: the hint, as item 704 has it.
    app.asides = [];
    await settle();
    await frame();
    await settle();
    expect(host.querySelector(".aside-view-hint"), "a thread really gone shows the hint").toBeTruthy();
  });

  it("the rail's ProviderRail survives its aside going null while its aside branch is drawn", async () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const errors: unknown[] = [];
    const onErr = (e: ErrorEvent) => errors.push(e.error ?? e.message);
    addEventListener("error", onErr);
    try {
      mounted.push(
        mount(ProviderRail, {
          target: host,
          props: {
            get aside() {
              return app.asides[0] ?? null;
            },
            asideChat: CHAT,
          },
        }),
      );
      await settle();
      expect(host.querySelector('[data-aside-own="model"]'), "the aside's model section is drawn").toBeTruthy();
      expect(() => {
        app.asides = [];
        flushSync();
      }).not.toThrow();
      await settle();
      expect(errors).toEqual([]);
      expect(host.querySelector('[data-aside-own="model"]'), "the section leaves with its aside").toBeNull();
    } finally {
      removeEventListener("error", onErr);
    }
  });
});
