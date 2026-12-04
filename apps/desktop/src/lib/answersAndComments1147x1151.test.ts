// Items 1147 + 1151, one compile: staged answers (Add to reply) and passage comments are placed by their own
// places in his typed text in one pass, so neither shifts the other. At one spot, the one made first goes first.
import { beforeEach, describe, expect, it } from "vitest";
import { commentsMessage, type PassageComment } from "./passageComments";
import { findSent, sendWithComments } from "./sentComments";
import { addComment, anchorComment, drafts, readDraft, setCommentNote, setDraftSelection, setDraftText } from "./drafts.svelte";
import { placeStaged, resetStagedForTest, stageAnswer, stagedIn, staged, type StagedAnswer } from "./stagedAnswers.svelte";

const c = (o: Partial<PassageComment>): PassageComment => ({ id: 1, quote: "Q", source: "reply", ordinal: 1, note: "n", ...o });
const a = (o: Partial<StagedAnswer>): StagedAnswer => ({
  id: 1,
  whose: "chat",
  index: 0,
  question: "Which?",
  options: ["A", "B"],
  answer: "A",
  picks: ["A"],
  other: "",
  notes: {},
  files: [],
  ...o,
});
/** The message as Send builds it: answers placed with the comments, then the comments placed. */
const compile = (answers: StagedAnswer[], typed: string, comments: PassageComment[]): string => {
  const p = placeStaged(answers, typed, comments);
  return commentsMessage(p.comments, p.words);
};
const CMT = "> Q\n\nn";
const ANS = "> Which?\n\nA";

describe("items 1147 + 1151: one compile", () => {
  it("answer then comment at later text: each where it was made", () => {
    const typed = "First part. Second part.";
    const out = compile([a({ at: 11, made: 1 })], typed, [c({ at: typed.length, made: 2 })]);
    expect(out).toBe(`First part.\n\n${ANS}\n\nSecond part.\n\n${CMT}`);
  });

  it("comment then answer later in the text: the comment is not shifted by the answer", () => {
    const typed = "First part. Second part.";
    const out = compile([a({ at: typed.length, made: 2 })], typed, [c({ at: 11, made: 1 })]);
    expect(out).toBe(`First part.\n\n${CMT}\n\nSecond part.\n\n${ANS}`);
  });

  it("a comment after a chip lands after it, not early (the merge bug)", () => {
    const typed = "abc def";
    // Answer at 3, comment at 5 (mid "def"): the comment must cut "def" at "de|f".
    const out = compile([a({ at: 3, made: 1 })], typed, [c({ at: 6, made: 2 })]);
    expect(out).toBe(`abc\n\n${ANS}\n\nde\n\n${CMT}\n\nf`);
  });

  it("same spot: the one made first goes first, both ways", () => {
    const typed = "Hello.";
    expect(compile([a({ at: 6, made: 1 })], typed, [c({ at: 6, made: 2 })])).toBe(`Hello.\n\n${ANS}\n\n${CMT}`);
    expect(compile([a({ at: 6, made: 2 })], typed, [c({ at: 6, made: 1 })])).toBe(`Hello.\n\n${CMT}\n\n${ANS}`);
  });

  it("same spot, interleaved: answer, comment, answer, comment in making order", () => {
    const typed = "Hi";
    const out = compile(
      [a({ id: 1, at: 2, made: 1, question: "One?" }), a({ id: 2, index: 1, at: 2, made: 3, question: "Two?" })],
      typed,
      [c({ id: 1, at: 2, made: 2, quote: "X" }), c({ id: 2, at: 2, made: 4, quote: "Y" })],
    );
    expect(out).toBe("Hi\n\n> One?\n\nA\n\n> X\n\nn\n\n> Two?\n\nA\n\n> Y\n\nn");
  });

  it("at the very start, and with an empty box", () => {
    expect(compile([a({ made: 2 })], "Text", [c({ made: 1 })])).toBe(`${CMT}\n\n${ANS}\n\nText`);
    expect(compile([a({ made: 1 })], "", [c({ made: 2 })])).toBe(`${ANS}\n\n${CMT}`);
    // Old comments (no time) go before an answer at their spot, as they did before answers existed.
    expect(compile([a({ at: 4, made: 5 })], "Text", [c({ at: 4 })])).toBe(`Text\n\n${CMT}\n\n${ANS}`);
  });

  it("no answers: the comments' compile is unchanged; no comments: the answers' compile is unchanged", () => {
    const typed = "one two three";
    const cs = [c({ at: 3 }), c({ id: 2, at: 7, quote: "Z" })];
    expect(compile([], typed, cs)).toBe(commentsMessage(cs, typed));
    const as = [a({ at: 3 })];
    expect(placeStaged(as, typed).words).toBe(`one\n\n${ANS}\n\ntwo three`);
  });

  it("nothing is lost: every word, quote and answer is in the output", () => {
    const typed = "alpha beta\n\ngamma delta epsilon";
    for (let x = 0; x <= typed.length; x++)
      for (let y = 0; y <= typed.length; y += 3) {
        const out = compile([a({ at: x, made: 1 })], typed, [c({ at: y, made: 2, quote: "QUOTE" })]);
        // His text, with the two blocks taken out, is all there in order (only spaces at the cuts may differ).
        expect(out.replace(ANS, "").replace("> QUOTE\n\nn", "").replace(/\s+/g, "")).toBe(typed.replace(/\s+/g, ""));
        expect(out).toContain("> QUOTE");
        expect(out).toContain(ANS);
        // The comment comes after the answer exactly when its spot is later (same spot: made later).
        expect(out.indexOf("> QUOTE") > out.indexOf(ANS)).toBe(y >= x);
      }
  });

  it("the sent record still brings the comments back: the text matches its own compile", () => {
    const typed = "Before. After.";
    const p = placeStaged([a({ at: 7, made: 1 })], typed, [c({ at: typed.length, made: 2 })]);
    const store: Record<string, string> = {};
    const s = { getItem: (k: string) => store[k] ?? null, setItem: (k: string, v: string) => void (store[k] = v) };
    const sent = sendWithComments(p.comments, p.words, s);
    expect(sent).toBe(`Before.\n\n${ANS}\n\nAfter.\n\n${CMT}`);
    const back = findSent(JSON.parse(store["nightloom.sentComments.v1"]!), sent);
    expect(back?.typed).toBe(p.words);
    expect(back?.comments[0]?.made).toBe(2);
  });

  it("inputs are not changed", () => {
    const cs = [c({ at: 4, made: 2 })];
    placeStaged([a({ at: 2, made: 1 })], "abcdef", cs);
    expect(cs[0]!.at).toBe(4);
  });
});

describe("items 1147 + 1151: through the box, edits between", () => {
  const key = "chat-int";
  beforeEach(() => {
    resetStagedForTest();
    for (const k of Object.keys(drafts)) delete drafts[k];
  });
  function type(text: string, caret = text.length): void {
    setDraftText(key, text);
    setDraftSelection(key, caret, caret);
  }
  function stage(question: string): void {
    const d = readDraft(key);
    stageAnswer(key, { whose: "chat", index: question.length, question, options: [], answer: "yes", picks: [], other: "", notes: {}, files: [], at: d.sel ? d.sel.end : d.text.length });
  }
  function comment(quote: string): void {
    const id = addComment(key, quote, "reply", 1);
    setCommentNote(key, id, "note");
    anchorComment(key, id);
  }
  const send = (): string => compile(stagedIn(key), readDraft(key).text, readDraft(key).comments ?? []);

  it("type, stage, type, comment, then text typed before both: both move, order kept", () => {
    type("Start.");
    stage("Q1?");
    type("Start. Middle.");
    comment("C1");
    // He goes back and types at the front: both places move by the same amount.
    setDraftSelection(key, 0, 0);
    setDraftText(key, "Hey. Start. Middle.");
    expect(send()).toBe("Hey. Start.\n\n> Q1?\n\nyes\n\nMiddle.\n\n> C1\n\nnote");
  });

  it("comment then stage at the same caret: comment first; then text deleted between them", () => {
    type("One two three");
    setDraftSelection(key, 3, 3);
    comment("C");
    // A later made time for the answer.
    const t0 = Date.now;
    Date.now = () => t0() + 1000;
    try {
      stage("Q?");
    } finally {
      Date.now = t0;
    }
    expect(send()).toBe("One\n\n> C\n\nnote\n\n> Q?\n\nyes\n\ntwo three");
    // Delete " two": the text after moves, the spot before is kept.
    setDraftSelection(key, 7, 7);
    setDraftText(key, "One three");
    expect(send()).toBe("One\n\n> C\n\nnote\n\n> Q?\n\nyes\n\nthree");
    expect(Object.keys(staged)).toEqual([key]);
  });
});
