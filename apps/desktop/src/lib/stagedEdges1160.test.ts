// Item 1160: two chips of identical question words stay two chips; a card of unknown index (-1) only picks a chip
// when that is unambiguous; failed-send answers are owed until a send takes them; the queue row keeps its answers.
import { beforeEach, describe, expect, it } from "vitest";
import { findSame, oweStaged, resetStagedForTest, stageAnswer, stagedFor, stagedIn, takeOwed, undoUnstage, unstage, type StagedAnswer } from "./stagedAnswers.svelte";
import { drafts, enqueueMessage } from "./drafts.svelte";

const base = { whose: "c", question: "Which?", options: ["A"], answer: "A", picks: ["A"], other: "", notes: {}, files: [] };
const q = (index: number, answer = "A"): Omit<StagedAnswer, "id"> => ({ ...base, index, answer });

beforeEach(() => {
  localStorage.clear();
  resetStagedForTest();
  for (const k of Object.keys(drafts)) delete drafts[k];
});

describe("item 1160: identical question texts", () => {
  it("two questions with the same words at different indexes are two chips, each found by its own index", () => {
    stageAnswer("box", q(2, "first"));
    stageAnswer("box", q(5, "second"));
    expect(stagedIn("box").map((a) => a.answer)).toEqual(["first", "second"]);
    expect(stagedFor("c", 5, "Which?")?.a.answer).toBe("second");
    expect(stagedFor("c", 2, "Which?")?.a.answer).toBe("first");
  });

  it("a card of unknown index does not pick between two chips, and stages its own", () => {
    stageAnswer("box", q(2, "first"));
    stageAnswer("box", q(5, "second"));
    expect(stagedFor("c", -1, "Which?")).toBeNull();
    stageAnswer("box", q(-1, "third"));
    expect(stagedIn("box").map((a) => a.answer)).toEqual(["first", "second", "third"]);
  });

  it("a -1 card still finds and replaces the one chip of its words; staging again replaces in place", () => {
    stageAnswer("box", q(3, "old"));
    expect(stagedFor("c", -1, "Which?")?.a.answer).toBe("old");
    stageAnswer("box", q(-1, "new"));
    expect(stagedIn("box").map((a) => a.answer)).toEqual(["new"]);
    stageAnswer("box", q(-1, "newer"));
    expect(stagedIn("box").map((a) => a.answer)).toEqual(["newer"]);
  });

  it("an exact index wins over a -1 chip of the same words", () => {
    const list = [{ ...base, id: 1, index: -1 }, { ...base, id: 2, index: 4 }];
    expect(findSame(list, { whose: "c", question: "Which?", index: 4 })).toBe(1);
  });

  it("undo puts back a dropped chip unless its question has one again", () => {
    stageAnswer("box", q(2, "first"));
    stageAnswer("box", q(5, "second"));
    const id = stagedIn("box")[0]!.id;
    unstage("box", id);
    expect(undoUnstage("box")?.answer).toBe("first");
    expect(stagedIn("box").length).toBe(2);
  });
});

describe("item 1160: owed answers and held rows", () => {
  it("owed answers wait under their box until taken, once", () => {
    const [a] = (stageAnswer("box", q(1)), stagedIn("box"));
    oweStaged("box", [a!]);
    oweStaged("box", []);
    expect(takeOwed("other")).toEqual([]);
    expect(takeOwed("box").map((x) => x.id)).toEqual([a!.id]);
    expect(takeOwed("box")).toEqual([]);
  });

  it("a held row carries its answers", () => {
    stageAnswer("box", q(1));
    const row = enqueueMessage("box", "hi", [], stagedIn("box").slice());
    expect(row.staged?.length).toBe(1);
    expect(enqueueMessage("box", "plain", []).staged).toBeUndefined();
  });
});
