// @vitest-environment happy-dom
/*
 * Item 1311 (from 1286): the Mac's mid-reply send flight on the phone. A message the host took into its running turn
 * waits under the reply (flown in from the box, `PHONE_QUEUED`); when the turn takes it, its bubble in the reply
 * (`landJoined`) flies the rest of the way if the waiting one left mid-flight (a reply only waiting on a background
 * step reads it at once), else brightens from the dim — never just appears. The actions on real nodes, the clock and
 * frames held (as joinFlight1286 does for the Mac).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FLIGHT_MS, TOTAL_MS, arrive, launchAt, takeHandOff } from "../lib/sendMotion";
import { noteLeft } from "../lib/midBrighten";
import { flyJoinedFrom, landJoined, PHONE_QUEUED, stillWaiting, joinedCount, type MidSent } from "./phoneJoinFlight";
import { emptyTurn, foldTurnEvent, asideSegments } from "./client";

let clock = 10_000;
let frames: FrameRequestCallback[] = [];
beforeEach(() => {
  clock = 10_000;
  frames = [];
  document.body.innerHTML = "";
  vi.spyOn(performance, "now").mockImplementation(() => clock);
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(
    () => ({ top: 300, bottom: 340, left: 100, right: 400, width: 300, height: 40, x: 100, y: 300, toJSON: () => ({}) }) as DOMRect,
  );
  takeHandOff("", Number.MAX_SAFE_INTEGER);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});
function runFrames(rounds = 4): void {
  for (let i = 0; i < rounds; i++) {
    const now = frames;
    frames = [];
    for (const f of now) f(clock);
  }
}
const ghosts = () => document.body.querySelectorAll(".send-ghost").length;
const TEXT = "and also check the labels once it finishes";

function turnRow(cls: string): HTMLElement {
  const el = document.createElement("div");
  el.className = `turn user ${cls}`;
  el.innerHTML = `<div class="bubble">${TEXT}</div><div class="stamp">x</div>`;
  document.body.appendChild(el);
  return el;
}
/** He sends; the host answers `queued`: the box's launch, then the waiting bubble mounts and starts its flight. */
function waiting() {
  launchAt({ channel: PHONE_QUEUED, at: clock, x: 100, y: 700, w: 300, h: 20 });
  const el = turnRow("mid-wait");
  const a = arrive(el, { channel: PHONE_QUEUED, handOff: TEXT });
  runFrames(1);
  expect(ghosts()).toBe(1);
  return {
    leave() {
      a.destroy();
      noteLeft(TEXT, Date.now());
      el.remove();
    },
  };
}
function joined() {
  const el = turnRow("joined");
  el.dataset.joined = TEXT;
  const a = landJoined(el, TEXT);
  runFrames();
  return { el, a };
}

describe("1311: the phone's mid-reply send flight", () => {
  it("taken mid-flight (a reply waiting on a background step): the joined bubble flies on", () => {
    const w = waiting();
    clock += 100;
    runFrames(1);
    w.leave();
    expect(ghosts()).toBe(0);
    const { el } = joined();
    expect(ghosts()).toBe(1);
    expect(el.style.opacity).toBe("0");
    clock += TOTAL_MS;
    runFrames();
    expect(ghosts()).toBe(0);
    expect(el.style.opacity).toBe("");
  });

  it("taken after it landed (the model was thinking): no second flight — it brightens from the dim", () => {
    const anim = vi.fn(() => ({ finished: Promise.resolve() }) as unknown as Animation);
    (HTMLElement.prototype as unknown as { animate: unknown }).animate = anim;
    const w = waiting();
    clock += TOTAL_MS + 10;
    runFrames();
    expect(ghosts()).toBe(0);
    w.leave();
    joined();
    expect(ghosts()).toBe(0);
    expect(anim).toHaveBeenCalled();
  });

  it("another message's joined bubble never takes it; a stale one is not replayed", () => {
    const w = waiting();
    clock += 50;
    w.leave();
    const el = turnRow("joined");
    landJoined(el, "something else");
    runFrames();
    expect(ghosts()).toBe(0);
    clock += FLIGHT_MS;
    expect(takeHandOff(TEXT)).toBeNull();
  });

  it("taken before the host's answer came back: the joined bubble already drawn flies from the box", () => {
    const el = turnRow("joined");
    el.dataset.joined = TEXT;
    flyJoinedFrom(document, TEXT, { channel: PHONE_QUEUED, at: clock, x: 100, y: 700, w: 300, h: 20 });
    expect(ghosts()).toBe(1);
    expect(el.style.opacity).toBe("0");
  });
});

describe("1311: the live reply keeps what the turn took", () => {
  it("message_delivered is folded where the model read it", () => {
    let live = emptyTurn();
    live = foldTurnEvent(live, { type: "text_delta", text: "Looking. " });
    live = foldTurnEvent(live, { type: "tool_call", id: "t1", name: "Bash", input: { command: "ls" } } as never);
    live = foldTurnEvent(live, { type: "message_delivered", id: "q1", text: TEXT, after: "after Bash" });
    live = foldTurnEvent(live, { type: "text_delta", text: "Done." });
    expect(live.joined).toEqual([{ text: TEXT, textAt: 9, tools: 1 }]);
    const kinds = asideSegments(live.text, live.tools, live.joined).map((s) => s.kind);
    expect(kinds).toEqual(["text", "tools", "joined", "text"]);
  });

  it("a waiting message goes once the reply took it, or the log holds it — only in its chat", () => {
    const m: MidSent = { id: 1, chat: "c1", text: TEXT, joinedBefore: 0, loggedBefore: 1, line: "" };
    expect(stillWaiting([m], "c1", [], () => 1)).toHaveLength(1);
    expect(stillWaiting([m], "c1", [{ text: TEXT }], () => 1)).toHaveLength(0);
    expect(stillWaiting([m], "c1", [], () => 2)).toHaveLength(0);
    expect(stillWaiting([m], "c2", [{ text: TEXT }], () => 2)).toHaveLength(1);
    expect(joinedCount([{ text: ` ${TEXT}\n` }], TEXT)).toBe(1);
  });
});
