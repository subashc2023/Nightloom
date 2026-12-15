// @vitest-environment happy-dom
/*
 * Item 1273 (his "Can this not be fixed? Why did you stop it?"): a message sent while a pinned aside answers joins
 * that answer on its own session's stdin, as the chat's turn takes one — during a tool call or after text; two go in
 * order; Send now is Claude Code's own send now (never a Stop). What joined is drawn in place, kept, and carried.
 */
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  injectMessage: vi.fn(async () => true),
  sendNowInjected: vi.fn(async () => "sent"),
  cancelAside: vi.fn(async () => null),
}));

const api = await import("./api");
const { asideTurnEvent } = await import("./state/asides.svelte");
const { injectIntoAside, asideJoinNow } = await import("./state/queue.svelte");
const { enqueueMessage, readDraft } = await import("./drafts.svelte");
const { asideEvents } = await import("./asideTranscript");
const { carriedExchanges } = await import("./asideStopped");
const { storeSegs } = await import("./asides");

const KEY = "aside-box-1273";
const live = (seq: number) => ({ seq, question: "first", partial: "", answer: null, error: null, cancelled: false, cacheRead: 0, startedAt: 1, pinned: true }) as never as import("./state.svelte").AsideTurn;

beforeEach(() => {
  vi.mocked(api.injectMessage).mockClear();
  vi.mocked(api.sendNowInjected).mockClear();
  vi.mocked(api.cancelAside).mockClear();
});

describe("1273: a pinned aside's answer takes his message as it runs", () => {
  it("joins during a tool call: handed in under the aside's turn key, drawn after the call, the row leaves", async () => {
    const t = live(901);
    asideTurnEvent(t, { type: "tool_call", id: "c1", name: "Bash", input: { command: "ls" } } as never);
    const q = enqueueMessage(KEY, "and also this", []);
    expect(await injectIntoAside(KEY, q, () => t)).toBe(true);
    const [turn, id, text] = vi.mocked(api.injectMessage).mock.calls.at(-1)!;
    expect(turn).toBe("aside-901");
    expect(text).toBe("and also this");
    expect(readDraft(KEY).queue.find((r) => r.id === q.id)?.inject?.turn).toBe("aside-901");
    asideTurnEvent(t, { type: "message_delivered", id, text: "and also this", after: "after Bash" } as never);
    expect(readDraft(KEY).queue.find((r) => r.id === q.id)).toBeUndefined();
    expect(t.segments!.map((s) => s.kind)).toEqual(["tool", "notice"]);
    // Carried with its question, so a re-made thread still has it.
    expect(carriedExchanges([{ ...t, partial: "done", answer: "done" }], "")[0]!.question).toContain("and also this");
  });

  it("joins after text: the reply so far, his message, then the rest — drawn and kept in that order", () => {
    const t = live(902);
    asideTurnEvent(t, { type: "text_delta", text: "So far. " } as never);
    asideTurnEvent(t, { type: "message_delivered", id: "x", text: "wait, one more thing", after: "mid-reply" } as never);
    asideTurnEvent(t, { type: "text_delta", text: "Then more." } as never);
    t.answer = t.partial;
    const ev = asideEvents({ turns: [t] } as never, () => false, "claude-opus-5-5").events.map((e) => e.event);
    expect(ev).toEqual(["user_message", "assistant_message", "user_message", "assistant_message"]);
    // Kept: the store holds his joined words whole.
    expect(JSON.stringify(storeSegs(t.segments, t.partial))).toContain("wait, one more thing");
  });

  it("two queued messages go in, in order", async () => {
    const t = live(903);
    const a = enqueueMessage(KEY, "one", []);
    const b = enqueueMessage(KEY, "two", []);
    await injectIntoAside(KEY, a, () => t);
    await injectIntoAside(KEY, b, () => t);
    expect(vi.mocked(api.injectMessage).mock.calls.slice(-2).map((c) => c[2])).toEqual(["one", "two"]);
  });

  it("Send now joins without stopping: Claude Code's own send now, no cancel", async () => {
    const t = live(904);
    const q = enqueueMessage(KEY, "now please", []);
    expect(await asideJoinNow(KEY, q.id, () => t)).toBe(true);
    expect(api.injectMessage).toHaveBeenCalled();
    expect(api.sendNowInjected).toHaveBeenCalledWith("aside-904", expect.any(String));
    expect(api.cancelAside).not.toHaveBeenCalled();
  });

  it("an unpinned (legacy) aside is not handed in: it keeps its queue", async () => {
    const t = { ...live(905), pinned: false } as never as import("./state.svelte").AsideTurn;
    const q = enqueueMessage(KEY, "later", []);
    expect(await injectIntoAside(KEY, q, () => t)).toBe(false);
    expect(api.injectMessage).not.toHaveBeenCalled();
  });
});
