import { beforeEach, describe, expect, it, vi } from "vitest";
/**
 * Item 1134 (his words: "why was this not able to send early? … i snt it before any output was generated"): in an
 * aside, a message sent before the answer has shown any text goes into that answer — it restarts with both
 * questions, in order, nothing lost and no queued row. Once text has arrived it queues as before (with Send now).
 */
import { app, askAside, asideAsking, asideTurnEvent, draftAside, followUpAside, type Aside } from "./state.svelte";
import { asideRestartable, joinAsideAsking, joinAsideQuestions } from "./state/asides.svelte";
import "./asides.svelte";
import * as api from "./api";
import type { Attachment } from "./types";

// An answer that never ends until the test says so: the exchange stays "asking".
const pending = new Map<number, (v: unknown) => void>();
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  askAside: vi.fn((_text: string, seq: number) => new Promise((res) => pending.set(seq, res))),
  cancelAside: vi.fn(async () => null),
}));

const quote = { text: "passage 2", role: "assistant" as const, ordinal: 2 };
const img = (id: number): Attachment => ({ id, kind: "image", name: `shot${id}.png`, media_type: "image/png", data: "aGVsbG8=" });
const answer = (text: string) => ({ answer: text, cost_usd: 0, cache_read: 0, is_error: false, notices: [] });

function reset(): void {
  pending.clear();
  app.activeSessionId = "chat-a";
  app.asides = [];
  app.aside = null;
  app.connection = {
    provider: "claude-code", model: "default", thinking: "off", tools: false, contextLimit: null, price: null, mcp: [],
    reviewers: [], workspace: "/tmp", search: null, knowledge: null, engine: "claude-code", agent: null,
  } as never;
  vi.mocked(api.askAside).mockClear();
  vi.mocked(api.cancelAside).mockClear();
}
const flush = () => new Promise((r) => setTimeout(r, 0));
const sent = (i: number) => vi.mocked(api.askAside).mock.calls[i]!;

async function firstAsk(q = "why is the test red?", chips: Attachment[] = []): Promise<Aside> {
  const d = draftAside(quote, null)!;
  void askAside(q, d.quote, d, { attachments: chips });
  await flush();
  return app.asides.find((a) => a === d) ?? d;
}

describe("1134: a message sent before the aside's answer shows text joins it", () => {
  beforeEach(reset);

  it("the first question still 'reading the chat': the answer restarts with both, in order, one exchange", async () => {
    const a = await firstAsk("why is the test red?");
    const first = asideAsking(a)!;
    expect(asideRestartable(first)).toBe(true);
    const done = joinAsideAsking(a, "and which commit broke it?");
    await flush();
    expect(api.cancelAside).toHaveBeenCalledWith(first.seq);
    expect(a.turns).toHaveLength(1);
    const t = a.turns[0]!;
    expect(t.question).toBe("why is the test red?\n\nand which commit broke it?");
    expect(t.seq).not.toBe(first.seq);
    // Asked again under its passage, as the first was.
    const [text, seq] = sent(1);
    expect(seq).toBe(t.seq);
    expect(text).toContain("passage 2");
    expect(text.indexOf("why is the test red?")).toBeLessThan(text.indexOf("and which commit broke it?"));
    // The stopped exchange's late result changes nothing.
    pending.get(first.seq)?.(answer("old"));
    pending.get(t.seq)?.(answer("both answered"));
    expect(await done).toBe(true);
    await flush();
    expect(a.turns).toHaveLength(1);
    expect(a.turns[0]!.answer).toBe("both answered");
  });

  it("a second and a third message before text all go in, in order; each one's chips kept", async () => {
    const a = await firstAsk("one", [img(1)]);
    void joinAsideAsking(a, "two", { attachments: [img(2)] });
    await flush();
    void joinAsideAsking(a, "three");
    await flush();
    expect(a.turns).toHaveLength(1);
    expect(a.turns[0]!.question).toBe("one\n\ntwo\n\nthree");
    expect(a.turns[0]!.attachments?.map((c) => c.name)).toEqual(["shot1.png", "shot2.png"]);
    expect(api.cancelAside).toHaveBeenCalledTimes(2);
  });

  it("thinking alone is still 'no text': it joins", async () => {
    const a = await firstAsk();
    asideTurnEvent(asideAsking(a)!, { type: "thinking_delta", text: "hmm" } as never);
    expect(asideRestartable(asideAsking(a))).toBe(true);
  });

  it("once text has arrived it does not join: false, nothing stopped (the box queues it, with Send now)", async () => {
    const a = await firstAsk();
    asideTurnEvent(asideAsking(a)!, { type: "text_delta", text: "The test is red because" } as never);
    expect(asideRestartable(asideAsking(a))).toBe(false);
    expect(await joinAsideAsking(a, "and which commit?")).toBe(false);
    expect(api.cancelAside).not.toHaveBeenCalled();
    expect(a.turns).toHaveLength(1);
  });

  it("a tool call shown (no text) does not join either: what it did stays", async () => {
    const a = await firstAsk();
    asideTurnEvent(asideAsking(a)!, { type: "tool_call", id: "t1", name: "Read", input: {} } as never);
    const t = asideAsking(a)!;
    expect((t.segments ?? []).some((s) => s.kind === "tool")).toBe(true);
    expect(asideRestartable(t)).toBe(false);
  });

  it("a follow-up joined keeps the earlier exchanges", async () => {
    const a = await firstAsk("first");
    pending.get(asideAsking(a)!.seq)?.(answer("first answer"));
    await flush();
    void followUpAside("second", a);
    await flush();
    void joinAsideAsking(a, "third");
    await flush();
    expect(a.turns.map((t) => t.question)).toEqual(["first", "second\n\nthird"]);
    const [text] = sent(vi.mocked(api.askAside).mock.calls.length - 1);
    expect(text).toContain("first answer");
    expect(text).toContain("second");
    expect(text).toContain("third");
  });

  it("an answer that errored is not asking: nothing to join", async () => {
    const a = await firstAsk();
    asideAsking(a)!.error = "the aside failed";
    expect(await joinAsideAsking(a, "again?")).toBe(false);
  });

  it("an aside not in the open chat (stashed by a chat switch) is refused: nothing stopped, no new thread (review 2, finding 5)", async () => {
    const a = await firstAsk("why is the test red?");
    const before = vi.mocked(api.askAside).mock.calls.length;
    app.asides = app.asides.filter((x) => x !== a);
    expect(await joinAsideAsking(a, "and which commit?")).toBe(false);
    expect(api.cancelAside).not.toHaveBeenCalled();
    expect(vi.mocked(api.askAside).mock.calls.length).toBe(before);
    expect(a.turns.map((t) => t.question)).toEqual(["why is the test red?"]);
    expect(app.asides).not.toContain(a);
  });

  it("joinAsideQuestions: in order, blank parts dropped", () => {
    expect(joinAsideQuestions("a", "b")).toBe("a\n\nb");
    expect(joinAsideQuestions("", "b")).toBe("b");
  });
});
