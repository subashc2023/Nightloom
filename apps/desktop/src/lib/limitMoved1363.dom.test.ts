// @vitest-environment happy-dom
// Item 1363: a continue-later card whose time a later reply moved says so ("moved by its reply from …"), on the Mac
// (chat and aside draw this card) and on the phone (the Mac's `moved_from` on the wire); a kept time says nothing.
import { describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import LimitCardView from "./LimitCard.svelte";
import type { LimitPause } from "./limit";
import type { LimitCard } from "./transcriptSource.svelte";
import { clockText } from "./schedule";
import { phoneLimitPause } from "../remote/client";
import { phoneChatLimitModel } from "../remote/limitModel";
import { phoneAsideLimit } from "./asidePhone";

// As limitCard1294b's: happy-dom rejects a cancelled animation's `finished` unhandled; only that AbortError is handled.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...args: Parameters<Element["animate"]>) {
  const a = animate.apply(this, args);
  a.finished.catch((e: unknown) => {
    if (!(e instanceof Error && e.name === "AbortError")) throw e;
  });
  return a;
};

const NOW = Date.now();
const WAS = NOW + 30 * 60_000;
const asked = (over: Partial<LimitPause> = {}): LimitPause => ({
  session: "c1",
  resetsAtMs: NOW + 80 * 60_000,
  window: "asked",
  text: "This chat asked Nightloom to continue it then: check the run",
  subagents: [],
  agents: [],
  hitAtMs: NOW - 10 * 60_000,
  ...over,
});
const card = (p: LimitPause): LimitCard => ({ pause: p, label: "", scheduled: null, button: "Continue", tip: "", can: true, go: vi.fn(), cancel: vi.fn() });
const draw = (L: LimitCard) => {
  const target = document.createElement("div");
  document.body.append(target);
  const c = mount(LimitCardView, { target, props: { L, where: "chat" } });
  flushSync();
  return { el: target.querySelector("[data-limit-card]") as HTMLElement, done: () => unmount(c) };
};

describe("1363: the card says when a reply moved its time", () => {
  it("moved: the line names the reply and the time before; kept: no line", () => {
    const m = draw(card(asked({ movedFromMs: WAS })));
    expect(m.el.querySelector("[data-limit-moved]")?.textContent).toContain(`moved by its reply from ${clockText(WAS)}`);
    m.done();
    const k = draw(card(asked()));
    expect(k.el.querySelector("[data-limit-moved]")).toBeNull();
    k.done();
  });

  it("the phone: the Mac's moved_from reaches the card's pause, chat and aside alike", () => {
    const wire = { chat: "c1", resets_at: Math.floor((NOW + 80 * 60_000) / 1000), window: "asked", text: "x", moved_from: Math.floor(WAS / 1000) };
    expect(phoneLimitPause(wire, NOW).movedFromMs).toBe(Math.floor(WAS / 1000) * 1000);
    const L = phoneChatLimitModel(wire, { nowMs: NOW, seen: new Map(), can: true, go: () => {} });
    const d = draw(L);
    expect(d.el.querySelector("[data-limit-moved]")).not.toBeNull();
    d.done();
    expect(phoneAsideLimit(asked({ movedFromMs: WAS })).moved_from).toBe(Math.floor(WAS / 1000));
    expect("moved_from" in phoneAsideLimit(asked())).toBe(false);
  });
});
