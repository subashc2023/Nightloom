// @vitest-environment happy-dom
/*
 * Item 1032 (his words: "an x in the top right … if i dont wanna answer it but ima be in the chat for a while
 * and dont wana see it every time"): the question card's X. Drawn and read back from the DOM: X hides the card
 * in that chat and keeps it hidden (the store survives a remount, as a reload reads it), Undo and "show" bring
 * it back with his half-typed answer, and the model-facing path: his next message carries the "dismissed"
 * block, which his bubble never draws as his words. The phone's box gets the same X.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import "./asides.svelte";
import { app } from "./state.svelte";
import TurnAskHost from "./TurnAskHost.svelte";
import { dismissedAsks, isDismissed, reopenAsk, restoreDismiss, takeDismissNote, dismissAsk } from "./askDismiss.svelte";
import { ASK_DISMISS_KEY, ASK_DISMISS_OPEN, dismissNoteText, loadDismissed, splitDismissNote } from "./askDismiss";
import { withNote, noteText } from "./asideNotes";
import { splitAttachNote } from "./keep";
import { needsNow } from "./needsBoard.svelte";
import { phoneAskX, boxKey, toggled } from "../remote/askDismissPhone";
import { renderMarkdown } from "./markdown";

const Q = "Should I read the three in full now?";
const REPLY = `Here is where it stands.

<ask>
${Q}
- Yes, read them now
- No, leave it
</ask>`;
const CHAT = "chat-1032";

let root: ReturnType<typeof mount> | null = null;
function draw() {
  root = mount(TurnAskHost, { target: document.body });
  flushSync();
}
function card(): HTMLElement | null {
  return document.body.querySelector(".turn-ask");
}
function typeOther(text: string) {
  const ta = document.body.querySelector<HTMLTextAreaElement>("textarea.aq-otherin")!;
  ta.value = text;
  ta.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

beforeEach(() => {
  localStorage.clear();
  for (const k of Object.keys(dismissedAsks)) delete dismissedAsks[k];
  app.view = "chat";
  app.activeSessionId = CHAT;
  app.busy = false;
  app.toasts = [];
  app.events = [
    { event: "user_message", text: "anything new?", at: "2026-11-28T22:00:00Z" },
    { event: "assistant_message", blocks: [{ type: "text", text: REPLY }], at: "2026-11-28T22:00:10Z" },
  ] as never;
});
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
});

describe("item 1032: the question card's X", () => {
  it("X hides the card in this chat, persisted; a one-line show brings it back with his half-typed answer", () => {
    draw();
    expect(card()).not.toBeNull();
    typeOther("half-typed thou");
    const x = document.body.querySelector<HTMLButtonElement>(".turn-ask .ta-x")!;
    expect(x).not.toBeNull();
    x.click();
    flushSync();
    expect(card()).toBeNull();
    const line = document.body.querySelector<HTMLElement>(".ta-dismissed")!;
    expect(line.textContent).toContain("1 question dismissed");
    // It keeps the reply's own <ask> box hidden (askSettled reads [data-turn-ask] as a drawn card).
    expect(line.hasAttribute("data-turn-ask")).toBe(true);
    // Stored per chat: a reload reads it back.
    expect(loadDismissed(localStorage)[CHAT]?.question).toBe(Q);
    // Not listed as waiting on him either.
    expect(needsNow().some((r) => r.ask?.question === Q)).toBe(false);
    // A remount (leaving and coming back) keeps it gone.
    unmount(root!);
    draw();
    expect(card()).toBeNull();
    document.body.querySelector<HTMLButtonElement>(".ta-d-show")!.click();
    flushSync();
    expect(card()).not.toBeNull();
    expect(document.body.querySelector<HTMLTextAreaElement>("textarea.aq-otherin")!.value).toBe("half-typed thou");
    expect(isDismissed(CHAT, { question: Q })).toBe(false);
  });

  it("Undo in the toast restores the card", () => {
    draw();
    document.body.querySelector<HTMLButtonElement>(".turn-ask .ta-x")!.click();
    flushSync();
    expect(card()).toBeNull();
    const t = app.toasts[app.toasts.length - 1]!;
    expect(t.text).toContain("Question dismissed");
    expect(t.action?.label).toBe("Undo");
    t.action!.run();
    flushSync();
    expect(card()).not.toBeNull();
  });

  it("a different, later question is not hidden by the dismissal", () => {
    dismissAsk(CHAT, { question: "an older question?", options: [] }, 0);
    draw();
    expect(card()).not.toBeNull();
  });
});

describe("item 1032: the model is told it was dismissed, not answered", () => {
  it("the next message takes the block once; a failed send puts it back", () => {
    dismissAsk(CHAT, { question: Q, options: ["Yes", "No"] }, 1);
    const n = takeDismissNote(CHAT)!;
    expect(n.text).toContain(ASK_DISMISS_OPEN);
    expect(n.text).toContain("dismissed your last question");
    expect(n.text).toContain("not an answer");
    expect(isDismissed(CHAT, { question: Q })).toBe(false);
    expect(takeDismissNote(CHAT)).toBeNull();
    restoreDismiss(CHAT, n.rec);
    expect(isDismissed(CHAT, { question: Q })).toBe(true);
    reopenAsk(CHAT);
    expect(takeDismissNote(CHAT)).toBeNull();
  });

  it("his bubble draws his words only — with or without an aside note after it", () => {
    const block = dismissNoteText({ question: Q });
    const sent = withNote("something else entirely", block);
    const s = splitAttachNote(sent);
    expect(s.said).toBe("something else entirely");
    expect(s.dismissed).toBe(Q);
    expect(s.note).toBe(block);
    const aside = noteText([{ id: "a", question: "q", changes: [{ path: "x.ts", added: 1, removed: 0, how: "edited" }], at: 0 }]);
    const both = splitAttachNote(withNote(sent, aside));
    expect(both.said).toBe("something else entirely");
    expect(both.dismissed).toBe(Q);
    expect(both.aside).toHaveLength(1);
    // His own text that merely mentions the tag stays his.
    expect(splitDismissNote(`about ${ASK_DISMISS_OPEN} tags`).question).toBeNull();
    expect(localStorage.getItem(ASK_DISMISS_KEY)).toBeNull();
  });
});

describe("item 1032: the phone's box gets the same X", () => {
  it("only the newest reply's box; X folds it to one line, show unfolds", () => {
    const node = document.createElement("div");
    node.innerHTML = renderMarkdown(REPLY, { breaks: true, localImagesAsText: true });
    document.body.appendChild(node);
    let keys: string[] = [];
    const sent: [boolean, string][] = [];
    const arg = () => ({ chat: CHAT, at: "t1", last: true, keys, set: (k: string, on: boolean, ask: { question: string }) => {
      keys = toggled(keys, k, on);
      sent.push([on, ask.question]);
      act.update(arg());
    } });
    const act = phoneAskX(node, arg());
    const box = node.querySelector<HTMLElement>(".nl-ask")!;
    expect(box).not.toBeNull();
    box.querySelector<HTMLButtonElement>(".nl-ask-x")!.click();
    expect(box.dataset.dismissed).toBe("1");
    expect(keys).toEqual([boxKey(CHAT, "t1", Q)]);
    box.querySelector<HTMLButtonElement>(".nl-ask-show")!.click();
    expect(box.dataset.dismissed).toBeUndefined();
    expect(sent).toEqual([[true, Q], [false, Q]]);
    // A reply that is no longer the newest has no X.
    act.update({ ...arg(), last: false });
    expect(box.querySelector(".nl-ask-x")).toBeNull();
    act.destroy();
  });
});
