// Item 1297a (the 1297c phone report's left-outs): a phone aside learns (1) that the model compacted the thread while
// answering, with its summary (#20), and (2) the model the Mac's aside asks with, at its start — so the live head
// names the aside's model, not the chat's newest.
import { describe, expect, it } from "vitest";
import { foldAside, parseAsideEvent, parseAsideStart, takeAsideStart, type Aside } from "./client";
import { asideStartModel, phoneAsideStart } from "../lib/asidePhone";

const asking: Aside = { chat: "c", seq: 5, thread: 1, question: "q", answer: "", state: "asking" };

describe("1297a: a phone aside's compaction", () => {
  it("a turn event `compacted` keeps its summary on the aside, and the end keeps it", () => {
    const ev = parseAsideEvent(JSON.stringify({ kind: "turn", seq: 5, event: { type: "compacted", summary: "what came before" } }))!;
    const a = foldAside(asking, ev);
    expect(a.compacted).toBe("what came before");
    const done = foldAside(a, parseAsideEvent(JSON.stringify({ kind: "done", seq: 5, answer: "ok" }))!);
    expect(done.state).toBe("done");
    expect(done.compacted).toBe("what came before");
  });
});

describe("1297a: the start event names the aside's model", () => {
  it("the thread's own pick, else its newest earlier answer's model, else none (the chat's)", () => {
    expect(asideStartModel({ model: "claude-opus-4-1", turns: [] }, 5)).toBe("claude-opus-4-1");
    expect(asideStartModel({ model: null, turns: [{ seq: 3, model: "claude-sonnet-4-5" }, { seq: 5 }] }, 5)).toBe("claude-sonnet-4-5");
    expect(asideStartModel({ model: null, turns: [{ seq: 5, model: "x" }] }, 5)).toBeNull();
    expect(asideStartModel(null, 5)).toBeNull();
    expect(phoneAsideStart("c", 1, { seq: 5, question: "q" })).not.toHaveProperty("model");
  });

  it("the phone reads it as the live head's model, on a start it takes and on its own aside's", () => {
    const start = parseAsideStart(JSON.stringify(phoneAsideStart("c", 1, { seq: 5, question: "q" }, "claude-sonnet-4-5")))!;
    expect(start.figures?.model).toBe("claude-sonnet-4-5");
    expect(takeAsideStart(undefined, start).figures?.model).toBe("claude-sonnet-4-5");
    // The phone asked it (its 202 came first): the aside it holds still takes the model.
    expect(takeAsideStart(asking, start).figures?.model).toBe("claude-sonnet-4-5");
    // The end's own model replaces it.
    const done = foldAside(takeAsideStart(asking, start), parseAsideEvent(JSON.stringify({ kind: "done", seq: 5, answer: "ok", model: "claude-opus-4-1" }))!);
    expect(done.figures?.model).toBe("claude-opus-4-1");
  });
});
