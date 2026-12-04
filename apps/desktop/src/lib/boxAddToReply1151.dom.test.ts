// Item 1151 (left out at first, built in the 1147 + 1151 integration): Add to reply on the question card drawn
// inside a reply's own <ask> box (item 1154's fallback paths). A host that owns a message box answers the stage
// query and takes the stage event; a pane answers neither, and its card has no Add to reply.
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync } from "svelte";
import { askInStrip, askSettled, ASK_STAGE_EVENT, ASK_STAGE_QUERY, type AskStageDetail, type AskStageQuery } from "./askSettled";
import { renderReply } from "./markdown";
import { stageIntoBox } from "./boxStage";
import { resetStagedForTest, stagedFor, stagedIn, unstage } from "./stagedAnswers.svelte";
import { drafts, setDraftSelection, setDraftText } from "./drafts.svelte";

const Q = "What time tomorrow do you want to start the mixed review?";
const REPLY = `Good chunk tonight.\n\n<ask>\n${Q}\n- Around 9 AM\n- Earlier, around 8 AM\n</ask>`;
const KEY = "chat-box-1151";

function draw(kind: "transcript" | "strip", owns: boolean) {
  const host = document.createElement("div");
  if (kind === "transcript") host.className = "transcript";
  const md = document.createElement("div");
  md.className = "markdown";
  md.innerHTML = renderReply(REPLY);
  host.appendChild(md);
  document.body.appendChild(host);
  if (owns) {
    host.addEventListener(ASK_STAGE_QUERY, (e) => {
      e.preventDefault();
      (e as CustomEvent<AskStageQuery>).detail.whose = KEY;
    });
    host.addEventListener(ASK_STAGE_EVENT, (e) => {
      e.preventDefault();
      const d = (e as CustomEvent<AskStageDetail>).detail;
      stageIntoBox({ key: KEY, whose: KEY, file: null }, d.ask, d.answer, d.held);
    });
  }
  const action = kind === "transcript" ? askSettled(md) : askInStrip(md, false);
  flushSync();
  return { b: md.querySelector<HTMLElement>(".nl-ask")!, action };
}

beforeEach(() => {
  resetStagedForTest();
  for (const k of Object.keys(drafts)) delete drafts[k];
});
afterEach(() => {
  document.body.innerHTML = "";
});

for (const kind of ["transcript", "strip"] as const) {
  describe(`item 1151: Add to reply on the card in a reply's box (${kind})`, () => {
    it("a host with a message box: the button is there, and stages the pick at the box's caret", () => {
      setDraftText(KEY, "Before. After.");
      setDraftSelection(KEY, 7, 7);
      const { b, action } = draw(kind, true);
      expect(b.querySelector(".nl-ask-card .ta-stage")).not.toBeNull();
      b.querySelectorAll<HTMLElement>(".nl-ask-card .aq-opt:not(.aq-other)")[1]!.click();
      flushSync();
      b.querySelector<HTMLButtonElement>(".nl-ask-card .ta-stage")!.click();
      flushSync();
      const list = stagedIn(KEY);
      expect(list.map((a) => [a.answer, a.at, a.index])).toEqual([["Earlier, around 8 AM", 7, -1]]);
      // The card's place: the staged line; the chip's × brings the card back.
      expect(b.querySelector(".nl-ask-card [data-staged]")?.textContent).toContain("Answer added to your reply");
      expect(b.querySelector(".nl-ask-card .turn-ask")).toBeNull();
      unstage(KEY, list[0]!.id);
      flushSync();
      expect(b.querySelector(".nl-ask-card .turn-ask")).not.toBeNull();
      action.destroy();
    });

    it("no host takes it (a pane): no Add to reply", () => {
      const { b, action } = draw(kind, false);
      expect(b.querySelector(".nl-ask-card .turn-ask")).not.toBeNull();
      expect(b.querySelector(".nl-ask-card .ta-stage")).toBeNull();
      action.destroy();
    });
  });
}

describe("item 1151: a chip staged from a box is the same question as the transcript's card", () => {
  it("index -1 matches the card's real index by its words, so the card shows it staged too", () => {
    stageIntoBox({ key: KEY, whose: KEY, file: null }, { question: Q, options: ["A", "B"] } as never, "A", { picks: ["A"], other: "", notes: {} });
    expect(stagedFor(KEY, 12, Q)?.a.answer).toBe("A");
    expect(stagedFor(KEY, 12, "Another question?")).toBeNull();
  });
});
