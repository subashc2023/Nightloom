// @vitest-environment happy-dom
// Item 1273 (phone half): a message he sends into a pinned aside's running answer is drawn where the model read it
// — between the words before and after it, and after the calls it came after — live, at the answer's end, and in the
// earlier asides list (read back from the exchange's kept segments, `{k:"jn"}`), as the Mac draws it.
import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import AsideSheet from "./AsideSheet.svelte";
import { asideSegments, foldAside, parseAsideEvent, pastAsides, segsJoined, type Aside } from "./client";

const ev = (v: unknown) => parseAsideEvent(JSON.stringify(v))!;
const joinedEv = (seq: number, text: string) => ev({ kind: "turn", seq, event: { type: "message_delivered", id: "q1", text, after: "after Bash" } });

describe("1273: a joined message on the phone", () => {
  it("is folded in place live, and kept at the end", () => {
    let a: Aside = { chat: "c", seq: 7, thread: 1, question: "q", answer: "", state: "asking" };
    a = foldAside(a, ev({ kind: "delta", seq: 7, text: "Looking. " }));
    a = foldAside(a, ev({ kind: "turn", seq: 7, event: { type: "tool_call", id: "t1", name: "Bash", input: { command: "ls" } } }));
    a = foldAside(a, joinedEv(7, "also the tests"));
    a = foldAside(a, joinedEv(8, "another aside's"));
    a = foldAside(a, ev({ kind: "delta", seq: 7, text: "Done." }));
    expect(a.joined).toEqual([{ text: "also the tests", textAt: 9, tools: 1 }]);
    const parts = asideSegments(a.answer, a.tools, a.joined).map((s) => (s.kind === "tools" ? "tools" : s.kind === "joined" ? `joined:${s.text}` : `text:${s.text}`));
    expect(parts).toEqual(["text:Looking. ", "tools", "joined:also the tests", "text:Done."]);
    a = foldAside(a, ev({ kind: "done", seq: 7, answer: "Looking. Done.", error: null, cancelled: false }));
    expect(a.state).toBe("done");
    expect(a.joined).toHaveLength(1);
  });

  it("a joined message mid-text splits the words around it", () => {
    const parts = asideSegments("First part. Second part.", [], [{ text: "wait", textAt: 12, tools: 0 }]);
    expect(parts).toEqual([
      { kind: "text", text: "First part. " },
      { kind: "joined", text: "wait" },
      { kind: "text", text: "Second part." },
    ]);
  });

  it("is read back from the kept segments: at its end, and in the earlier asides list", () => {
    const segs = [{ k: "tx", n: 7 }, { k: "jn", text: "also check", after: "after the reply" }, { k: "tx", n: 5 }];
    expect(segsJoined(segs, "First. Then.")).toEqual([{ text: "also check", textAt: 7, tools: 0 }]);
    // A host that sent only its end (no live events): the end's segments place it.
    let a: Aside = { chat: "c", seq: 3, thread: 1, question: "q", answer: "", state: "asking" };
    a = foldAside(a, ev({ kind: "done", seq: 3, answer: "First. Then.", error: null, cancelled: false, segs }));
    expect(a.joined).toEqual([{ text: "also check", textAt: 7, tools: 0 }]);
    const past = pastAsides([{ seq: 3, question: "q", answer: "First. Then.", thread: 1, open: true, segs }]);
    expect(past[0]!.joined).toEqual([{ text: "also check", textAt: 7, tools: 0 }]);
  });

  let app: Record<string, unknown> | null = null;
  afterEach(() => {
    if (app) unmount(app);
    app = null;
    document.body.innerHTML = "";
  });

  it("the sheet draws it between the words, as his bubble", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const aside: Aside = { chat: "c1", seq: 4, thread: 1, question: "what?", answer: "First. Then.", state: "done", joined: [{ text: "also check", textAt: 7, tools: 0 }] };
    app = mount(AsideSheet, { target, props: { chat: "c1", title: "T", available: true, aside, past: [], problem: null, onask: async () => true, onstop: () => {}, oncopy: () => {} } });
    flushSync();
    const card = target.querySelector(".as-card")!;
    const order = Array.from(card.querySelectorAll(".as-md, [data-aside-joined]")).map((n) => (n.hasAttribute("data-aside-joined") ? `joined:${n.textContent?.trim()}` : `text:${n.textContent?.trim()}`));
    expect(order).toEqual(["text:First.", "joined:also check", "text:Then."]);
  });
});
