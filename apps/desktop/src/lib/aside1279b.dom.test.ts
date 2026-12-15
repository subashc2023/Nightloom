// @vitest-environment happy-dom
/*
 * Item 1279b (the aside went blank AGAIN on 7aac1a6c): at 11:53 PM the window logged
 * `boundary aside tab thread: null is not an object (evaluating 's().model')` — mapped by a sourcemap build of
 * 7aac1a6c to AsideTranscript.svelte:104 (`aside.model` in `ev`), a stale read of the thread's prop gone null —
 * then `null is not an object (evaluating 't.b.error')` in Svelte's `invoke_error_boundary`, reached from the
 * transcript's teardown (`transcript/logic.svelte.ts` onDestroy reading `inPane` → the source → `aside.model`): a
 * throw from a teardown walked to a boundary already torn down, uncaught, and the flush died with the body undrawn.
 * These fail on 7aac1a6c and pass after.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ =
    "macos";
});
const logged: string[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args?: { text?: string }) => {
    if (cmd === "frontend_error_log" && args?.text) logged.push(args.text);
    return Promise.reject(new Error("no backend"));
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async () => () => {},
  emit: async () => {},
}));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const AsideView = (await import("./AsideView.svelte")).default;
const AsideTranscript = (await import("./AsideTranscript.svelte")).default;

const animate = Element.prototype.animate;
Element.prototype.animate = function (
  this: Element,
  ...a: Parameters<Element["animate"]>
) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1279b";
function running() {
  return {
    id: 1279,
    uid: "uid-1279b",
    quote: null,
    draft: false,
    anchor: null,
    model: "claude-opus-5",
    turns: [
      {
        seq: 127_901,
        question: "what is the step waiting on?",
        attachments: [],
        partial: "the build",
        answer: null,
        error: null,
        cancelled: false,
        cacheRead: 0,
        startedAt: 1,
        model: "claude-opus-5",
        usage: null,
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
const errors: unknown[] = [];
const onErr = (e: ErrorEvent) => errors.push(e.error ?? e.message);
const onRej = (e: PromiseRejectionEvent) => errors.push(e.reason);

beforeEach(() => {
  localStorage.clear();
  document.body.innerHTML = "";
  logged.length = 0;
  errors.length = 0;
  addEventListener("error", onErr);
  addEventListener("unhandledrejection", onRej);
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = [];
  app.busy = false;
  app.asides = [running()];
  app.tabs.floating = null;
});
afterEach(() => {
  for (const m of mounted) {
    try {
      unmount(m);
    } catch {
      /* the old code's teardown may throw; the assertions above say so */
    }
  }
  mounted = [];
  app.asides = [];
  removeEventListener("error", onErr);
  removeEventListener("unhandledrejection", onRej);
});

describe("1279b: the aside thread never throws on a null store", () => {
  it("AsideTranscript keeps drawing its last thread when its prop reads null, and tears down without a throw", async () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const m = mount(AsideTranscript, {
      target: host,
      props: {
        get aside() {
          return (app.asides[0] ?? null) as never;
        },
        open: true,
        owner: CHAT,
        frame: "full",
        scrollKey: "aside:1279b",
      },
    });
    mounted.push(m);
    await settle();
    expect(
      host.querySelector(".user-bubble"),
      "the thread is drawn",
    ).toBeTruthy();
    expect(() => {
      app.asides = [];
      flushSync();
    }, "a null prop is no throw").not.toThrow();
    await settle();
    expect(
      host.querySelector(".user-bubble"),
      "the last thread stays drawn",
    ).toBeTruthy();
    expect(() => unmount(m), "the teardown never throws").not.toThrow();
    mounted = [];
    await settle();
    expect(errors).toEqual([]);
  });

  it("the aside tab whose thread really goes swaps to its hint with no error and no boundary line", async () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    mounted.push(
      mount(AsideView, {
        target: host,
        props: { session: CHAT, thread: 1279 },
      }),
    );
    await settle();
    expect(host.querySelector(".user-bubble")).toBeTruthy();
    app.asides = [];
    await settle();
    await frame();
    await settle();
    await frame();
    expect(errors, "no uncaught error").toEqual([]);
    expect(
      logged.filter((l) =>
        /boundary|null is not an object|Cannot read/.test(l),
      ),
    ).toEqual([]);
  });

  it("a thread that throws while drawn shows the reloading line, never a blank body, and comes back", async () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    mounted.push(
      mount(AsideView, {
        target: host,
        props: { session: CHAT, thread: 1279 },
      }),
    );
    await settle();
    expect(host.querySelector(".user-bubble")).toBeTruthy();
    // A child that throws on read, inside the thread's boundary only: a turn (a class instance, so the store does
    // not proxy it) whose question throws once when the thread's projection reads it.
    let thrown = 0;
    class Bad {
      seq = 127_900;
      attachments = [];
      partial = "";
      answer = "earlier";
      error = null;
      cancelled = false;
      cacheRead = 0;
      startedAt = 0;
      model = "claude-opus-5";
      usage = null;
      at = "1970-01-01T00:00:00.001Z";
      get question(): string {
        // Only the thread's projection (`asideTranscript.ts`) faults; the header's label reads it safely.
        if (thrown < 1 && /asideTranscript/.test(new Error().stack ?? "")) {
          thrown++;
          throw new Error("boom 1279b");
        }
        return "earlier question";
      }
    }
    const t0 = (app.asides[0] as unknown as { turns: unknown[] }).turns;
    app.asides = [
      { ...(app.asides[0] as object), turns: [new Bad(), ...t0] } as never,
    ];
    let threw: unknown = null;
    try {
      flushSync();
    } catch (e) {
      threw = e;
    }
    await tick();
    flushSync();
    const body = host.querySelector(".aside-view-body");
    const reloading = host.querySelector(".aside-view-reloading");
    const thread = host.querySelector(".user-bubble");
    expect(thrown, "the fault fired").toBe(1);
    expect(threw, "the boundary caught it").toBeNull();
    expect(body, "the body is there").toBeTruthy();
    expect(
      reloading !== null || thread !== null,
      "never blank: the thread or the reloading line",
    ).toBe(true);
    await frame();
    await settle();
    expect(
      host.querySelector(".user-bubble"),
      "the thread is drawn again",
    ).toBeTruthy();
  });
});
