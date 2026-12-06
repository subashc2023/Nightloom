// Item 1147: a comment goes into the sent message at the place in his text
// where he saved it (Enter) — the box's caret then — and that place moves
// with later edits. The composer looks the same until Send.
import { beforeEach, describe, expect, it } from "vitest";
import { commentsMessage, shiftAnchor, textEdit, type PassageComment } from "./passageComments";
import { sendWithComments, sentComments } from "./sentComments";
import {
  addComment,
  anchorComment,
  carryDraft,
  clearDraft,
  draftComments,
  drafts,
  enqueueMessage,
  forgetDiscardedComments,
  loadDrafts,
  readDraft,
  restoreComments,
  serializeDrafts,
  setCommentNote,
  setDraftSelection,
  setDraftText,
  takeBackQueued,
} from "./drafts.svelte";

const c = (o: Partial<PassageComment>): PassageComment => ({ id: 1, quote: "q", source: "reply", ordinal: 1, note: "", ...o });
function mem(): Pick<Storage, "getItem" | "setItem"> & { data: Record<string, string> } {
  const data: Record<string, string> = {};
  return { data, getItem: (k) => data[k] ?? null, setItem: (k, v) => void (data[k] = v) };
}
/** Typing as the box does: the text changes, then the caret is kept. */
function type(key: string, text: string, caret = text.length): void {
  setDraftText(key, text);
  setDraftSelection(key, caret, caret);
}
/** A comment added, written and saved with Enter. */
function comment(key: string, quote: string, note: string): number {
  const id = addComment(key, quote, "reply", 1);
  setCommentNote(key, id, note);
  anchorComment(key, id);
  return id;
}
const send = (key: string): string => commentsMessage(readDraft(key).comments, readDraft(key).text);

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  forgetDiscardedComments();
});

describe("the compiled message", () => {
  it("his case: text, then a comment, then more text -> the comment right after the first text", () => {
    type("k", "first thought");
    comment("k", "passage A", "about A");
    type("k", "first thought and more");
    expect(send("k")).toBe("first thought\n\n> passage A\n\nabout A\n\nand more");
  });
  it("text only before: the comment goes last", () => {
    type("k", "my words");
    comment("k", "P", "n");
    expect(send("k")).toBe("my words\n\n> P\n\nn");
  });
  it("a comment saved over an empty box goes first, as before (text typed after it follows)", () => {
    comment("k", "P", "n");
    type("k", "then this");
    expect(send("k")).toBe("> P\n\nn\n\nthen this");
    expect(commentsMessage([c({ quote: "P", note: "n" })], "then this")).toBe("> P\n\nn\n\nthen this");
  });
  it("the caret mid-text: the comment goes there as its own paragraph", () => {
    type("k", "see this and that", 8);
    comment("k", "P", "n");
    expect(send("k")).toBe("see this\n\n> P\n\nn\n\nand that");
  });
  it("two comments at one place keep the order he saved them", () => {
    type("k", "ab");
    comment("k", "one", "1");
    comment("k", "two", "2");
    type("k", "ab cd");
    expect(send("k")).toBe("ab\n\n> one\n\n1\n\n> two\n\n2\n\ncd");
  });
  it("three places in order of the text, not of saving", () => {
    const m = commentsMessage([c({ id: 1, quote: "late", at: 6 }), c({ id: 2, quote: "early", at: 2 })], "aa bb cc");
    expect(m).toBe("aa\n\n> early\n\nbb\n\n> late\n\ncc");
  });
  it("a cut at a line end keeps the next line's indent", () => {
    expect(commentsMessage([c({ quote: "P", at: 4 })], "one:\n    code()")).toBe("one:\n\n> P\n\n    code()");
  });
  it("nothing is lost: every text character and every quote is in the message", () => {
    const text = "alpha beta\ngamma delta epsilon";
    const list = [c({ id: 1, quote: "Q1", note: "N1", at: 3 }), c({ id: 2, quote: "Q2", at: 11 }), c({ id: 3, quote: "Q3", note: "N3", at: 999 })];
    const m = commentsMessage(list, text);
    expect(m.replace(/\s|>|Q\d|N\d/g, "")).toBe(text.replace(/\s/g, ""));
    for (const q of ["Q1", "Q2", "Q3", "N1", "N3"]) expect(m).toContain(q);
  });
});

describe("the place moves with his edits", () => {
  it("text typed before it shifts it", () => {
    type("k", "end");
    comment("k", "P", "n");
    type("k", "the end", 4);
    expect(draftComments("k")[0]!.at).toBe(7);
    expect(send("k")).toBe("the end\n\n> P\n\nn");
  });
  it("deleting across it clamps it to the deletion point", () => {
    type("k", "keep this, drop that", 15);
    comment("k", "P", "n");
    setDraftSelection("k", 10, 10);
    setDraftText("k", "keep this,"); // the tail around the place taken out
    expect(draftComments("k")[0]!.at).toBe(10);
    expect(send("k")).toBe("keep this,\n\n> P\n\nn");
  });
  it("select-all and type over the text before it: it follows the new text", () => {
    type("k", "old words");
    comment("k", "P", "n");
    setDraftSelection("k", 0, 9);
    setDraftText("k", "new");
    expect(send("k")).toBe("new\n\n> P\n\nn");
  });
  it("select-all and type over text around it: it goes to the start of the new text", () => {
    type("k", "old words", 3);
    comment("k", "P", "n");
    setDraftSelection("k", 0, 9);
    setDraftText("k", "new");
    expect(draftComments("k")[0]!.at).toBeUndefined();
    expect(send("k")).toBe("> P\n\nn\n\nnew");
  });
  it("the pre-edit caret settles a run of equal characters", () => {
    expect(textEdit("aa", "aaa", 0)).toEqual({ start: 0, oldEnd: 0, newEnd: 1 });
    expect(shiftAnchor(2, "aa", "aaa", 0)).toBe(3);
    expect(shiftAnchor(2, "aa", "aaa")).toBe(2);
  });
  it("Send later takes the text: the comments stay and go first again", () => {
    type("k", "words");
    comment("k", "P", "n");
    clearDraft("k");
    expect(draftComments("k")[0]!.at).toBeUndefined();
  });
});

describe("the place survives", () => {
  it("a draft written and read back (quit and relaunch)", () => {
    type("k", "before after", 6);
    comment("k", "P", "n");
    const raw = serializeDrafts(drafts);
    const back = loadDrafts({ getItem: () => raw });
    expect(commentsMessage(back["k"]!.comments, back["k"]!.text)).toBe("before\n\n> P\n\nn\n\nafter");
  });
  it("the sent record (a failed send or a take-back gives the same places back)", () => {
    const s = mem();
    const list = [c({ id: 1, quote: "P", note: "n", at: 6 })];
    const text = sendWithComments(list, "before after", s);
    expect(text).toBe("before\n\n> P\n\nn\n\nafter");
    const sc = sentComments(text, s)!;
    setDraftText("k", sc.typed);
    restoreComments("k", sc.comments);
    expect(send("k")).toBe(text);
  });
  it("a held row taken back in front of the box's own text and comment", () => {
    type("k", "mine");
    comment("k", "B", "b");
    const q = enqueueMessage("k", "held", []);
    expect(q.text).toBe("held");
    takeBackQueued("k", q.id);
    expect(readDraft("k").text).toBe("held\nmine");
    expect(send("k")).toBe("held\nmine\n\n> B\n\nb");
  });
  it("a carry into a fork keeps each comment in its own text", () => {
    type("to", "there");
    comment("to", "T", "t");
    type("from", "here");
    comment("from", "F", "f");
    carryDraft("from", "to");
    expect(send("to")).toBe("there\n\n> T\n\nt\n\nhere\n\n> F\n\nf");
  });
  it("restored without places when the box kept other text (rewind into a kept draft)", () => {
    type("k", "unrelated");
    restoreComments("k", [c({ quote: "P", note: "n", at: 50 })], false);
    expect(send("k")).toBe("> P\n\nn\n\nunrelated");
  });
});

describe("asides", () => {
  // Item 1191: ~~chat-only by design~~ — an aside's box takes Comment chips as the chat's does.
  it("have comments as the chat does since item 1191 (asideControls.ts passageComments row)", async () => {
    const { ASIDE_BEHAVIOURS } = await import("./asideControls");
    expect(String((ASIDE_BEHAVIOURS as Record<string, { tab: string }>).passageComments?.tab)).toBe("same");
  });
});
