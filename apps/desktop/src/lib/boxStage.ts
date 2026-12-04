/**
 * Item 1151 (left out at first, done in the 1147 + 1151 integration): *Add to reply* on the question card drawn
 * inside a reply's own `<ask>` box (item 1154's fallback: a chat finishing its turn, Home's strip while it runs,
 * a question the chat went past). The card raises ASK_STAGE_EVENT; the transcript or Home's stage that owns a
 * message box takes it and stages the answer here, into that box, at its remembered caret — as the card under
 * the transcript does (`TurnAskHost`). A pane has no box of its own: it takes neither event and the card shows
 * no Add to reply there.
 */
import { readDraft } from "./drafts.svelte";
import { isDismissed, reopenAsk } from "./askDismiss.svelte";
import { stageAnswer, type StagedAnswer } from "./stagedAnswers.svelte";
import type { Ask } from "./askTag";

export interface BoxStage {
  /** The drafts key of the box the chip goes into. */
  key: string;
  /** Whose question: the chat's id, or the aside's ask key. */
  whose: string;
  /** Where the answered blocker goes at send; null for an aside or no project. */
  file: StagedAnswer["file"];
}

/** Stage `answer` to `ask` into `to.key` at the box's remembered caret (else the end of its text). */
export function stageIntoBox(to: BoxStage, ask: Ask, answer: string, held: { picks: string[]; other: string; notes: Record<string, string> }): number {
  // An answer to a question he had dismissed is an answer: its message carries no "dismissed" note.
  if (isDismissed(to.whose, ask)) reopenAsk(to.whose);
  const d = readDraft(to.key);
  const at = d.sel ? Math.min(d.sel.end, d.text.length) : d.text.length;
  return stageAnswer(to.key, {
    whose: to.whose,
    index: -1,
    question: ask.question,
    options: [...ask.options],
    answer,
    picks: [...held.picks],
    other: held.other,
    notes: { ...held.notes },
    files: [],
    at,
    file: to.file,
  });
}
