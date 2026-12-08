/**
 * Item 851 (his words: "if it could still be like some sort of like colour behind it … clearly a different
 * section, even though it's answered"): a reply's `<ask>` box (askTag.ts) once he has answered it. The card
 * that answered it (TurnAsk) keeps its animation and goes as it always did; the box left in the reply then
 * settles into a filled card — an opaque surface and a soft shadow (app.css, `.nl-ask[data-answered]`), an
 * "Answered" mark in its head, and the answer he picked marked among the options (`data-picked`), or his
 * typed words under them (`data-said`) when they are none of the options.
 *
 * "Answered" is the rule `pendingAsk` uses: a message of his after the reply. His answer is that message's
 * words (the card sends `Label` or `Label (note: …)`, `answerText`). Only attributes are set, so liveHtml's
 * patch (which tolerates decorated nodes) and a redraw both leave it consistent: a redraw drops them and the
 * observer puts them back.
 */
import { mountAskCard, type MountedAskCard } from "./askCardMount.svelte";

/** Which option his answer picked: the longest label his words are, or begin with (a note may follow);
 *  -1 when his words are none of them. */
export function pickedOption(options: readonly string[], said: string): number {
  const s = said.trim();
  let best = -1;
  options.forEach((o, i) => {
    const label = o.trim();
    if (!label) return;
    const hit = s === label || s.startsWith(`${label} (note:`) || s.startsWith(`${label}\n`);
    if (hit && (best < 0 || label.length > options[best].trim().length)) best = i;
  });
  return best;
}

const SAID_MAX = 160;

/**
 * Item 859 (his words: "supposedly it seems like it's a question, yet there's no actual question. There's no
 * way to answer anything", and of his second shot, the box above the live card: "what was the point of this
 * shit appearing twice"). Every `<ask>` box is in exactly one of four states, and none is a dead end:
 *
 * - `answered` — a message of his follows (851's filled card, the pick marked);
 * - `live` — the question card (TurnAsk) is drawn under the transcript for it: the box is hidden, so the
 *   question shows once, as the card; it comes back as the answered card once he answers;
 * - `closed` — no answer of his, and the chat went on past it (a later question, or more words after it):
 *   a filled card that says so in one line, its options still buttons that choose an answer for its Send ↵;
 * - `open` — no answer and no card (an aside, a chat whose card is not drawn): filled, options are buttons.
 */
export type AskBoxState = "answered" | "live" | "open" | "closed";

export interface AskBoxFacts {
  /** His words after the reply; null while none follow. */
  said: string | null;
  /** The last `<ask>` box in the transcript. */
  last: boolean;
  /** A TurnAsk card is drawn in the transcript. */
  cardDrawn: boolean;
  /** Words of Claude's follow the box (in its reply or a later one). */
  laterWords: boolean;
  /** Item 1205: a turn after the box was rewound (or removed) — his answer is back in his box. */
  rewoundAfter?: boolean;
}

/** The note a box in each state carries (the line under its options); empty for none. */
// Item 1081: a pick only selects; Send ↵ (or Enter) sends — the notes say so.
// Item 1154: ~~"Pick an answer, then Send ↵ (or Enter) sends it as your next message."~~ — the old box's line; the
// box now holds the question card, whose line is the card's own.
export const ASK_OPEN_NOTE = "Your answer is sent as your next message.";
export const ASK_CLOSED_LATER_QUESTION = "Closed without your answer — a later question replaced it. Pick one, then Send ↵ to send it now.";
export const ASK_CLOSED_LATER_WORDS = "Closed without your answer — Claude carried on past it. Pick one, then Send ↵ to send it now.";
/** Item 1205: the box whose answer a rewind took away — no longer the live "needs you" card (`pendingAsk`). */
export const ASK_CLOSED_REWOUND = "Your answer to this was rewound — it is back in your message box. Pick one, then Send ↵ to send it now.";

/** Item 1081: the box's own Send button (added to an open or closed box; gone once it is live or answered). */
export const ASK_SEND_CLASS = "nl-ask-send";

/**
 * Item 1116 (his words: "the x no longer exists on the questionasking card and there's no other option"): a box
 * left open with no card drawn for it was a dead end — options only, no X, no way to type his own answer. An
 * open or closed box now carries the card's two ways out as well: an Other field (his own words; Enter or
 * Send ↵ sends them) and an X that dismisses it (ASK_DISMISS_EVENT — the transcript files it as 1032's
 * dismissal, so his next message tells the model per blocker 2379; untaken, the box still hides here), with a
 * "show" that brings it back (ASK_REOPEN_EVENT).
 */
export const ASK_OTHER_CLASS = "nl-ask-other";
export const ASK_X_CLASS = "nl-ask-x";
export const ASK_SHOW_CLASS = "nl-ask-show";
export const ASK_OTHER_PLACEHOLDER = "Other — type your own answer";
export const ASK_DISMISS_EVENT = "nl-ask-dismiss";
export const ASK_REOPEN_EVENT = "nl-ask-reopen";
/** Asked of the transcript as a box is drawn: is this question dismissed there? (`preventDefault` = yes.) */
export const ASK_DISMISSED_QUERY = "nl-ask-dismissed-query";
export interface AskDismissDetail {
  ask: { question: string; options: string[] };
}

function boxAsk(box: HTMLElement): { question: string; options: string[] } {
  const options = Array.from(box.querySelectorAll<HTMLElement>(".nl-ask-o > li")).map((x) => (x.textContent ?? "").trim());
  const question = (box.querySelector(".nl-ask-q")?.textContent ?? "").trim();
  return { question, options };
}

function otherText(box: HTMLElement): string {
  return (box.querySelector<HTMLInputElement>(`:scope > .${ASK_OTHER_CLASS}`)?.value ?? "").trim();
}

/** The box's Send button: added once, enabled only while an answer is chosen or typed. Idempotent. */
function ensureSend(box: HTMLElement): void {
  let b = box.querySelector<HTMLButtonElement>(`:scope > .${ASK_SEND_CLASS}`);
  if (!b) {
    b = box.ownerDocument.createElement("button");
    b.type = "button";
    b.className = ASK_SEND_CLASS;
    b.textContent = "Send ↵";
    const after = box.querySelector(`:scope > .${ASK_OTHER_CLASS}`) ?? box.querySelector(":scope > .nl-ask-o");
    if (after) after.after(b);
    else box.appendChild(b);
  }
  const off = (!box.querySelector(".nl-ask-o > li[data-chosen]") && !otherText(box)) || !!box.dataset.sending;
  if (b.disabled !== off) b.disabled = off;
}

/** Item 1116: the X, the Other field and the dismissed line's "show" on an open or closed box. Idempotent. */
function ensureWaysOut(box: HTMLElement): void {
  const doc = box.ownerDocument;
  if (!box.querySelector(`:scope > .${ASK_X_CLASS}`)) {
    const x = doc.createElement("button");
    x.type = "button";
    x.className = ASK_X_CLASS;
    x.setAttribute("aria-label", "Dismiss this question without answering");
    x.title = "Dismiss — no answer sent\nShow brings it back";
    x.textContent = "×";
    box.prepend(x);
  }
  if (!box.querySelector(`:scope > .${ASK_OTHER_CLASS}`)) {
    const input = doc.createElement("input");
    input.type = "text";
    input.className = ASK_OTHER_CLASS;
    input.placeholder = ASK_OTHER_PLACEHOLDER;
    input.setAttribute("aria-label", "Your own answer");
    const list = box.querySelector(":scope > .nl-ask-o");
    if (list) list.after(input);
    else box.appendChild(input);
  }
  if (!box.querySelector(`:scope > .${ASK_SHOW_CLASS}`)) {
    const show = doc.createElement("button");
    show.type = "button";
    show.className = ASK_SHOW_CLASS;
    show.textContent = "1 question dismissed · show";
    show.title = "Show the question again\nNothing was sent";
    box.appendChild(show);
  }
}

function dropSend(box: HTMLElement): void {
  box.querySelector(`:scope > .${ASK_SEND_CLASS}`)?.remove();
  box.querySelector(`:scope > .${ASK_X_CLASS}`)?.remove();
  box.querySelector(`:scope > .${ASK_OTHER_CLASS}`)?.remove();
  box.querySelector(`:scope > .${ASK_SHOW_CLASS}`)?.remove();
  if (box.dataset.dismissed !== undefined) delete box.dataset.dismissed;
}

/** Which state a box is in, and its note. */
export function askBoxState(f: AskBoxFacts): { state: AskBoxState; note: string } {
  if (f.said !== null) return { state: "answered", note: "" };
  if (f.last && f.cardDrawn) return { state: "live", note: "" };
  if (!f.last) return { state: "closed", note: ASK_CLOSED_LATER_QUESTION };
  if (f.laterWords) return { state: "closed", note: ASK_CLOSED_LATER_WORDS };
  if (f.rewoundAfter) return { state: "closed", note: ASK_CLOSED_REWOUND };
  return { state: "open", note: ASK_OPEN_NOTE };
}

/** The DOM event a box's (or a closed question card's) option sends: the transcript that can send his
 *  next message takes it (`preventDefault`) and sends `answer`; a pane, which cannot, leaves it. */
export const ASK_ANSWER_EVENT = "nl-ask-answer";
export interface AskAnswerDetail {
  answer: string;
  ask: { question: string; options: string[] };
}

/** Dispatch his pick from `from`; true when a transcript took it. */
export function sendAskAnswer(from: HTMLElement, detail: AskAnswerDetail): boolean {
  const e = new CustomEvent<AskAnswerDetail>(ASK_ANSWER_EVENT, { bubbles: true, cancelable: true, detail });
  from.dispatchEvent(e);
  return e.defaultPrevented;
}

/** Item 1151 (in a reply's box): asked once when the box's card is mounted — a transcript or Home's stage
 *  that owns a message box answers (`preventDefault`) with whose question it is; then the card has Add to reply. */
export const ASK_STAGE_QUERY = "nl-ask-stage-query";
export interface AskStageQuery {
  whose: string | null;
}
/** Item 1151: the card's Add to reply in a reply's box; the owner of the box stages it (`boxStage`). */
export const ASK_STAGE_EVENT = "nl-ask-stage";
export interface AskStageDetail {
  ask: { question: string; options: string[] };
  answer: string;
  held: { picks: string[]; other: string; notes: Record<string, string> };
}

/** Item 1154: the question card mounted in each open or closed box (`askCardMount`). */
const cards = new WeakMap<HTMLElement, MountedAskCard>();

/** Item 1154: an open or closed box holds the one question card; idempotent (its note follows the state). */
function ensureCard(box: HTMLElement, note: string): void {
  const have = cards.get(box);
  const host = box.querySelector<HTMLElement>(":scope > .nl-ask-card");
  if (have && host) {
    have.setNote(note);
    have.setSending(!!box.dataset.sending);
    return;
  }
  have?.destroy();
  const ask = boxAsk(box);
  if (!ask.question) return;
  const el = host ?? box.ownerDocument.createElement("div");
  el.className = "nl-ask-card";
  if (!host) box.appendChild(el);
  box.dataset.card = "1";
  // Item 1151: Add to reply here only when a message box owns this box's transcript (a pane: none).
  const q = new CustomEvent<AskStageQuery>(ASK_STAGE_QUERY, { bubbles: true, cancelable: true, detail: { whose: null } });
  box.dispatchEvent(q);
  const whose = q.defaultPrevented ? q.detail.whose : null;
  cards.set(
    box,
    mountAskCard(el, ask, note, {
      send: (answer) => {
        if (box.dataset.sending || !sendAskAnswer(box, { answer, ask })) return false;
        box.dataset.sending = "1";
        setTimeout(() => {
          if (box.dataset.state !== "answered") {
            delete box.dataset.sending;
            cards.get(box)?.setSending(false);
          }
        }, 5000);
        return true;
      },
      dismiss: () => {
        box.dispatchEvent(new CustomEvent<AskDismissDetail>(ASK_DISMISS_EVENT, { bubbles: true, cancelable: true, detail: { ask } }));
        box.dataset.dismissed = "1";
      },
      ...(whose
        ? {
            stage: {
              whose,
              run: (answer: string, held: AskStageDetail["held"]) => {
                const e = new CustomEvent<AskStageDetail>(ASK_STAGE_EVENT, { bubbles: true, cancelable: true, detail: { ask, answer, held } });
                box.dispatchEvent(e);
                return e.defaultPrevented;
              },
            },
          }
        : {}),
    }),
  );
}

/** Item 1154: the box is live or answered — its card goes. */
function dropCard(box: HTMLElement): void {
  cards.get(box)?.destroy();
  cards.delete(box);
  box.querySelector(":scope > .nl-ask-card")?.remove();
  if (box.dataset.card !== undefined) delete box.dataset.card;
}

/** Item 1154: every card mounted under `node` goes (its action ends). */
function dropCards(node: HTMLElement): void {
  for (const b of Array.from(node.querySelectorAll<HTMLElement>(".nl-ask"))) if (cards.has(b)) dropCard(b);
}

/** Put one unanswered box in `state` (live, open or closed): its attributes and its options' button roles. */
function markUnanswered(box: HTMLElement, state: Exclude<AskBoxState, "answered">, note: string): void {
  if (box.dataset.answered) delete box.dataset.answered;
  if (box.dataset.said !== undefined) delete box.dataset.said;
  if (box.dataset.state !== state) box.dataset.state = state;
  if (note) {
    if (box.dataset.note !== note) box.dataset.note = note;
  } else if (box.dataset.note !== undefined) delete box.dataset.note;
  const pickable = state !== "live";
  const lis = Array.from(box.querySelectorAll<HTMLElement>(".nl-ask-o > li"));
  markStack(box, lis);
  for (const li of lis) {
    if (li.dataset.picked) delete li.dataset.picked;
    if (pickable) {
      if (li.getAttribute("role") !== "button") li.setAttribute("role", "button");
      if (li.getAttribute("tabindex") !== "0") li.setAttribute("tabindex", "0");
      const pressed = li.dataset.chosen ? "true" : "false";
      if (li.getAttribute("aria-pressed") !== pressed) li.setAttribute("aria-pressed", pressed);
    } else {
      if (li.dataset.chosen) delete li.dataset.chosen;
      li.removeAttribute("role");
      li.removeAttribute("tabindex");
      li.removeAttribute("aria-pressed");
    }
  }
  if (pickable) {
    ensureWaysOut(box);
    ensureSend(box);
    ensureCard(box, note);
    // Item 1116: a question dismissed in this transcript stays dismissed when its reply is drawn again.
    if (box.dataset.dismissed === undefined) {
      const q = new CustomEvent<AskDismissDetail>(ASK_DISMISSED_QUERY, { bubbles: true, cancelable: true, detail: { ask: boxAsk(box) } });
      box.dispatchEvent(q);
      if (q.defaultPrevented) box.dataset.dismissed = "1";
    }
  } else {
    dropSend(box);
    dropCard(box);
  }
}

/** Words of Claude's after `box`: a later sibling in its reply with text, or a later reply's words. */
function wordsAfter(box: HTMLElement, node: HTMLElement, scope: Element): boolean {
  for (let n = box.nextElementSibling; n; n = n.nextElementSibling) if (n.textContent?.trim()) return true;
  for (const m of Array.from(scope.querySelectorAll<HTMLElement>(".markdown"))) {
    if (m === node || m.closest(".user-bubble") || (m.closest(".transcript") ?? m.ownerDocument.body) !== scope) continue;
    if (node.compareDocumentPosition(m) & Node.DOCUMENT_POSITION_FOLLOWING && m.textContent?.trim()) return true;
  }
  return false;
}

/**
 * Item 1205: a turn after `box` was rewound away — the transcript's "N messages rewound" line (`.rewound`) follows
 * it, or the transcript says so itself (`data-ask-rewound`: an aside, whose rewind takes its exchanges out rather
 * than drawing that line).
 */
function rewoundAfter(box: HTMLElement, scope: Element): boolean {
  if (scope instanceof HTMLElement && scope.dataset.askRewound !== undefined) return true;
  for (const r of Array.from(scope.querySelectorAll<HTMLElement>(".rewound"))) {
    if ((r.closest(".transcript") ?? r.ownerDocument.body) !== scope) continue;
    if (box.compareDocumentPosition(r) & Node.DOCUMENT_POSITION_FOLLOWING) return true;
  }
  return false;
}

/** Mark one box as answered with his words (null: answered, words unknown). Idempotent. */
export function settleBox(box: HTMLElement, said: string | null): void {
  if (box.dataset.answered !== "1") box.dataset.answered = "1";
  if (box.dataset.state !== "answered") box.dataset.state = "answered";
  if (box.dataset.note !== undefined) delete box.dataset.note;
  if (box.dataset.sending !== undefined) delete box.dataset.sending;
  dropSend(box);
  dropCard(box);
  const items = Array.from(box.querySelectorAll<HTMLElement>(".nl-ask-o > li"));
  markStack(box, items);
  const pick = said === null ? -1 : pickedOption(
    items.map((li) => li.textContent ?? ""),
    said,
  );
  items.forEach((li, i) => {
    li.removeAttribute("role");
    li.removeAttribute("tabindex");
    li.removeAttribute("aria-pressed");
    if (li.dataset.chosen) delete li.dataset.chosen;
    if (i === pick) {
      if (li.dataset.picked !== "1") li.dataset.picked = "1";
    } else if (li.dataset.picked) delete li.dataset.picked;
  });
  const typed = pick < 0 && said ? (said.length > SAID_MAX ? `${said.slice(0, SAID_MAX - 1)}…` : said) : "";
  if (typed) {
    if (box.dataset.said !== typed) box.dataset.said = typed;
  } else if (box.dataset.said !== undefined) delete box.dataset.said;
}

/** His first message after `node` in the transcript, or null while none follows. */
function nextSaid(node: HTMLElement): string | null {
  const scope = node.closest(".transcript") ?? node.ownerDocument.body;
  for (const b of Array.from(scope.querySelectorAll<HTMLElement>(".user-bubble"))) {
    // Item 859: an aside card floats inside the chat's transcript; its bubbles are not his answer here.
    if ((b.closest(".transcript") ?? b.ownerDocument.body) !== scope) continue;
    if (node.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) {
      return (b.querySelector(".user-text")?.textContent ?? b.textContent ?? "").trim();
    }
  }
  return null;
}

/**
 * Item 884, option A (his pick, "Lowk like control row more than console"; his worry: "make sure it'll still
 * look good w like longer answer choices"): short answers sit side by side as buttons; once any answer of a
 * card is longer than ASK_STACK_CHARS, every answer of that card stacks full width (the same buttons), so no
 * card mixes a short button with a wrapped one.
 */
export const ASK_STACK_CHARS = 40;
export function askStacks(options: readonly string[]): boolean {
  return options.some((o) => o.trim().length > ASK_STACK_CHARS);
}

/** Mark a box `data-stack` when its answers stack (askStacks). Idempotent. */
function markStack(box: HTMLElement, items: HTMLElement[]): void {
  const stack = askStacks(items.map((li) => li.textContent ?? ""));
  if (stack) {
    if (box.dataset.stack !== "1") box.dataset.stack = "1";
  } else if (box.dataset.stack !== undefined) delete box.dataset.stack;
}

/** Item 884: the answer number a key press names (1–9, no modifier), else 0. */
export function numberKey(e: { key: string; metaKey?: boolean; ctrlKey?: boolean; altKey?: boolean }): number {
  if (e.metaKey || e.ctrlKey || e.altKey || !/^[1-9]$/.test(e.key)) return 0;
  return Number(e.key);
}

/** The action on a reply's Markdown: settles its `<ask>` boxes once he has answered. */
export function askSettled(node: HTMLElement) {
  let frame = 0;
  const run = () => {
    frame = 0;
    const boxes = Array.from(node.querySelectorAll<HTMLElement>(".nl-ask"));
    if (!boxes.length) return;
    const said = nextSaid(node);
    if (said === null) {
      // Item 859: unanswered — live (the card shows it), closed, or open; never a bare dead box.
      const scope = node.closest(".transcript") ?? node.ownerDocument.body;
      // Only this transcript's own (an aside's transcript may sit inside the chat's).
      const mine = (el: Element) => (el.closest(".transcript") ?? el.ownerDocument.body) === scope;
      const all = Array.from(scope.querySelectorAll<HTMLElement>(".nl-ask")).filter(mine);
      // Item 1154: a card mounted in a box (`ensureCard`) is not the transcript's card.
      const cardDrawn = Array.from(scope.querySelectorAll("[data-turn-ask]")).some((el) => mine(el) && !el.closest(".nl-ask"));
      for (const b of boxes) {
        const { state, note } = askBoxState({ said, last: all[all.length - 1] === b, cardDrawn, laterWords: wordsAfter(b, node, scope), rewoundAfter: rewoundAfter(b, scope) });
        markUnanswered(b, state as Exclude<AskBoxState, "answered">, note);
      }
      return;
    }
    // The last block is the question the card answered; an earlier one in the same reply passed unanswered.
    boxes.forEach((b, i) => settleBox(b, i === boxes.length - 1 ? said : null));
  };
  const soon = () => {
    if (!frame) frame = requestAnimationFrame(run);
  };
  run();
  // Watched only while the reply holds a box: his answer arrives as a new bubble below, later.
  let watch: MutationObserver | null = null;
  const arm = () => {
    const has = !!node.querySelector(".nl-ask");
    if (has && !watch) {
      watch = new MutationObserver(soon);
      watch.observe(node.closest(".transcript") ?? node.ownerDocument.body, { childList: true, subtree: true });
    } else if (!has && watch) {
      watch.disconnect();
      watch = null;
    }
  };
  arm();
  const own = new MutationObserver(() => {
    arm();
    soon();
  });
  own.observe(node, { childList: true });
  const picks = askPicks(node);
  return {
    destroy() {
      if (frame) cancelAnimationFrame(frame);
      watch?.disconnect();
      own.disconnect();
      picks.destroy();
      dropCards(node);
    },
  };
}

/** An open or closed box's options as buttons on `node` (item 859); see `askSettled`. */
function askPicks(node: HTMLElement): { destroy(): void } {
  // Item 859: an open or closed box's option is a button. Item 1081 (his words: "I clicked one of the answer
  // choice and it immediately just sent it"): a click, Space or its number key (item 884) only *chooses* an
  // answer (marked `data-chosen`); the box's Send ↵ — or Enter while one is chosen — sends the chosen answer's
  // words as his next message through the transcript (ASK_ANSWER_EVENT); greyed until his message lands, or 5 s
  // if refused.
  const timers = new Set<ReturnType<typeof setTimeout>>();
  const choose = (box: HTMLElement, li: HTMLElement) => {
    for (const x of Array.from(box.querySelectorAll<HTMLElement>(".nl-ask-o > li"))) {
      if (x === li) {
        x.dataset.chosen = "1";
        x.setAttribute("aria-pressed", "true");
      } else if (x.dataset.chosen) {
        delete x.dataset.chosen;
        x.setAttribute("aria-pressed", "false");
      }
    }
    // Item 1116: one answer at a time — a picked option clears his typed one.
    const other = box.querySelector<HTMLInputElement>(`:scope > .${ASK_OTHER_CLASS}`);
    if (other && other.value) other.value = "";
    ensureSend(box);
  };
  const send =(box: HTMLElement) => {
    if (box.dataset.sending) return;
    // Item 1116: his own words in Other win over a chosen option (typing clears the choice anyway).
    const typed = otherText(box);
    const li = box.querySelector<HTMLElement>(".nl-ask-o > li[data-chosen]");
    if (!typed && !li) return;
    const answer = typed || (li?.textContent ?? "").trim();
    if (!answer || !sendAskAnswer(box, { answer, ask: boxAsk(box) })) return;
    box.dataset.sending = "1";
    ensureSend(box);
    const t = setTimeout(() => {
      timers.delete(t);
      if (box.dataset.state !== "answered") {
        delete box.dataset.sending;
        ensureSend(box);
      }
    }, 5000);
    timers.add(t);
  };
  const pick = (e: Event) => {
    const target = e.target as HTMLElement | null;
    const box = target?.closest?.<HTMLElement>(".nl-ask");
    if (!box || !node.contains(box)) return;
    // Item 1154: the mounted card handles its own clicks and keys (its Send and X raise the box's events).
    if (target?.closest(".nl-ask-card")) return;
    if (box.dataset.state !== "open" && box.dataset.state !== "closed") return;
    const key = e instanceof KeyboardEvent ? e : null;
    // Item 1116: the X dismisses (the transcript files it; untaken, it hides here all the same); "show" undoes.
    if (!key && target?.closest(`.${ASK_X_CLASS}`)) {
      e.preventDefault();
      box.dispatchEvent(new CustomEvent<AskDismissDetail>(ASK_DISMISS_EVENT, { bubbles: true, cancelable: true, detail: { ask: boxAsk(box) } }));
      box.dataset.dismissed = "1";
      return;
    }
    if (!key && target?.closest(`.${ASK_SHOW_CLASS}`)) {
      e.preventDefault();
      delete box.dataset.dismissed;
      box.dispatchEvent(new CustomEvent<AskDismissDetail>(ASK_REOPEN_EVENT, { bubbles: true, cancelable: true, detail: { ask: boxAsk(box) } }));
      return;
    }
    // Item 1116: keys typed in Other are words, not number picks; Enter sends them.
    if (target?.closest(`.${ASK_OTHER_CLASS}`)) {
      if (key?.key === "Enter" && !key.isComposing && !key.shiftKey) {
        e.preventDefault();
        send(box);
      }
      return;
    }
    if (key && (key.metaKey || key.ctrlKey || key.altKey)) return;
    if (!key && target?.closest(`.${ASK_SEND_CLASS}`)) {
      e.preventDefault();
      send(box);
      return;
    }
    // Enter sends the chosen answer; with none chosen it chooses the focused one.
    if (key?.key === "Enter" && !key.isComposing && box.querySelector(".nl-ask-o > li[data-chosen]")) {
      e.preventDefault();
      send(box);
      return;
    }
    let li = target?.closest?.<HTMLElement>(".nl-ask-o > li") ?? null;
    const digit = key ? numberKey(key) : 0;
    if (digit) {
      const nth = box.querySelectorAll<HTMLElement>(".nl-ask-o > li")[digit - 1];
      if (!nth) return;
      li = nth;
      nth.focus?.();
    } else if (key && key.key !== "Enter" && key.key !== " ") return;
    if (!li || !box.contains(li)) return;
    e.preventDefault();
    if (box.dataset.sending) return;
    choose(box, li);
  };
  // Item 1116: typing in Other clears a chosen option (one answer at a time) and wakes Send.
  const typed = (e: Event) => {
    const input = (e.target as HTMLElement | null)?.closest?.<HTMLInputElement>(`.${ASK_OTHER_CLASS}`);
    const box = input?.closest<HTMLElement>(".nl-ask");
    if (!input || !box || !node.contains(box)) return;
    if (input.value.trim()) {
      for (const x of Array.from(box.querySelectorAll<HTMLElement>(".nl-ask-o > li[data-chosen]"))) {
        delete x.dataset.chosen;
        x.setAttribute("aria-pressed", "false");
      }
    }
    ensureSend(box);
  };
  node.addEventListener("click", pick);
  node.addEventListener("keydown", pick);
  node.addEventListener("input", typed);
  return {
    destroy() {
      node.removeEventListener("click", pick);
      node.removeEventListener("keydown", pick);
      node.removeEventListener("input", typed);
      for (const t of timers) clearTimeout(t);
    },
  };
}

/**
 * Item 994 (the 991 follow-up; 991's shot 02 showed it): Home's reply strip draws Home's last reply with
 * `renderReply`, so an `<ask>` block came out as the "Question for you" box — and the chat's own question
 * card (TurnAskHost) sat right under it: the question twice. The strip is no transcript (`askSettled` reads
 * a transcript's bubbles and cards), so this action gives its boxes 859's states from what the strip knows:
 * the strip holds only replies after his last message (`lastExchange`), so none is answered. The last box,
 * while the card is drawn for it, is `live` (hidden: the question shows once, as the answerable card); with
 * no card (a turn still runs) it is `open`, and an earlier box, or one Claude carried on past, is `closed` —
 * both with their options as buttons that choose, and a Send ↵ that sends (ASK_ANSWER_EVENT, which the strip takes).
 */
export function askInStrip(node: HTMLElement, cardDrawn: boolean) {
  let card = cardDrawn;
  const run = () => {
    const boxes = Array.from(node.querySelectorAll<HTMLElement>(".nl-ask"));
    boxes.forEach((b, i) => {
      let later = false;
      for (let n = b.nextElementSibling; n && !later; n = n.nextElementSibling) later = !!n.textContent?.trim();
      const { state, note } = askBoxState({ said: null, last: i === boxes.length - 1, cardDrawn: card, laterWords: later });
      markUnanswered(b, state as Exclude<AskBoxState, "answered">, note);
    });
  };
  run();
  // The reply is redrawn as it streams ({@html} replaces the children).
  const own = new MutationObserver(run);
  own.observe(node, { childList: true });
  const picks = askPicks(node);
  return {
    update(next: boolean) {
      card = next;
      run();
    },
    destroy() {
      own.disconnect();
      picks.destroy();
      dropCards(node);
    },
  };
}

/**
 * Item 859's class (every card that asks him something): the CLI's AskUserQuestion call that closed without
 * his answer — turned down or timed out (`denied`), returned with no answer in it, or left without a result
 * when its turn ended. Null while it is still waiting or once he answered. AskAnswered draws the closed card
 * from this, its options buttons that send the pick as his next message.
 */
export function closedAskReason(
  call: { denied?: boolean; result?: { content?: string | null } | null },
  hasAnswers: boolean,
  waiting: boolean,
  ended: boolean,
): string | null {
  if (waiting || hasAnswers) return null;
  if (call.denied) return "Closed without your answer — the question was turned down or timed out before you answered.";
  if (call.result) return "Closed without your answer — the question returned with no answer in it.";
  if (ended) return "Closed without your answer — the turn ended before you answered.";
  return null;
}

/** What a pick on a closed card sends: the label alone for one question, `Header: label` for several. */
export function closedPickText(header: string, label: string, several: boolean): string {
  return several ? `${header}: ${label}` : label;
}
