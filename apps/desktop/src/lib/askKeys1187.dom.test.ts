// @vitest-environment happy-dom
/*
 * Item 1187 (his words, 2026-12-05: "I dont think the shift enter situation thing works for like sending a
 * \"question for u\" response" "Idk if even the \"enter\" one works tho"). The question card's key map (items
 * 1081, 1151): Enter = Send, Shift+Enter = Add to reply — from wherever the focus is on the card: his own
 * answer typed in Other, a picked option, a comment on an option. Each key, each place, on the REAL card as a
 * transcript's turn card (TurnAsk) and as a reply's box card (mountAskCard).
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

vi.setConfig({ testTimeout: 30000 });
const TurnAsk = (await import("./TurnAsk.svelte")).default;
const { mountAskCard } = await import("./askCardMount.svelte");

const ask = { question: "Which layout?", options: ["Rows", "Buttons"] } as never;
let cleanup: (() => void)[] = [];
afterEach(() => {
  for (const c of cleanup) c();
  cleanup = [];
  document.body.innerHTML = "";
});

type Spies = { send: ReturnType<typeof vi.fn>; stage: ReturnType<typeof vi.fn>; root: HTMLElement };
let n = 0;
function turnCard(): Spies {
  const root = document.createElement("div");
  document.body.append(root);
  const send = vi.fn();
  const stage = vi.fn();
  const c = mount(TurnAsk, { target: root, props: { ask, idBase: `k1187-${++n}`, onsend: send, onstage: stage } as never });
  cleanup.push(() => unmount(c));
  flushSync();
  return { send, stage, root };
}
function boxCard(): Spies {
  const root = document.createElement("div");
  document.body.append(root);
  const send = vi.fn(() => true);
  const stage = vi.fn(() => true);
  const m = mountAskCard(root, { ...(ask as object), question: `Which layout ${++n}?` } as never, "", { send, dismiss: () => {}, stage: { whose: "chat-1187", run: stage } });
  cleanup.push(() => m.destroy());
  flushSync();
  return { send, stage, root };
}

function typeOther(root: HTMLElement, words: string): HTMLTextAreaElement {
  const ta = root.querySelector<HTMLTextAreaElement>("textarea.aq-otherin")!;
  ta.focus();
  ta.value = words;
  ta.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  return ta;
}
function pickFirst(root: HTMLElement): HTMLElement {
  const opt = root.querySelector<HTMLInputElement>("input.aq-in")!;
  opt.click();
  flushSync();
  opt.focus();
  return opt;
}
function openComment(root: HTMLElement, words: string): HTMLTextAreaElement {
  root.querySelector<HTMLButtonElement>("button.aq-cb")!.click();
  flushSync();
  const cm = root.querySelector<HTMLTextAreaElement>("textarea.aq-cmin")!;
  cm.focus();
  cm.value = words;
  cm.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  return cm;
}
function key(el: HTMLElement, shift: boolean): KeyboardEvent {
  const e = new KeyboardEvent("keydown", { key: "Enter", code: "Enter", shiftKey: shift, bubbles: true, cancelable: true });
  el.dispatchEvent(e);
  flushSync();
  return e;
}

for (const [where, make] of [
  ["turn card", turnCard],
  ["reply's box card", boxCard],
] as const) {
  describe(`1187: the question card's keys — ${where}`, () => {
    it("Enter in his own answer (Other) sends it", () => {
      const s = make();
      const ta = typeOther(s.root, "neither, tabs");
      const e = key(ta, false);
      expect(e.defaultPrevented).toBe(true);
      expect(s.send).toHaveBeenCalledTimes(1);
      expect(s.send.mock.calls[0]![0]).toContain("neither, tabs");
      expect(s.stage).not.toHaveBeenCalled();
    });
    it("Shift+Enter in his own answer (Other) adds it to the reply", () => {
      const s = make();
      const ta = typeOther(s.root, "neither, tabs");
      const e = key(ta, true);
      expect(e.defaultPrevented).toBe(true);
      expect(s.stage).toHaveBeenCalledTimes(1);
      expect(s.stage.mock.calls[0]![0]).toContain("neither, tabs");
      expect(s.send).not.toHaveBeenCalled();
    });
    it("Enter on a picked option sends it", () => {
      const s = make();
      const opt = pickFirst(s.root);
      key(opt, false);
      expect(s.send).toHaveBeenCalledTimes(1);
      expect(s.send.mock.calls[0]![0]).toContain("Rows");
    });
    it("Shift+Enter on a picked option adds it to the reply", () => {
      const s = make();
      const opt = pickFirst(s.root);
      key(opt, true);
      expect(s.stage).toHaveBeenCalledTimes(1);
      expect(s.send).not.toHaveBeenCalled();
    });
    it("Enter in a picked option's comment sends the answer with it", () => {
      const s = make();
      pickFirst(s.root);
      const cm = openComment(s.root, "tighter");
      key(cm, false);
      expect(s.send).toHaveBeenCalledTimes(1);
      expect(s.send.mock.calls[0]![0]).toContain("tighter");
    });
    it("Shift+Enter in a picked option's comment adds it to the reply", () => {
      const s = make();
      pickFirst(s.root);
      const cm = openComment(s.root, "tighter");
      key(cm, true);
      expect(s.stage).toHaveBeenCalledTimes(1);
      expect(s.stage.mock.calls[0]![0]).toContain("tighter");
      expect(s.send).not.toHaveBeenCalled();
    });
    it("a click on the card's text keeps the keys on the card: Enter sends", () => {
      const s = make();
      pickFirst(s.root);
      const text = s.root.querySelector<HTMLElement>(".aq-text")!;
      text.click();
      flushSync();
      const shell = s.root.querySelector<HTMLElement>(".turn-ask")!;
      expect(document.activeElement).toBe(shell);
      expect(shell.hasAttribute("data-keycard")).toBe(true);
      key(shell, false);
      expect(s.send).toHaveBeenCalledTimes(1);
    });
    it("… and Shift+Enter adds to the reply", () => {
      const s = make();
      pickFirst(s.root);
      s.root.querySelector<HTMLElement>(".aq-text")!.click();
      flushSync();
      key(s.root.querySelector<HTMLElement>(".turn-ask")!, true);
      expect(s.stage).toHaveBeenCalledTimes(1);
      expect(s.send).not.toHaveBeenCalled();
    });
    it("Enter with nothing picked or typed sends nothing", () => {
      const s = make();
      const ta = typeOther(s.root, "");
      key(ta, false);
      key(ta, true);
      expect(s.send).not.toHaveBeenCalled();
      expect(s.stage).not.toHaveBeenCalled();
    });
  });
}
