// @vitest-environment happy-dom
/*
 * Item 1332, the rest of the class (practices §4: every surface that shows words he typed): his answers to a
 * question card — an Other he typed or a comment on an option — are typeset as his sent message draws them, on the
 * staged answer's chip in the box (item 1151) and in the answered card's table (AskAnswered). What is sent stays
 * his words as typed.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import "./asides.svelte";
import { app } from "./state.svelte";
import AnswerChips from "./AnswerChips.svelte";
import AskAnswered from "./AskAnswered.svelte";
import { resetStagedForTest, stageAnswer, stagedIn, stagedMessage } from "./stagedAnswers.svelte";

const CHAT = "chat-1332a";
const Q = "Which threshold?";
const ANSWER = "keep $x^2 < 1$ as is";
let roots: ReturnType<typeof mount>[] = [];

beforeEach(() => {
  localStorage.clear();
  resetStagedForTest();
  app.activeSessionId = CHAT;
  app.pendingApprovals = [] as never;
});
afterEach(() => {
  for (const r of roots) unmount(r);
  roots = [];
  document.body.innerHTML = "";
});

function put(C: unknown, props: Record<string, unknown>): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  roots.push(mount(C as never, { target: el, props } as never));
  flushSync();
  return el;
}

describe("1332: maths in his question-card answers", () => {
  it("typesets his answer on the staged chip; the words sent stay as typed", () => {
    stageAnswer(CHAT, { whose: CHAT, index: 1, question: Q, options: ["0.5", "1"], answer: ANSWER, picks: [], other: ANSWER, notes: {}, files: [] } as never);
    const el = put(AnswerChips, { boxKey: CHAT });
    const a = el.querySelector(".ac-a")!;
    expect(a.querySelector(".user-math")?.getAttribute("data-tex")).toBe("$x^2 < 1$");
    expect(a.textContent).not.toContain("$");
    expect(stagedMessage(stagedIn(CHAT), "")).toContain(ANSWER);
  });

  it("typesets his answer in the answered card's table", () => {
    const call = {
      id: "call-1332",
      name: "AskUserQuestion",
      input: { questions: [{ question: Q, header: "Threshold", options: [{ label: "0.5" }, { label: "1" }] }] },
      result: { content: `User has answered your questions: "${Q}"="${ANSWER}".` },
    };
    const el = put(AskAnswered, { call, ended: true });
    const cell = el.querySelector(".aa-ans");
    expect(cell, "the answer row").toBeTruthy();
    expect(cell!.querySelector(".user-math")?.getAttribute("data-tex")).toBe("$x^2 < 1$");
  });
});
