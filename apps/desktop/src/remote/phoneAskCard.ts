/**
 * Item 1154 on the phone (left out of its first fix, done in the 1147 + 1151 integration): the phone drew a
 * reply's open question as the quiet "Question for you" box. Now that box holds the one question card — the Mac's
 * `TurnAsk`, Jarvis on the phone too — as every Mac box does (`askCardMount`). The box's own parts stay in the
 * DOM (askDismissPhone's X and folded line, the question's words) and are not drawn while the card is
 * (Remote.svelte, `.nl-ask[data-card]`).
 *
 * The card's Send sends the answer as his next message (the page's own send path); its X dismisses as the box's
 * X did. Item 1151's *Add to reply*: the phone's box holds a draft, but as plain text (no chips), so the answer goes
 * into that text at the box's caret — the question quoted and his answer under it, as the Mac's chip compiles at
 * send (`answerBlock`) — where he can read and edit it before he sends.
 */
import { mount, unmount } from "svelte";
import TurnAsk from "../lib/TurnAsk.svelte";
import { answerBlock } from "../lib/stagedAnswers.svelte";
import type { Ask } from "../lib/askTag";

export interface PhoneCardActs {
  /** Send `answer` to `ask`: the chat's next message (an aside: a new ask, the question quoted with it). */
  send: (ask: Ask, answer: string) => void;
  /** Add to reply: `answer` to `ask` into the phone's box. */
  stage: (ask: Ask, answer: string) => void;
}

export interface PhoneCard {
  destroy(): void;
}

/** A short stable key (the card keeps his half-typed answer under it). */
function hash(s: string): string {
  let h = 5381;
  for (let i = 0; i < s.length; i++) h = ((h << 5) + h + s.charCodeAt(i)) | 0;
  return (h >>> 0).toString(36);
}

export function mountPhoneCard(host: HTMLElement, ask: Ask, key: string, on: { send: (answer: string) => void; stage: (answer: string) => void; dismiss: () => void }): PhoneCard {
  const card = mount(TurnAsk, {
    target: host,
    props: {
      ask,
      idBase: `phone-${hash(key)}`,
      note: "Your answer is sent as your next message.",
      onsend: on.send,
      ondismiss: on.dismiss,
      onstage: (answer: string) => on.stage(answer),
    },
  });
  return {
    destroy() {
      void unmount(card);
    },
  };
}

/** The phone's box text after Add to reply: the answer block at `caret` (else the end), its own paragraph — a
 *  blank line between it and his words on either side. Pure. */
export function phoneStaged(draft: string, caret: number | null | undefined, ask: Pick<Ask, "question">, answer: string): { text: string; caret: number } {
  const at = caret === null || caret === undefined || caret < 0 || caret > draft.length ? draft.length : caret;
  const before = draft.slice(0, at).replace(/\s+$/, "");
  const after = draft.slice(at).replace(/^\s+/, "");
  const block = answerBlock({ question: ask.question, answer });
  const head = before ? `${before}\n\n${block}` : block;
  return { text: after ? `${head}\n\n${after}` : head, caret: head.length };
}
