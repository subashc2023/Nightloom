// @vitest-environment happy-dom
/*
 * Item 1272 (his report, 8:40 PM Dec 14): Send now on two queued aside messages stopped the running answer (it had
 * run tools, no text) and then the first queued message 1.5 s in; the reply to the second had seen neither — an
 * exchange with no answer text was left out of the thread the next question carries. Now:
 * - a stopped (or failed) exchange with no text keeps its question in what is carried, its answer said to be missing;
 * - a pinned thread continuing its own session sends those questions as `unheard`, for the backend's presence check;
 * - a stopped answer is drawn under its model, never "aside".
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  askAside: vi.fn(async () => ({
    answer: "an answer",
    cost_usd: 0,
    cache_read: 10,
    is_error: false,
    notices: [],
    model: "claude-opus-5",
    input_tokens: 10,
    output_tokens: 3,
  })),
  cancelAside: vi.fn(async () => null),
}));

await import("./asides.svelte");
const api = await import("./api");
const { app, followUpAside } = await import("./state.svelte");
const { asideParentOf, asideForkCarry } = await import("./state/asides.svelte");
const { asideEvents } = await import("./asideTranscript");
const { carriedExchanges, possiblyUnheard, STOPPED_NO_REPLY, FAILED_NO_REPLY } = await import("./asideStopped");

const CHAT = "chat-1272";
let seqs = 127_200;
const done = (q: string, a: string) => ({ seq: ++seqs, question: q, partial: a, answer: a, error: null, cancelled: false, cacheRead: 0, startedAt: 1 });
const stopped = (q: string, partial = "") => ({ seq: ++seqs, question: q, partial, answer: null, error: null, cancelled: true, cacheRead: 0, startedAt: 1 });
const lastCall = () => vi.mocked(api.askAside).mock.calls.at(-1)!;

beforeEach(() => {
  localStorage.clear();
  vi.mocked(api.askAside).mockClear();
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = [];
  app.toasts = [];
});
afterEach(() => {
  app.asides = [];
  app.connection = null;
});

describe("1272: which exchanges a thread carries", () => {
  it("keeps a stopped or failed exchange with no text, question and all; never a live one", () => {
    const turns = [
      done("q1", "a1"),
      stopped("the long one"),
      { ...done("q3", ""), answer: null, partial: "", error: "boom" },
      stopped("cut mid-text", "half"),
      { ...done("live", ""), answer: null, partial: "" },
    ];
    expect(carriedExchanges(turns, "(attachments)")).toEqual([
      { question: "q1", answer: "a1" },
      { question: "the long one", answer: STOPPED_NO_REPLY },
      { question: "q3", answer: FAILED_NO_REPLY },
      { question: "cut mid-text", answer: "half" },
    ]);
    // Only those with no text and words may be missing from a session.
    expect(possiblyUnheard(turns)).toEqual(["the long one", "q3"]);
    expect(possiblyUnheard([stopped("  ")])).toEqual([]);
  });
});

describe("1272: Send now never drops a message's context", () => {
  it("unpinned or re-forked: the stopped questions ride in the carried thread", async () => {
    app.asides = [{ id: 71, uid: "uid-1272a", quote: null, draft: false, anchor: null, turns: [done("q1", "a1"), stopped("THE-LONG-ONE"), stopped("THE-FIRST-QUEUED")] } as never];
    const a = app.asides[0]!;
    await followUpAside("one way of doing it?", a);
    const [sent, , wire] = lastCall();
    expect(sent).toContain("THE-LONG-ONE");
    expect(sent).toContain("THE-FIRST-QUEUED");
    expect(sent.indexOf("THE-LONG-ONE")).toBeLessThan(sent.indexOf("THE-FIRST-QUEUED"));
    expect(sent.indexOf("THE-FIRST-QUEUED")).toBeLessThan(sent.indexOf("one way of doing it?"));
    // The carry the backend falls back to holds them too.
    expect(wire!.pin?.carry).toContain("THE-FIRST-QUEUED");
    expect(wire!.pin?.unheard).toEqual(["THE-LONG-ONE", "THE-FIRST-QUEUED"]);
  });

  it("pinned on its own session: his words alone, the stopped questions named for the presence check", async () => {
    app.asides = [{ id: 72, uid: "uid-1272b", quote: null, draft: false, anchor: null, cli: { session: "aside-s1", baseSession: "chat-s", baseAt: "u9" }, turns: [done("q1", "a1"), stopped("THE-FIRST-QUEUED")] } as never];
    const a = app.asides[0]!;
    await followUpAside("and then?", a);
    const [sent, , wire] = lastCall();
    expect(sent).toBe("and then?");
    expect(wire!.pin?.session).toBe("aside-s1");
    expect(wire!.pin?.unheard).toEqual(["THE-FIRST-QUEUED"]);
  });

  it("nothing stopped: no unheard list", async () => {
    app.asides = [{ id: 73, uid: "uid-1272c", quote: null, draft: false, anchor: null, cli: { session: "aside-s2" }, turns: [done("q1", "a1")] } as never];
    await followUpAside("next", app.asides[0]!);
    expect(lastCall()[2]!.pin?.unheard).toBeUndefined();
  });

  it("a branch and a helper fork carry a stopped exchange too", () => {
    const p = { uid: "uid-p", quote: null, turns: [done("q1", "a1"), stopped("STOPPED-Q")] } as never;
    expect(JSON.stringify(asideParentOf(p))).toContain("STOPPED-Q");
    expect(asideForkCarry({ quote: null, turns: [done("q1", "a1"), stopped("STOPPED-Q")] } as never)).toContain("STOPPED-Q");
  });
});

describe("1272: a stopped answer names its model", () => {
  it("drawn under the model it asked, never 'aside'", () => {
    const t = { ...stopped("q", ""), segments: [{ kind: "text", text: "partial words" }], partial: "partial words" };
    const ev = asideEvents({ turns: [t] } as never, () => false, "claude-opus-5-5");
    const reply = ev.events.find((e) => e.event === "assistant_message") as { model: string } | undefined;
    expect(reply?.model).toBe("claude-opus-5-5");
    const withOwn = asideEvents({ turns: [{ ...t, model: "claude-sonnet-5" }] } as never, () => false, "claude-opus-5-5");
    expect((withOwn.events.find((e) => e.event === "assistant_message") as { model: string }).model).toBe("claude-sonnet-5");
  });
});
