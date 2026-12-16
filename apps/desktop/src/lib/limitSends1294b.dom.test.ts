// @vitest-environment happy-dom
// Full review 2026-12-16 (mac-ui #1, item 1294b's card): "What Continue sends" is the message Continue really sends —
// a continue-later card ("asked") sends the chat's continue message, never the limit's resume message.
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import type { LimitCard } from "./transcriptSource.svelte";
import { askedResume, continueMessage } from "./chatResume";
import { resumeMessage, type LimitPause } from "./limit";
// As limitCard1294b's: the asides store first, so its save effect finds `app`.
await import("./asides.svelte");
const LimitCardView = (await import("./LimitCard.svelte")).default;
const { app, resumes } = await import("./state.svelte");
const { chatSource } = await import("./transcriptSource.svelte");

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...args: Parameters<Element["animate"]>) {
  const a = animate.apply(this, args);
  a.finished.catch((e: unknown) => {
    if (!(e instanceof Error && e.name === "AbortError")) throw e;
  });
  return a;
};

const NOW = Date.now();
const project = { id: "p1", name: "P", path: "/tmp/p" } as never;
const asked = askedResume("c1", project, { at: "+2h", text: "finish the parser" }, null, NOW);

function unfold(L: LimitCard): { el: HTMLElement; done: () => void } {
  const target = document.createElement("div");
  document.body.append(target);
  const c = mount(LimitCardView, { target, props: { L, where: "chat" } });
  flushSync();
  const el = target.querySelector("[data-limit-card]") as HTMLElement;
  (el.querySelector(".lm2-text") as HTMLButtonElement).click();
  flushSync();
  return { el, done: () => unmount(c) };
}

const base = (p: LimitPause, over: Partial<LimitCard> = {}): LimitCard => ({
  pause: p,
  label: "",
  scheduled: null,
  button: "Continue",
  tip: "",
  can: true,
  go: vi.fn(),
  cancel: vi.fn(),
  ...over,
});

afterEach(() => {
  for (const k of Object.keys(resumes)) delete resumes[k];
  app.limitPause = null;
  app.limitResumeAt = null;
  app.activeSessionId = null;
});

describe("fullreview mac-ui #1: what Continue sends", () => {
  it("a continue-later card shows the continue message it sends, labelled as the chat's ask", () => {
    const { el, done } = unfold(base(asked.pause!, { sends: asked.text }));
    const msg = el.querySelector(".lm3-msg")!.textContent!;
    expect(msg).toBe(continueMessage({ text: "finish the parser" }));
    expect(msg).not.toBe(resumeMessage(asked.pause!));
    expect(el.querySelector("[data-limit-detail]")!.textContent).toContain("It asked");
    expect(el.querySelector("[data-limit-detail]")!.textContent).not.toContain("The CLI said");
    done();
  });

  it("a continue-later card that names no message shows none, never the limit's", () => {
    const { el, done } = unfold(base(asked.pause!));
    expect(el.querySelector(".lm3-msg")).toBeNull();
    done();
  });

  it("the open chat's card carries its entry's text (what goResume sends)", () => {
    app.activeSessionId = "c1";
    resumes["c1"] = asked;
    app.limitPause = asked.pause!;
    const L = chatSource().limit!;
    expect(L.sends).toBe(asked.text);
  });

  it("a limit pause still shows the resume message", () => {
    const p: LimitPause = { session: "c1", resetsAtMs: NOW + 60_000, window: "five_hour", text: "limit", subagents: [], agents: [], hitAtMs: NOW - 1000 };
    const { el, done } = unfold(base(p));
    expect(el.querySelector(".lm3-msg")!.textContent).toBe(resumeMessage(p));
    done();
  });
});
