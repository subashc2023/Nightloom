// Item 1146: a sent message repeated a quoted table — a second comment card
// opened on the same table and left empty went as a second quote. A comment
// with no words is never sent; comments on one passage are one quote; Escape
// discards an open card and ⌘Z brings it back with its words.
import { beforeEach, describe, expect, it } from "vitest";
import { commentsMessage, sendableComments, type PassageComment } from "./passageComments";
import { sendWithComments } from "./sentComments";
import { addComment, dropCommentIfEmpty, draftComments, drafts, forgetDiscardedComments, hasDiscardedComment, removeComment, setCommentNote, undoDiscardComment } from "./drafts.svelte";

const TABLE = "| Bits | Value | Meaning |\n|---|---|---|\n| 1 | 2 | a |\n| 3 | 4 | b |\n| 5 | 6 | c |";
const WITH_TEXT = `Some paragraph above.\n\n${TABLE}`;
const c = (o: Partial<PassageComment>): PassageComment => ({ id: 1, quote: "q", source: "reply", ordinal: 3, note: "", ...o });

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  forgetDiscardedComments();
});

describe("what is sent", () => {
  it("his report: one table commented, the same table opened again and left empty -> one quote", () => {
    const m = commentsMessage([c({ id: 1, quote: WITH_TEXT, note: "is it always 4?" }), c({ id: 2, quote: TABLE, note: "" })], "");
    expect(m.split(TABLE.split("\n")[0]!).length - 1).toBe(1);
    expect(m.match(/^> \| Bits/gm)?.length).toBe(1);
  });
  it("Reply-style bare quote on a paragraph + an Escape-discarded empty card on the same table -> table once", () => {
    const bare = c({ id: 1, quote: WITH_TEXT, note: "" });
    const card = addComment("r", TABLE, "reply", 3);
    removeComment("r", card); // Escape
    expect(draftComments("r")).toEqual([]);
    const m = commentsMessage([bare], "my words");
    expect(m.match(/^> \| Bits/gm)?.length).toBe(1);
    // And if the empty card were still there, merging keeps the table once.
    expect(commentsMessage([bare, c({ id: 2, quote: TABLE, note: "" })], "").match(/^> \| Bits/gm)?.length).toBe(1);
  });
  it("a saved comment with no words still goes as a bare quote; merged with a noted one it adds nothing", () => {
    expect(commentsMessage([c({ quote: "A", note: "" })], "hi")).toBe("> A\n\nhi");
    expect(sendableComments([c({ quote: "A", note: "" }), c({ quote: "A", note: "n" })]).map((x) => x.note)).toEqual(["n"]);
  });
  it("the same or an overlapping passage is one quote with the notes in order", () => {
    const list = sendableComments([
      c({ id: 1, quote: TABLE, note: "first" }),
      c({ id: 2, quote: "other", note: "mid" }),
      c({ id: 3, quote: WITH_TEXT, note: "second" }),
      c({ id: 4, quote: TABLE, note: "third" }),
    ]);
    expect(list.map((x) => x.note)).toEqual(["first\n\nsecond\n\nthird", "mid"]);
    expect(list[0]!.quote).toBe(WITH_TEXT);
  });
  it("passages from different places stay apart", () => {
    expect(sendableComments([c({ quote: "x", note: "a", ordinal: 1 }), c({ quote: "x", note: "b", ordinal: 2 })]).length).toBe(2);
    expect(sendableComments([c({ quote: "x", note: "a", source: "plan" }), c({ quote: "x", note: "b" })]).length).toBe(2);
  });
  it("the record kept for a rewind is the merged list and still matches the sent text", () => {
    const d: Record<string, string> = {};
    const store = { getItem: (k: string) => d[k] ?? null, setItem: (k: string, v: string) => void (d[k] = v) };
    const text = sendWithComments([c({ quote: TABLE, note: "a" }), c({ quote: WITH_TEXT, note: "" })], "typed", store);
    expect(text).toBe(commentsMessage([c({ quote: WITH_TEXT, note: "a" })], "typed"));
    const rec = JSON.parse(d["nightloom.sentComments.v1"]!) as { comments: unknown[] }[];
    expect(rec[0]!.comments.length).toBe(1);
  });
});

describe("discard and ⌘Z", () => {
  it("removeComment takes the chip out; undoDiscardComment gives it back with its words at its place", () => {
    const a = addComment("k", "A", "reply", 1, "one");
    const b = addComment("k", "B", "reply", 1, "two");
    addComment("k", "C", "reply", 1, "three");
    removeComment("k", b);
    expect(draftComments("k").map((x) => x.quote)).toEqual(["A", "C"]);
    expect(hasDiscardedComment("k")).toBe(true);
    const back = undoDiscardComment("k");
    expect(back).toBeGreaterThan(a);
    expect(draftComments("k").map((x) => [x.quote, x.note])).toEqual([["A", "one"], ["B", "two"], ["C", "three"]]);
    expect(undoDiscardComment("k")).toBe(0);
  });
  it("restores the last of several discards first, and only in its own box", () => {
    const a = addComment("k", "A", "reply", 1, "one");
    const b = addComment("k", "B", "reply", 1, "two");
    removeComment("k", a);
    removeComment("k", b);
    expect(undoDiscardComment("other")).toBe(0);
    undoDiscardComment("k");
    expect(draftComments("k").map((x) => x.quote)).toEqual(["B"]);
  });
  it("an empty card closed leaves no chip; one with words stays", () => {
    const e = addComment("k", "A", "reply", 1);
    const w = addComment("k", "B", "reply", 1);
    setCommentNote("k", w, "words");
    dropCommentIfEmpty("k", e);
    dropCommentIfEmpty("k", w);
    expect(draftComments("k").map((x) => x.quote)).toEqual(["B"]);
    expect(undoDiscardComment("k")).toBeGreaterThan(0);
  });
});
