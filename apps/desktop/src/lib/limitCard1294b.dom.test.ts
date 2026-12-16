// @vitest-environment happy-dom
// Item 1294b (his pick L2, blocker 2722): the limit card is the Lock-on gauge; a click on its words shows what Continue
// sends; the sent Continue is drawn as a card on his side, never as plain text — Mac (Jarvis + Classic) and phone.
import { describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import LimitCardView from "./LimitCard.svelte";
// As uiwaveB1142's: the asides store first, so its save effect finds `app` when the bubbles load.
await import("./asides.svelte");
const UserBubble = (await import("./UserBubble.svelte")).default;
const UserBubbleClassic = (await import("./UserBubbleClassic.svelte")).default;
import transcript from "./Transcript.svelte?raw";
import remote from "../remote/Remote.svelte?raw";
import { resumeMessage, type LimitPause } from "./limit";
import { continueMessage } from "./chatResume";
import { parseResumeMessage } from "./resumeBubble";
import type { LimitCard } from "./transcriptSource.svelte";

// As pictureOpen1133's: happy-dom rejects a cancelled animation's `finished` unhandled (a browser marks it handled);
// the card's fold and lock-on are cut short at unmount. Only that AbortError is marked handled.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...args: Parameters<Element["animate"]>) {
  const a = animate.apply(this, args);
  a.finished.catch((e: unknown) => {
    if (!(e instanceof Error && e.name === "AbortError")) throw e;
  });
  return a;
};

const NOW = Date.now();
const pause = (over: Partial<LimitPause> = {}): LimitPause => ({
  session: "c1",
  resetsAtMs: NOW + 107 * 60_000,
  window: "five_hour",
  text: "You've hit your 5-hour limit · resets 3:10am (America/Los_Angeles)",
  subagents: [],
  agents: [],
  hitAtMs: NOW - 60 * 60_000,
  ...over,
});
const card = (p: LimitPause, over: Partial<LimitCard> = {}): LimitCard => ({
  pause: p,
  label: "paused by the 5-hour limit",
  scheduled: null,
  button: "Continue",
  tip: "",
  can: true,
  go: vi.fn(),
  cancel: vi.fn(),
  ...over,
});
const draw = (L: LimitCard, props: Record<string, unknown> = {}) => {
  const target = document.createElement("div");
  document.body.append(target);
  const c = mount(LimitCardView, { target, props: { L, where: "chat", ...props } });
  flushSync();
  return { el: target.querySelector("[data-limit-card]") as HTMLElement, done: () => unmount(c) };
};

describe("1294b: the L2 Lock-on limit card", () => {
  it("waiting: the ring, the head, the countdown, never the CLI's raw sentence on its face", () => {
    const { el, done } = draw(card(pause()));
    expect(el.querySelector(".lm2-ring svg")).not.toBeNull();
    expect(el.querySelector(".lm2-head")!.textContent).toContain("Paused by the 5-hour limit");
    expect(el.querySelector(".lm2-big")!.textContent).toMatch(/1:4\d|1 h|47/);
    expect(el.textContent).not.toContain("3:10am");
    done();
  });

  it("a click on its words unfolds what Continue sends — the exact message", () => {
    const p = pause();
    const { el, done } = draw(card(p));
    expect(el.querySelector("[data-limit-detail]")).toBeNull();
    (el.querySelector(".lm2-text") as HTMLButtonElement).click();
    flushSync();
    const d = el.querySelector("[data-limit-detail]")!;
    expect(d.querySelector(".lm3-msg")!.textContent).toBe(resumeMessage(p));
    expect(el.querySelector(".lm2-text")!.getAttribute("aria-expanded")).toBe("true");
    done();
  });

  it("has reset: 'Ready to go on', and Continue goes", () => {
    const L = card(pause({ resetsAtMs: NOW - 5 * 60_000 }));
    const { el, done } = draw(L);
    expect(el.classList.contains("reset")).toBe(true);
    expect(el.querySelector(".lm2-big")!.textContent).toBe("Ready to go on");
    (el.querySelector(".lm-go") as HTMLButtonElement).click();
    expect(L.go).toHaveBeenCalledOnce();
    done();
  });

  it("set early: the time it goes with Cancel; the phone (noCancel) shows the line alone", () => {
    const L = card(pause(), { scheduled: "will continue at 6:41 PM" });
    const a = draw(L);
    expect(a.el.querySelector(".lm-sched")!.textContent).toContain("Continues at 6:41 PM");
    expect(a.el.querySelector(".lm-btn")!.textContent).toBe("Cancel");
    a.done();
    const b = draw(L, { noCancel: true });
    expect(b.el.querySelector(".lm-sched")).not.toBeNull();
    expect(b.el.querySelector(".lm-btn")).toBeNull();
    b.done();
  });

  it("is the card the chat and an aside draw (Jarvis), and the phone's under Jarvis", () => {
    expect(transcript).toMatch(/<LimitCardView L=\{T\.src\.limit\} where=\{T\.src\.kind === "aside" \? "aside" : "chat"\} \/>/);
    expect(transcript).not.toMatch(/<div class="limit-text">\{limitSentence\(pause\)\}<\/div>/);
    expect(remote).toMatch(/<LimitCardView L=\{limitL\} where="chat" noCancel \/>/);
    expect(remote).toMatch(/if \(!p \|\| !fil\) return null;/);
  });
});

describe("1294b: the sent Continue is a card on his side", () => {
  const agents = [
    { tool_use_id: "tu1", agent_id: "a1", description: "label batch", status: "running" },
    { tool_use_id: "tu2", agent_id: "a2", description: "check", status: "running" },
  ];

  it("parses both messages Continue can send, and nothing else", () => {
    expect(parseResumeMessage(resumeMessage(pause()))).toMatchObject({ kind: "limit", agents: 0 });
    expect(parseResumeMessage(resumeMessage(pause({ agents, subagents: ["tu1", "tu2"] })))).toMatchObject({ kind: "limit", agents: 2 });
    expect(parseResumeMessage(continueMessage({ text: "finish the eval" }))).toMatchObject({ kind: "asked", next: "finish the eval" });
    expect(parseResumeMessage(continueMessage({ text: "" }))).toMatchObject({ kind: "asked", next: "" });
    expect(parseResumeMessage("continue please")).toBeNull();
    expect(parseResumeMessage("Hey: The last turn was paused by the plan's usage limit and the window has now reset.")).toBeNull();
  });

  for (const [name, Bubble] of [
    ["Jarvis", UserBubble],
    ["Classic", UserBubbleClassic],
  ] as const) {
    it(`${name}: his bubble draws the card, the message folded under it, not his plain words`, () => {
      const target = document.createElement("div");
      document.body.append(target);
      const text = resumeMessage(pause({ agents, subagents: ["tu1", "tu2"] }));
      const c = mount(Bubble as never, { target, props: { text } });
      flushSync();
      const rb = target.querySelector("[data-resume-bubble]")!;
      expect(rb).not.toBeNull();
      expect(rb.textContent).toContain("Continue after the limit");
      expect(rb.textContent).toContain("picks up 2 subagents");
      expect(rb.querySelector("details pre")!.textContent).toBe(text);
      expect(target.querySelector(".user-text")).toBeNull();
      unmount(c);
    });
  }

  it("the phone draws it too", () => {
    expect(remote).toMatch(/\{@const resumed = ran \|\| hand \|\| r\.edited \? null : parseResumeMessage\(r\.said\)\}/);
    expect(remote).toMatch(/\{:else if resumed\}<div class="hb-card rb" data-resume-bubble>/);
  });
});
