// @vitest-environment happy-dom
/*
 * Item 1056, blocker 2392 (default "build it"): an aside predicts its own next prompt. Its fork's
 * `prompt_suggestion` comes back on `ask_aside`'s result; the aside's box shows it as the ghost line — never the
 * chat's — and a new question in the aside retires it.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
let nextSuggestion: string | null = "Show me the failing test";
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  askAside: vi.fn(async () => ({
    answer: "it is the cache",
    cost_usd: 0,
    cache_read: 10,
    is_error: false,
    notices: [],
    model: "claude-opus-5",
    input_tokens: 10,
    output_tokens: 3,
    suggestion: nextSuggestion,
  })),
  cancelAside: vi.fn(async () => null),
}));

await import("./asides.svelte");
const { app, followUpAside } = await import("./state.svelte");
const { drafts } = await import("./drafts.svelte");
const Composer = (await import("./Composer.svelte")).default;

let mounted: Record<string, unknown>[] = [];
async function box(props: Record<string, unknown>): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(Composer, { target: host, props: props as never }));
  flushSync();
  await tick();
  flushSync();
  return host;
}
const turn = (q: string, a: string) => ({ seq: 90_000 + q.length, question: q, partial: a, answer: a, error: null, cancelled: false, cacheRead: 0 });

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.activeSessionId = "chat-1056g";
  app.connection = { engine: "claude-code" } as never;
  app.events = [] as never;
  app.suggestion = null;
  nextSuggestion = "Show me the failing test";
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  app.connection = null;
  app.asides = [];
  app.suggestion = null;
});

describe("1056: the aside's own ghost line", () => {
  it("an answer's prediction lands on its thread; the next question retires it", async () => {
    app.asides = [{ id: 41, uid: "uid-g1", quote: null, draft: false, anchor: null, turns: [turn("why slow?", "cold cache")] } as never];
    const a = app.asides[0]!;
    await followUpAside("and now?", a);
    expect(a.suggestion).toBe("Show me the failing test");
    nextSuggestion = null;
    // An answer with no prediction: the old one is gone all the same (the question retired it).
    await followUpAside("ok", a);
    expect(a.turns).toHaveLength(3);
    expect(a.suggestion).toBeNull();
  });

  it("the aside's box shows the aside's prediction, the chat's box the chat's", async () => {
    app.suggestion = "the chat's guess";
    app.asides = [{ id: 42, uid: "uid-g2", quote: null, draft: false, anchor: null, turns: [turn("q", "a")], suggestion: "the aside's guess" } as never];
    const side = await box({ aside: app.asides[0] });
    expect(side.querySelector(".ghost-text")?.textContent).toBe("the aside's guess");
    const main = await box({});
    expect(main.querySelector(".ghost-text")?.textContent).toBe("the chat's guess");
  });

  it("an aside with no prediction of its own shows none (not the chat's)", async () => {
    app.suggestion = "the chat's guess";
    app.asides = [{ id: 43, uid: "uid-g3", quote: null, draft: false, anchor: null, turns: [turn("q", "a")] } as never];
    const side = await box({ aside: app.asides[0] });
    expect(side.querySelector(".ghost-text")).toBeNull();
  });
});
