// @vitest-environment happy-dom
/*
 * Item 1151 (his words: "add another option other than send that jus like adds it to my coming response but
 * doesn't send it"): the question card's Add to reply stages the answer as a chip in the box; Send carries the
 * question + answer at the chip's place; × brings the card back, ⌘Z restores, a click reopens to change; it
 * survives a reload; Other text and files go with it; a new question leaves the chip; asides alike; the
 * answered blocker is filed at send, never at staging.
 */
import { afterEach, beforeEach, describe, expect, it, vi, type MockInstance } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import "./asides.svelte";
import { app } from "./state.svelte";
import * as api from "./api";
import TurnAskHost from "./TurnAskHost.svelte";
import AnswerChips from "./AnswerChips.svelte";
import { readDraft, setDraftAttachments, setDraftSelection, setDraftText } from "./drafts.svelte";
import { turnAskFilesKey } from "./answerFiles";
import { fileAnswered } from "./needsBoard.svelte";
import {
  readStaged,
  resetStagedForTest,
  shiftAt,
  stagedIn,
  stagedMessage,
  STAGED_KEY,
  takeStaged,
  type StagedAnswer,
} from "./stagedAnswers.svelte";

const CHAT = "chat-1151";
const Q = "Which layout for the settings page?";
const OPTS = ["Tabs", "One long page"];
const REPLY = `Two ways.\n\n<ask>\n${Q}\n- ${OPTS[0]}\n- ${OPTS[1]}\n</ask>`;
const at = "2026-12-04T08:00:00Z";

let roots: ReturnType<typeof mount>[] = [];
let filed: MockInstance<typeof api.askFileAnswer>;
beforeEach(() => {
  localStorage.clear();
  resetStagedForTest();
  app.activeSessionId = CHAT;
  app.busy = false;
  app.view = "chat";
  app.project = { id: "p1", name: "Proj" } as never;
  app.sessions = [{ id: CHAT, title: "Settings chat" }] as never;
  app.events = [
    { event: "user_message", text: "which layout?", at },
    { event: "assistant_message", blocks: [{ type: "text", text: REPLY }], at },
  ] as never;
  setDraftText(CHAT, "");
  filed = vi.spyOn(api, "askFileAnswer").mockResolvedValue({ id: "2999", file: "x" });
});
afterEach(() => {
  for (const r of roots) unmount(r);
  roots = [];
  document.body.innerHTML = "";
  filed.mockRestore();
  app.project = null as never;
});

function host(props: Record<string, unknown> = {}) {
  const el = document.createElement("div");
  document.body.appendChild(el);
  roots.push(mount(TurnAskHost, { target: el, props }));
  flushSync();
  return el;
}
function chips(boxKey: string) {
  const el = document.createElement("div");
  document.body.appendChild(el);
  roots.push(mount(AnswerChips, { target: el, props: { boxKey } }));
  flushSync();
  return el;
}
function pick(el: HTMLElement, i: number) {
  el.querySelectorAll<HTMLElement>(".aq-opt:not(.aq-other)")[i]!.click();
  flushSync();
}
function addToReply(el: HTMLElement) {
  el.querySelector<HTMLButtonElement>(".ta-stage")!.click();
  flushSync();
}

describe("item 1151: the pure part", () => {
  const a = (over: Partial<StagedAnswer>): StagedAnswer => ({
    id: 1,
    whose: CHAT,
    index: 1,
    question: Q,
    options: OPTS,
    answer: "Tabs",
    picks: ["Tabs"],
    other: "",
    notes: {},
    files: [],
    ...over,
  });
  it("compiles the question + answer at the anchor: end, middle, start, empty box", () => {
    expect(stagedMessage([a({ at: 11 })], "I think so.")).toBe(`I think so.\n\n> ${Q}\n\nTabs`);
    expect(stagedMessage([a({ at: 6 })], "First. Then more.")).toBe(`First.\n\n> ${Q}\n\nTabs\n\nThen more.`);
    expect(stagedMessage([a({})], "After.")).toBe(`> ${Q}\n\nTabs\n\nAfter.`);
    expect(stagedMessage([a({})], "")).toBe(`> ${Q}\n\nTabs`);
    expect(stagedMessage([], "plain")).toBe("plain");
  });
  it("two at one place keep the order staged", () => {
    const two = [a({ id: 1, at: 3, answer: "Tabs" }), a({ id: 2, at: 3, question: "And colour?", answer: "Amber" })];
    expect(stagedMessage(two, "Ok.")).toBe(`Ok.\n\n> ${Q}\n\nTabs\n\n> And colour?\n\nAmber`);
  });
  it("the anchor moves with edits before it and clamps into a deletion", () => {
    expect(shiftAt(5, "hello world", "oh hello world", 0)).toBe(8);
    expect(shiftAt(5, "hello world", "hello world!!", 11)).toBe(5);
    expect(shiftAt(5, "hello world", "hd", 1)).toBe(1);
  });
});

describe("item 1151: Add to reply on the main chat's card", () => {
  it("a second button beside Send; staging puts a chip in the box and the card's place says so", () => {
    const el = host();
    expect(el.querySelector(".ta-stage")).not.toBeNull();
    expect(el.querySelector<HTMLButtonElement>(".ta-stage")!.disabled).toBe(true);
    setDraftText(CHAT, "Before. After.");
    setDraftSelection(CHAT, 7, 7);
    pick(el, 0);
    addToReply(el);
    expect(stagedIn(CHAT).map((s) => [s.answer, s.at])).toEqual([["Tabs", 7]]);
    expect(el.querySelector(".turn-ask")).toBeNull();
    expect(el.querySelector("[data-staged]")?.textContent).toContain("Answer added to your reply");
    // Nothing sent, nothing filed.
    expect(filed).not.toHaveBeenCalled();
    // Send: the compile puts it at the caret's place.
    const list = takeStaged(CHAT);
    expect(stagedMessage(list, readDraft(CHAT).text)).toBe(`Before.\n\n> ${Q}\n\nTabs\n\nAfter.`);
  });

  it("Shift+Enter on the card is Add to reply", () => {
    const el = host();
    pick(el, 1);
    el.querySelector(".turn-ask")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", shiftKey: true, bubbles: true, cancelable: true }));
    flushSync();
    expect(stagedIn(CHAT).map((s) => s.answer)).toEqual(["One long page"]);
  });

  it("× takes the chip out and the card comes back; ⌘Z restores the chip", () => {
    const el = host();
    pick(el, 0);
    addToReply(el);
    const c = chips(CHAT);
    expect(c.querySelector("[data-answer-chip] .ac-q")?.textContent).toContain("Which layout");
    expect(c.querySelector(".ac-a")?.textContent).toBe("Tabs");
    c.querySelector<HTMLButtonElement>(".ac-x")!.click();
    flushSync();
    expect(stagedIn(CHAT)).toEqual([]);
    expect(el.querySelector(".turn-ask")).not.toBeNull();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "z", metaKey: true, bubbles: true, cancelable: true }));
    flushSync();
    expect(stagedIn(CHAT).map((s) => s.answer)).toEqual(["Tabs"]);
    expect(el.querySelector(".turn-ask")).toBeNull();
  });

  it("clicking the chip reopens the card with his pick selected, to change it", () => {
    const el = host();
    pick(el, 1);
    addToReply(el);
    const c = chips(CHAT);
    c.querySelector<HTMLButtonElement>(".ac-open")!.click();
    flushSync();
    expect(stagedIn(CHAT)).toEqual([]);
    const card = el.querySelector(".turn-ask")!;
    expect(card).not.toBeNull();
    const checked = Array.from(card.querySelectorAll<HTMLInputElement>("input.aq-in")).map((i) => i.checked);
    expect(checked).toEqual([false, true]);
    expect(card.querySelector<HTMLButtonElement>(".ta-send")!.disabled).toBe(false);
  });

  it("Other text and files on the card go with it", () => {
    const el = host();
    const fk = turnAskFilesKey(`ta-${CHAT}-1`);
    setDraftAttachments(fk, [{ id: 9101, name: "plan.pdf", kind: "document", data: "AA==" } as never]);
    flushSync();
    const other = el.querySelector<HTMLTextAreaElement>("textarea.aq-otherin")!;
    other.value = "A sidebar instead";
    other.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    addToReply(el);
    expect(stagedIn(CHAT).map((s) => [s.answer, s.other, s.files])).toEqual([["A sidebar instead", "A sidebar instead", [9101]]]);
    expect(readDraft(CHAT).attachments.map((f) => f.id)).toContain(9101);
    expect(readDraft(fk).attachments).toEqual([]);
    // × gives the file back to the card.
    const c = chips(CHAT);
    c.querySelector<HTMLButtonElement>(".ac-x")!.click();
    flushSync();
    expect(readDraft(CHAT).attachments.map((f) => f.id)).not.toContain(9101);
    expect(readDraft(fk).attachments.map((f) => f.id)).toEqual([9101]);
  });

  it("a staged answer survives a reload (the store read back)", () => {
    const el = host();
    pick(el, 0);
    addToReply(el);
    const back = readStaged(localStorage.getItem(STAGED_KEY));
    expect(back[CHAT]?.map((s) => [s.question, s.answer, s.picks])).toEqual([[Q, "Tabs", ["Tabs"]]]);
    expect(back[CHAT]?.[0]?.file).toEqual({ chat: CHAT, name: "Settings chat", project: "p1", projectName: "Proj" });
  });

  it("a new question arriving keeps the chip and shows the new card", () => {
    const el = host();
    pick(el, 0);
    addToReply(el);
    app.events = [
      ...app.events,
      { event: "assistant_message", blocks: [{ type: "text", text: "<ask>\nAnd the colour?\n- Amber\n- Blue\n</ask>" }], at },
    ] as never;
    flushSync();
    expect(stagedIn(CHAT).map((s) => s.answer)).toEqual(["Tabs"]);
    expect(el.querySelector(".turn-ask")?.textContent).toContain("And the colour?");
  });

  it("typing before the chip's place moves it", () => {
    setDraftText(CHAT, "abc");
    setDraftSelection(CHAT, 3, 3);
    const el = host();
    pick(el, 0);
    addToReply(el);
    setDraftSelection(CHAT, 0, 0);
    setDraftText(CHAT, "XYabc");
    expect(stagedIn(CHAT)[0]?.at).toBe(5);
  });
});

describe("item 1151: the blocker is filed at send, not at staging", () => {
  it("staging files nothing; the send path files with the chat's project", async () => {
    const el = host();
    pick(el, 0);
    addToReply(el);
    expect(filed).not.toHaveBeenCalled();
    const [s] = takeStaged(CHAT);
    await fileAnswered(s!.file!, { question: s!.question, options: s!.options }, s!.answer);
    expect(filed).toHaveBeenCalledTimes(1);
    expect(filed.mock.calls[0]![0]).toBe("p1");
    expect((filed.mock.calls[0]![1] as { question: string; answer: string }).answer).toBe("Tabs");
  });
});

describe("item 1151: an aside's card stages into the aside's box", () => {
  it("the chip lands under the aside's box key; no blocker target", () => {
    const BOX = "aside:u-1151";
    const el = host({
      of: {
        key: "aside-ask-1151",
        pending: { ask: { question: Q, options: OPTS }, index: 4 },
        send: async () => true,
        note: "Your answer is sent as this aside's next question.",
        box: BOX,
      },
    });
    pick(el, 1);
    addToReply(el);
    expect(stagedIn(BOX).map((s) => [s.whose, s.answer, s.file])).toEqual([["aside-ask-1151", "One long page", null]]);
    expect(stagedIn(CHAT)).toEqual([]);
    expect(el.querySelector("[data-staged]")).not.toBeNull();
  });
});
