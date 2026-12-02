// @vitest-environment happy-dom
/*
 * Item 1081 (his words: "I clicked one of the answer choice and it immediately just sent it. Like I cliked 1
 * and then it just sent 1 as my msg"): on every question card a click or a number key only *picks* an answer
 * (a visible selected state); Send ↵ — or Enter with one picked — sends, and what is sent is the answer's
 * words. Drawn and driven in the DOM: the turn-end card (TurnAsk, both looks), the reply's question box
 * (askSettled, chat / aside / Home strip), the closed AskUserQuestion card (AskAnswered), and the parse that
 * turns a bare-number answer into its words.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import "./asides.svelte";
import TurnAsk from "./TurnAsk.svelte";
import AskAnswered from "./AskAnswered.svelte";
import { askSettled, ASK_ANSWER_EVENT, type AskAnswerDetail } from "./askSettled";
import { setAskCardLook } from "./askCardLook.svelte";
import { extractAsk, numberedOption, parseAsk } from "./askTag";
import { renderReply } from "./markdown";

const ASK = { question: "Should I apply all of this?", options: ["Yes, apply all of it", "No, I want to argue some points first"] };

let roots: ReturnType<typeof mount>[] = [];
afterEach(() => {
  for (const r of roots) unmount(r);
  roots = [];
  document.body.innerHTML = "";
  setAskCardLook("rows");
});

function card(onsend: (a: string) => void, idBase = "t1081") {
  const target = document.createElement("div");
  document.body.appendChild(target);
  roots.push(mount(TurnAsk, { target, props: { ask: ASK, idBase, onsend } }));
  flushSync();
  return target;
}
const key = (el: Element, k: string) => {
  el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
  flushSync();
};

describe("item 1081: the turn-end card (TurnAsk)", () => {
  for (const look of ["rows", "buttons"] as const) {
    it(`${look}: a click picks and sends nothing; Send sends the option's words`, () => {
      setAskCardLook(look);
      const onsend = vi.fn();
      const t = card(onsend, `t-${look}`);
      const opts = [...t.querySelectorAll<HTMLElement>(".aq-opt:not(.aq-other)")];
      expect(opts).toHaveLength(2);
      opts[0].click();
      flushSync();
      expect(onsend).not.toHaveBeenCalled();
      expect(opts[0].classList.contains("on")).toBe(true);
      expect(opts[1].classList.contains("on")).toBe(false);
      // A second click on another answer moves the pick; still nothing sent.
      opts[1].click();
      flushSync();
      expect(onsend).not.toHaveBeenCalled();
      expect(t.querySelectorAll(".aq-opt.on")).toHaveLength(1);
      const send = t.querySelector<HTMLButtonElement>(".ta-send")!;
      expect(send).not.toBeNull();
      expect(send.disabled).toBe(false);
      send.click();
      expect(onsend).toHaveBeenCalledTimes(1);
      expect(onsend).toHaveBeenCalledWith("No, I want to argue some points first");
    });
  }

  it("Send is there but muted until an answer is picked", () => {
    setAskCardLook("buttons");
    const t = card(vi.fn(), "t-muted");
    expect(t.querySelector<HTMLButtonElement>(".ta-send")?.disabled).toBe(true);
  });

  it("a number key picks only; Enter with a pick sends its words", () => {
    const onsend = vi.fn();
    const t = card(onsend, "t-keys");
    const sec = t.querySelector(".aq-q")!;
    key(sec, "1");
    expect(onsend).not.toHaveBeenCalled();
    expect(t.querySelector(".aq-opt.on .aq-ol")?.textContent).toBe("Yes, apply all of it");
    key(sec, "Enter");
    expect(onsend).toHaveBeenCalledWith("Yes, apply all of it");
  });
});

describe("item 1081: the reply's question box (open, no card)", () => {
  function box() {
    const transcript = document.createElement("div");
    transcript.className = "transcript";
    const md = document.createElement("div");
    md.className = "markdown";
    md.innerHTML = renderReply(`Here is the plan.\n\n<ask>\n${ASK.question}\n- ${ASK.options[0]}\n- ${ASK.options[1]}\n</ask>`);
    transcript.appendChild(md);
    document.body.appendChild(transcript);
    const sent: AskAnswerDetail[] = [];
    transcript.addEventListener(ASK_ANSWER_EVENT, (e) => {
      e.preventDefault();
      sent.push((e as CustomEvent<AskAnswerDetail>).detail);
    });
    const action = askSettled(md);
    const b = md.querySelector<HTMLElement>(".nl-ask")!;
    return { b, sent, action };
  }

  it("a click chooses (data-chosen) and sends nothing; Send ↵ sends the words", () => {
    const { b, sent, action } = box();
    expect(b.dataset.state).toBe("open");
    const lis = [...b.querySelectorAll<HTMLElement>(".nl-ask-o > li")];
    const send = b.querySelector<HTMLButtonElement>(".nl-ask-send")!;
    expect(send).not.toBeNull();
    expect(send.disabled).toBe(true);
    lis[1].click();
    expect(sent).toHaveLength(0);
    expect(lis[1].dataset.chosen).toBe("1");
    expect(lis[1].getAttribute("aria-pressed")).toBe("true");
    expect(send.disabled).toBe(false);
    send.click();
    expect(sent.map((d) => d.answer)).toEqual([ASK.options[1]]);
    action.destroy();
  });

  it("a number key chooses only; Enter with a choice sends", () => {
    const { b, sent, action } = box();
    const lis = [...b.querySelectorAll<HTMLElement>(".nl-ask-o > li")];
    key(lis[0], "2");
    expect(sent).toHaveLength(0);
    expect(lis[1].dataset.chosen).toBe("1");
    expect(lis[0].dataset.chosen).toBeUndefined();
    key(lis[1], "Enter");
    expect(sent.map((d) => d.answer)).toEqual([ASK.options[1]]);
    action.destroy();
  });
});

describe("item 1081: the closed AskUserQuestion card (AskAnswered)", () => {
  it("a click chooses; Send ↵ sends the label; a number key chooses; Enter sends", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const sent: string[] = [];
    target.addEventListener(ASK_ANSWER_EVENT, (e) => {
      e.preventDefault();
      sent.push((e as CustomEvent<AskAnswerDetail>).detail.answer);
    });
    const call = {
      id: "c1081",
      name: "AskUserQuestion",
      input: { questions: [{ question: "Which layout?", header: "Layout", options: [{ label: "Tabs" }, { label: "Columns" }], multiSelect: false }] },
      denied: true,
      result: null,
    };
    roots.push(mount(AskAnswered, { target, props: { call: call as never, ended: true } }));
    flushSync();
    const picks = [...target.querySelectorAll<HTMLButtonElement>(".aa-pick")];
    expect(picks).toHaveLength(2);
    const send = target.querySelector<HTMLButtonElement>(".aa-send")!;
    expect(send.disabled).toBe(true);
    picks[1].click();
    flushSync();
    expect(sent).toHaveLength(0);
    expect(picks[1].classList.contains("on")).toBe(true);
    expect(picks[1].getAttribute("aria-pressed")).toBe("true");
    // A number key moves the choice, still sending nothing; Enter sends.
    key(picks[1], "1");
    expect(sent).toHaveLength(0);
    expect(picks[0].classList.contains("on")).toBe(true);
    key(picks[0], "Enter");
    expect(sent).toEqual(["Tabs"]);
  });

  it("Send ↵ sends the chosen label", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const sent: string[] = [];
    target.addEventListener(ASK_ANSWER_EVENT, (e) => {
      e.preventDefault();
      sent.push((e as CustomEvent<AskAnswerDetail>).detail.answer);
    });
    const call = {
      id: "c1081b",
      name: "AskUserQuestion",
      input: { questions: [{ question: "Which layout?", header: "Layout", options: [{ label: "Tabs" }, { label: "Columns" }], multiSelect: false }] },
      denied: true,
      result: null,
    };
    roots.push(mount(AskAnswered, { target, props: { call: call as never, ended: true } }));
    flushSync();
    target.querySelectorAll<HTMLButtonElement>(".aa-pick")[1].click();
    flushSync();
    target.querySelector<HTMLButtonElement>(".aa-send")!.click();
    flushSync();
    expect(sent).toEqual(["Columns"]);
  });
});

describe("item 1081: a bare-number answer carries its words", () => {
  it("expands '- 1' / '- 2' from the question's numbered prose", () => {
    expect(parseAsk("Which do you want: (1) keep the layout, or (2) switch to tabs?\n- 1\n- 2")).toEqual({
      question: "Which do you want: (1) keep the layout, or (2) switch to tabs?",
      options: ["1. keep the layout", "2. switch to tabs"],
    });
    expect(numberedOption("Pick 1. Ship it now 2. Wait for review", "Option 2")).toBe("2. Wait for review");
  });
  it("leaves worded answers, and numbers the prose does not name, alone", () => {
    expect(parseAsk("Should I go on?\n1. Yes, go on\n2. No, stop")?.options).toEqual(["Yes, go on", "No, stop"]);
    expect(numberedOption("Should I go on?", "1")).toBeNull();
    expect(numberedOption("Pick (1) a or (2) b", "Yes")).toBeNull();
    expect(extractAsk(`<ask>\n${ASK.question}\n- ${ASK.options[0]}\n- ${ASK.options[1]}\n</ask>`)).toEqual(ASK);
  });
});
