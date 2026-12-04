/**
 * Item 1032 on the phone (asides and the phone mirror the main chat — his rule): the phone draws a reply's
 * `<ask>` as a box in the reply's Markdown (`askTag`'s renderer), not as the Mac's card, so the X lives on that
 * box. Only the chat's newest reply's box takes one (an older question is past). A dismissed box folds to one
 * line, "1 question dismissed · show"; Show unfolds it. The phone keeps its own dismissals (this page's
 * localStorage, by chat + the reply's time + the question) and tells the Mac (`dismiss_ask` / `reopen_ask`),
 * whose next message in the chat tells the model the question was dismissed, not answered.
 */

import { mountPhoneCard, type PhoneCard, type PhoneCardActs } from "./phoneAskCard";

export const PHONE_DISMISS_KEY = "nightloom.phone.askDismissed";
/** At most this many kept (the oldest go first). */
export const PHONE_DISMISS_MAX = 60;

/** The key one box is kept under. */
export function boxKey(chat: string, at: string | null | undefined, question: string): string {
  return `${chat}|${at ?? ""}|${question}`;
}

export function loadPhoneDismissed(storage: Pick<Storage, "getItem"> | null): string[] {
  try {
    const v = JSON.parse(storage?.getItem(PHONE_DISMISS_KEY) ?? "[]") as unknown;
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export function savePhoneDismissed(keys: readonly string[], storage: Pick<Storage, "setItem"> | null): void {
  try {
    storage?.setItem(PHONE_DISMISS_KEY, JSON.stringify(keys.slice(-PHONE_DISMISS_MAX)));
  } catch {
    // best-effort
  }
}

/** `keys` with `key` added (once, newest last) or taken off. */
export function toggled(keys: readonly string[], key: string, on: boolean): string[] {
  const rest = keys.filter((k) => k !== key);
  return on ? [...rest, key].slice(-PHONE_DISMISS_MAX) : rest;
}

export interface PhoneAskArg {
  chat: string | null;
  /** The reply's time (the key's middle part). */
  at: string | null | undefined;
  /** This reply is the chat's newest row: its box is the open question. */
  last: boolean;
  /** The dismissed boxes' keys (passed whole, so a change redraws). */
  keys: readonly string[];
  /** He pressed X (on: true) or Show (on: false). */
  set: (key: string, on: boolean, ask: { question: string; options: string[] }) => void;
  /** Item 1154 on the phone: the open box holds the Jarvis question card (the Mac's `TurnAsk`), whose Send sends
   *  the answer as his next message and whose *Add to reply* (item 1151) puts it in the phone's box. Without it
   *  (Home's scan page, an older caller), the quiet box as before. */
  card?: PhoneCardActs;
}

function askOf(box: HTMLElement): { question: string; options: string[] } {
  const question = (box.querySelector(".nl-ask-q")?.textContent ?? "").trim();
  const options = Array.from(box.querySelectorAll(".nl-ask-o > li")).map((li) => (li.textContent ?? "").trim());
  return { question, options };
}

/** Svelte action on a phone reply's Markdown: the X on its open question's box, and the folded line. */
export function phoneAskX(node: HTMLElement, first: PhoneAskArg) {
  let arg = first;
  /** Item 1154 (phone): the card mounted in each open box. */
  const cards = new Map<HTMLElement, PhoneCard>();
  const drop = (box: HTMLElement) => {
    cards.get(box)?.destroy();
    cards.delete(box);
    box.querySelector(":scope > .nl-ask-card")?.remove();
    if (box.dataset.card !== undefined) delete box.dataset.card;
  };
  const run = () => {
    const boxes = Array.from(node.querySelectorAll<HTMLElement>(".nl-ask"));
    // A redraw ({@html}) replaced the boxes: the cards of the old ones go.
    for (const b of [...cards.keys()]) if (!boxes.includes(b)) drop(b);
    boxes.forEach((box, i) => {
      const open = arg.last && !!arg.chat && i === boxes.length - 1;
      let x = box.querySelector<HTMLButtonElement>(":scope > .nl-ask-x");
      let line = box.querySelector<HTMLElement>(":scope > .nl-ask-folded");
      if (!open) {
        x?.remove();
        line?.remove();
        drop(box);
        if (box.dataset.dismissed !== undefined) delete box.dataset.dismissed;
        return;
      }
      const ask = askOf(box);
      const key = boxKey(arg.chat!, arg.at, ask.question);
      if (arg.card && ask.question && !cards.has(box)) {
        const host = node.ownerDocument.createElement("div");
        host.className = "nl-ask-card";
        box.append(host);
        box.dataset.card = "1";
        cards.set(
          box,
          mountPhoneCard(host, ask, key, {
            send: (answer) => arg.card?.send(ask, answer),
            stage: (answer) => arg.card?.stage(ask, answer),
            dismiss: () => {
              arg.set(key, true, ask);
              run();
            },
          }),
        );
      } else if (!arg.card && cards.has(box)) drop(box);
      if (!x) {
        x = node.ownerDocument.createElement("button");
        x.type = "button";
        x.className = "nl-ask-x";
        x.setAttribute("aria-label", "Dismiss this question without answering");
        x.textContent = "×";
        box.prepend(x);
      }
      if (!line) {
        line = node.ownerDocument.createElement("div");
        line.className = "nl-ask-folded";
        const words = node.ownerDocument.createElement("span");
        words.textContent = "1 question dismissed · ";
        const show = node.ownerDocument.createElement("button");
        show.type = "button";
        show.className = "nl-ask-show";
        show.textContent = "show";
        line.append(words, show);
        box.append(line);
      }
      x.onclick = (e) => {
        e.stopPropagation();
        arg.set(key, true, askOf(box));
        run();
      };
      const show = line.querySelector<HTMLButtonElement>(".nl-ask-show");
      if (show)
        show.onclick = (e) => {
          e.stopPropagation();
          arg.set(key, false, askOf(box));
          run();
        };
      const on = arg.keys.includes(key);
      if (on) {
        if (box.dataset.dismissed !== "1") box.dataset.dismissed = "1";
      } else if (box.dataset.dismissed !== undefined) delete box.dataset.dismissed;
    });
  };
  run();
  // The reply is redrawn ({@html} replaces the children); our own nodes' changes are skipped.
  const own = new MutationObserver((list) => {
    if (list.every((m) => [...m.addedNodes, ...m.removedNodes].every((n) => n instanceof HTMLElement && /nl-ask-(x|folded|card)/.test(n.className)))) return;
    run();
  });
  own.observe(node, { childList: true });
  return {
    update(next: PhoneAskArg) {
      arg = next;
      run();
    },
    destroy() {
      own.disconnect();
      for (const b of [...cards.keys()]) drop(b);
    },
  };
}
