// @vitest-environment happy-dom
/*
 * Item 1116 (his words: "gang tf happened here the x no longer exists on the questionasking card and there's no
 * other option"): a main-chat question showed as the reply's open box — options and Send only, no X, no way to
 * type his own answer. Two halves, each driven in the DOM:
 *   1. the card (TurnAskHost) is drawn for the open chat whatever `app.view` says — it is only ever mounted
 *      inside the open chat's transcript;
 *   2. every open or closed box (the shape drawn when no card is: main chat, aside, Home strip) carries the
 *      card's ways out — an X that dismisses (into 1032's store, so his next message tells the model), "show"
 *      to bring it back, and an Other field whose words Send ↵ / Enter send.
 * Typing in the composer instead still answers: his next bubble settles the box (`answered`).
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import "./asides.svelte";
import { app } from "./state.svelte";
import TurnAskHost from "./TurnAskHost.svelte";
import {
  askInStrip,
  askSettled,
  ASK_ANSWER_EVENT,
  ASK_DISMISS_EVENT,
  ASK_DISMISSED_QUERY,
  ASK_OTHER_PLACEHOLDER,
  type AskAnswerDetail,
  type AskDismissDetail,
} from "./askSettled";
import { dismissedAsks } from "./askDismiss.svelte";
import { renderReply } from "./markdown";

const Q = "Was there a Module 5 homework that isn't in the notes yet?";
const OPTS = ["No, that's everything", "Yes, I'll add them now"];
const REPLY = `Answer by number.\n\n<ask>\n${Q}\n- ${OPTS[0]}\n- ${OPTS[1]}\n</ask>`;
const CHAT = "chat-1116";

let root: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  localStorage.clear();
  for (const k of Object.keys(dismissedAsks)) delete dismissedAsks[k];
  app.activeSessionId = CHAT;
  app.busy = false;
  app.events = [
    { event: "user_message", text: "start studying", at: "2026-12-03T18:09:53Z" },
    { event: "assistant_message", blocks: [{ type: "text", text: REPLY }], at: "2026-12-03T18:13:50Z" },
  ] as never;
});
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
  app.view = "chat";
});

describe("item 1116: the card is drawn for the open chat whatever the view", () => {
  for (const view of ["chat", "note", "graph"] as const) {
    it(`view "${view}": the card with its X and Other is there`, () => {
      app.view = view;
      root = mount(TurnAskHost, { target: document.body });
      flushSync();
      const card = document.body.querySelector(".turn-ask");
      expect(card).not.toBeNull();
      expect(document.body.querySelector(".ta-x")).not.toBeNull();
      expect(document.body.querySelector(".aq-other, textarea.aq-otherin")).not.toBeNull();
    });
  }

  it("no card while the chat's turn runs", () => {
    app.busy = true;
    root = mount(TurnAskHost, { target: document.body });
    flushSync();
    expect(document.body.querySelector(".turn-ask")).toBeNull();
    app.busy = false;
  });
});

function draw(kind: "transcript" | "strip") {
  const host = document.createElement("div");
  if (kind === "transcript") host.className = "transcript";
  const md = document.createElement("div");
  md.className = "markdown";
  md.innerHTML = renderReply(REPLY);
  host.appendChild(md);
  document.body.appendChild(host);
  const sent: AskAnswerDetail[] = [];
  const dismissed: AskDismissDetail[] = [];
  host.addEventListener(ASK_ANSWER_EVENT, (e) => {
    e.preventDefault();
    sent.push((e as CustomEvent<AskAnswerDetail>).detail);
  });
  host.addEventListener(ASK_DISMISS_EVENT, (e) => {
    e.preventDefault();
    dismissed.push((e as CustomEvent<AskDismissDetail>).detail);
  });
  const action = kind === "transcript" ? askSettled(md) : askInStrip(md, false);
  const b = md.querySelector<HTMLElement>(".nl-ask")!;
  return { host, md, b, sent, dismissed, action };
}

for (const kind of ["transcript", "strip"] as const) {
  describe(`item 1116: the open box's ways out (${kind === "transcript" ? "chat / aside transcript" : "Home strip"})`, () => {
    it("has an X and an Other field", () => {
      const { b, action } = draw(kind);
      expect(b.dataset.state).toBe("open");
      expect(b.querySelector(".nl-ask-x")).not.toBeNull();
      const other = b.querySelector<HTMLInputElement>(".nl-ask-other");
      expect(other).not.toBeNull();
      expect(other!.placeholder).toBe(ASK_OTHER_PLACEHOLDER);
      action.destroy();
    });

    it("X dismisses: the transcript hears it with the question, and the box folds to a 'show' line", () => {
      const { b, dismissed, action } = draw(kind);
      b.querySelector<HTMLButtonElement>(".nl-ask-x")!.click();
      expect(dismissed).toHaveLength(1);
      expect(dismissed[0].ask.question).toBe(Q);
      expect(dismissed[0].ask.options).toEqual(OPTS);
      expect(b.dataset.dismissed).toBe("1");
      const show = b.querySelector<HTMLButtonElement>(".nl-ask-show")!;
      expect(show).not.toBeNull();
      show.click();
      expect(b.dataset.dismissed).toBeUndefined();
      action.destroy();
    });

    it("Other: his typed words are sent with Send ↵, and with Enter; digits typed there are words", () => {
      const { b, sent, action } = draw(kind);
      const other = b.querySelector<HTMLInputElement>(".nl-ask-other")!;
      const send = b.querySelector<HTMLButtonElement>(".nl-ask-send")!;
      expect(send.disabled).toBe(true);
      // A chosen option is cleared by typing (one answer at a time).
      b.querySelectorAll<HTMLElement>(".nl-ask-o > li")[0].click();
      other.value = "2 more discussions, 7 and 8";
      other.dispatchEvent(new Event("input", { bubbles: true }));
      other.dispatchEvent(new KeyboardEvent("keydown", { key: "2", bubbles: true, cancelable: true }));
      expect(b.querySelector(".nl-ask-o > li[data-chosen]")).toBeNull();
      expect(send.disabled).toBe(false);
      send.click();
      expect(sent.map((d) => d.answer)).toEqual(["2 more discussions, 7 and 8"]);
      action.destroy();

      const again = draw(kind);
      const o2 = again.b.querySelector<HTMLInputElement>(".nl-ask-other")!;
      o2.value = "HW8 is up now";
      o2.dispatchEvent(new Event("input", { bubbles: true }));
      o2.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
      expect(again.sent.map((d) => d.answer)).toEqual(["HW8 is up now"]);
      again.action.destroy();
    });
  });
}

describe("item 1116: a dismissal survives the reply being drawn again; an answer drops the ways out", () => {
  it("a box the transcript says is dismissed is drawn dismissed", () => {
    const host = document.createElement("div");
    host.className = "transcript";
    host.addEventListener(ASK_DISMISSED_QUERY, (e) => {
      if ((e as CustomEvent<AskDismissDetail>).detail.ask.question === Q) e.preventDefault();
    });
    const md = document.createElement("div");
    md.className = "markdown";
    md.innerHTML = renderReply(REPLY);
    host.appendChild(md);
    document.body.appendChild(host);
    const action = askSettled(md);
    expect(md.querySelector<HTMLElement>(".nl-ask")!.dataset.dismissed).toBe("1");
    action.destroy();
  });

  it("his next message (typed in the composer) answers it: no X, no Other, no Send", async () => {
    const host = document.createElement("div");
    host.className = "transcript";
    const md = document.createElement("div");
    md.className = "markdown";
    md.innerHTML = renderReply(REPLY);
    host.appendChild(md);
    const bubble = document.createElement("div");
    bubble.className = "user-bubble";
    bubble.innerHTML = `<div class="user-text">Discussions 7 and 8 are missing</div>`;
    host.appendChild(bubble);
    document.body.appendChild(host);
    const action = askSettled(md);
    const b = md.querySelector<HTMLElement>(".nl-ask")!;
    expect(b.dataset.state).toBe("answered");
    expect(b.querySelector(".nl-ask-x, .nl-ask-other, .nl-ask-send, .nl-ask-show")).toBeNull();
    action.destroy();
  });
});
