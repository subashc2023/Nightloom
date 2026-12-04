/**
 * Item 1154 (his words: "why does the question keep reverting to the odl version"): a reply's `<ask>` box with
 * no question card drawn for it (`open` — a chat still finishing its turn, a chat in another pane, Home's strip;
 * `closed` — a question the chat went on past) drew its own older-looking box: a "Question for you" head, a
 * "Waiting on you" tag under the X, numbered rows, a full-width Other bar, an outline Send. Now every such box
 * holds the one question card (TurnAsk, Jarvis and Classic alike) mounted inside it; the box's own parts stay
 * in the DOM for its event plumbing (askSettled's X / Other / Send, the dismissal and "show") but are not drawn
 * (app.css, `.nl-ask[data-card]`). The card's Send and X go through the same events the box's did
 * (ASK_ANSWER_EVENT, ASK_DISMISS_EVENT), so the transcript, Home's strip and an aside answer it as before.
 */
import { mount, unmount } from "svelte";
import BoxAskCard from "./BoxAskCard.svelte";
import type { Ask } from "./askTag";

export interface MountedAskCard {
  /** The state's line under the card (open: where the answer goes; closed: why it closed). */
  setNote(note: string): void;
  setSending(on: boolean): void;
  destroy(): void;
}

/** A short stable key for a question's words (the card keeps his half-typed answer under it). */
function hash(s: string): string {
  let h = 5381;
  for (let i = 0; i < s.length; i++) h = ((h << 5) + h + s.charCodeAt(i)) | 0;
  return (h >>> 0).toString(36);
}

/** Mount the question card into `host` for `ask`. `onsend` returns whether a transcript took the answer. Item
 *  1151: with `stage` (a message box takes it, `whose` the question's owner), the card has Add to reply. */
export function mountAskCard(
  host: HTMLElement,
  ask: Ask,
  note: string,
  on: {
    send: (answer: string) => boolean;
    dismiss: () => void;
    stage?: { whose: string; run: (answer: string, held: { picks: string[]; other: string; notes: Record<string, string> }) => boolean };
  },
): MountedAskCard {
  const props = $state({ note, sending: false });
  const stage = on.stage;
  const card = mount(BoxAskCard, {
    target: host,
    props: {
      ask,
      idBase: `box-${hash(`${ask.question}\n${ask.options.join("\n")}`)}`,
      whose: stage?.whose ?? null,
      onstage: stage ? (answer: string, held: { picks: string[]; other: string; notes: Record<string, string> }) => void stage.run(answer, held) : undefined,
      get note() {
        return props.note;
      },
      get sending() {
        return props.sending;
      },
      onsend: (answer: string) => {
        if (on.send(answer)) props.sending = true;
      },
      ondismiss: on.dismiss,
    },
  });
  return {
    setNote(n) {
      if (props.note !== n) props.note = n;
    },
    setSending(v) {
      if (props.sending !== v) props.sending = v;
    },
    destroy() {
      void unmount(card);
    },
  };
}
