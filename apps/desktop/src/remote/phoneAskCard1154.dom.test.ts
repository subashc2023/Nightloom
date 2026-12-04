// Item 1154 on the phone (+ item 1151's Add to reply there): the open question in a phone reply is the Mac's
// Jarvis card (TurnAsk), mounted in the reply's box; Send sends, X dismisses, Add to reply puts the question and
// answer into the phone's box text at its caret (the phone's box holds plain text, not chips).
import { afterEach, describe, expect, it } from "vitest";
import { flushSync } from "svelte";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { boxKey, phoneAskX, type PhoneAskArg } from "./askDismissPhone";
import { phoneStaged } from "./phoneAskCard";
import { renderMarkdown } from "../lib/markdown";

const Q = "Should I read the three in full now?";
const REPLY = `Here is where it stands.\n\n<ask>\n${Q}\n- Yes, read them now\n- No, leave it\n</ask>`;
const CHAT = "chat-phone-1154";

afterEach(() => {
  document.body.innerHTML = "";
});

function draw(withCard: boolean) {
  const node = document.createElement("div");
  node.innerHTML = renderMarkdown(REPLY, { breaks: true, localImagesAsText: true });
  document.body.appendChild(node);
  const sent: string[] = [];
  const staged: string[] = [];
  let keys: string[] = [];
  const arg = (): PhoneAskArg => ({
    chat: CHAT,
    at: "t1",
    last: true,
    keys,
    set: (key, on) => {
      keys = on ? [...keys, key] : keys.filter((k) => k !== key);
      act.update(arg());
    },
    ...(withCard ? { card: { send: (_a, answer) => void sent.push(answer), stage: (_a, answer) => void staged.push(answer) } } : {}),
  });
  const act = phoneAskX(node, arg());
  flushSync();
  return { node, box: node.querySelector<HTMLElement>(".nl-ask")!, sent, staged, keys: () => keys, act, arg };
}

describe("item 1154 on the phone: the open question is the Jarvis card", () => {
  it("the card is mounted in the box (the box marked so its own parts are not drawn)", () => {
    const { box, act } = draw(true);
    expect(box.dataset.card).toBe("1");
    const card = box.querySelector(".nl-ask-card .turn-ask");
    expect(card).not.toBeNull();
    expect(card!.textContent?.toLowerCase()).toContain("needs you");
    expect(card!.querySelector(".ta-send")).not.toBeNull();
    expect(card!.querySelector(".ta-stage")).not.toBeNull();
    act.destroy();
    expect(box.querySelector(".nl-ask-card")).toBeNull();
  });

  it("Send sends the picked answer; Add to reply stages it", () => {
    const { box, sent, staged, act } = draw(true);
    box.querySelectorAll<HTMLElement>(".nl-ask-card .aq-opt:not(.aq-other)")[1]!.click();
    flushSync();
    box.querySelector<HTMLButtonElement>(".nl-ask-card .ta-stage")!.click();
    expect(staged).toEqual(["No, leave it"]);
    box.querySelectorAll<HTMLElement>(".nl-ask-card .aq-opt:not(.aq-other)")[0]!.click();
    flushSync();
    box.querySelector<HTMLButtonElement>(".nl-ask-card .ta-send")!.click();
    expect(sent).toEqual(["Yes, read them now"]);
    act.destroy();
  });

  it("the card's X dismisses as the box's X did (folded line, show brings it back)", () => {
    const { box, keys, act } = draw(true);
    box.querySelector<HTMLButtonElement>(".nl-ask-card .ta-x")!.click();
    flushSync();
    expect(keys()).toEqual([boxKey(CHAT, "t1", Q)]);
    expect(box.dataset.dismissed).toBe("1");
    box.querySelector<HTMLButtonElement>(".nl-ask-show")!.click();
    expect(box.dataset.dismissed).toBeUndefined();
    act.destroy();
  });

  it("an older reply (not the newest) has no card; without `card` the quiet box stays", () => {
    const a = draw(true);
    a.act.update({ ...a.arg(), last: false });
    expect(a.box.querySelector(".nl-ask-card")).toBeNull();
    expect(a.box.dataset.card).toBeUndefined();
    a.act.destroy();
    const b = draw(false);
    expect(b.box.querySelector(".nl-ask-card")).toBeNull();
    expect(b.box.querySelector(".nl-ask-x")).not.toBeNull();
    b.act.destroy();
  });

  it("the main chat and the aside sheet both hand the card in", () => {
    const dir = join(__dirname);
    expect(readFileSync(join(dir, "Remote.svelte"), "utf8")).toContain("card: phoneCard }}");
    expect(readFileSync(join(dir, "AsideSheet.svelte"), "utf8")).toContain("set: setDismissed, card }}");
  });
});

describe("item 1151 on the phone: Add to reply into the box's text", () => {
  it("at the caret, its own paragraph; at the end with no caret; into an empty box", () => {
    expect(phoneStaged("Before after", 6, { question: "Q?" }, "A")).toEqual({ text: "Before\n\n> Q?\n\nA\n\nafter", caret: 15 });
    expect(phoneStaged("Words", null, { question: "Q?" }, "A").text).toBe("Words\n\n> Q?\n\nA");
    expect(phoneStaged("", 0, { question: "Q?" }, "A").text).toBe("> Q?\n\nA");
  });
});
