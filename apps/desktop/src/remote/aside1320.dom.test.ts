// @vitest-environment happy-dom
// Item 1320 (from 1318's open list; his rule: asides mirror the main chat, phone included): an aside whose stream ended
// before its result says "cut off · <why>" on the Mac (1297d); the phone's sheet says it too — from the end the Mac (or
// the away server) tells, and from the rows after a reload.
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import AsideSheet from "./AsideSheet.svelte";
import {
  foldAside,
  limitedFromList,
  parseAsideEvent,
  pastAsides,
  type Aside,
} from "./client";
import { phoneAsideCut, phoneAsideEnd } from "../lib/asidePhone";

const asking: Aside = {
  chat: "c1",
  seq: 7,
  thread: 3,
  question: "why?",
  answer: "",
  state: "asking",
};
const turn = {
  seq: 7,
  question: "why?",
  partial: "Half a",
  answer: "Half a",
  error: null,
  cancelled: false,
};

describe("1320: the cut-off why rides the aside's end and rows", () => {
  it("the Mac tells the phone why its aside was cut off — never for one he stopped", () => {
    expect(
      phoneAsideEnd("c1", 3, 7, { ...turn, cutOff: "the connection dropped" }),
    ).toMatchObject({
      kind: "done",
      answer: "Half a",
      cut_off: "the connection dropped",
    });
    expect("cut_off" in phoneAsideEnd("c1", 3, 7, turn)).toBe(false);
    expect(
      "cut_off" in
        phoneAsideEnd("c1", 3, 7, { ...turn, cancelled: true, cutOff: "x" }),
    ).toBe(false);
    expect(phoneAsideCut({ cancelled: false, cutOff: "y" })).toEqual({
      cut_off: "y",
    });
    expect(phoneAsideCut(null)).toEqual({});
  });

  it("the phone folds it into the exchange, and earlier asides read it from their rows", () => {
    const a = foldAside(
      asking,
      parseAsideEvent(
        JSON.stringify({
          kind: "done",
          seq: 7,
          answer: "Half a",
          cut_off: "the connection dropped",
        }),
      )!,
    );
    expect(a).toMatchObject({
      state: "done",
      answer: "Half a",
      cutOff: "the connection dropped",
    });
    const stopped = parseAsideEvent(
      JSON.stringify({
        kind: "error",
        seq: 7,
        answer: "x",
        error: "stopped",
        cancelled: true,
        cut_off: "x",
      }),
    )!;
    expect(foldAside(asking, stopped).cutOff).toBeUndefined();
    const past = pastAsides([
      {
        question: "q1",
        answer: "Half",
        thread: 1,
        open: true,
        seq: 1,
        cut_off: "capped",
      },
      { question: "q2", answer: "whole", thread: 1, open: true, seq: 2 },
    ]);
    expect(past.map((p) => p.cutOff)).toEqual([undefined, "capped"]);
    // The limit card's reload keeps it too (a limit after part of a reply).
    const lim = limitedFromList("c1", [
      {
        question: "q",
        answer: "Half",
        thread: 1,
        open: true,
        seq: 3,
        cut_off: "gone",
        limit: { chat: "c1", resets_at: 1, window: "five_hour", text: "x" },
      },
    ]);
    expect(lim?.cutOff).toBe("gone");
  });
});

describe("1320: the sheet says it", () => {
  let app: ReturnType<typeof mount> | null = null;
  afterEach(() => {
    if (app) unmount(app);
    app = null;
    document.body.innerHTML = "";
    localStorage.clear();
  });

  function sheet(aside: Aside | null, extra: Record<string, unknown> = {}) {
    const target = document.createElement("div");
    document.body.append(target);
    app = mount(AsideSheet, {
      target,
      props: {
        chat: "c1",
        title: "T",
        available: true,
        aside,
        past: null,
        problem: null,
        onask: vi.fn(async () => true),
        onstop: () => {},
        oncopy: () => {},
        model: "opus 5.5",
        ctxLimit: 200_000,
        ...extra,
      },
    });
    flushSync();
    return target;
  }

  it("under a cut-off answer, as the chat's footer words it; nothing under a whole one", () => {
    const target = sheet({
      ...asking,
      state: "done",
      answer: "Half a",
      cutOff:
        "Claude Code's output ended before the reply finished (exit status: 0)",
    });
    expect(target.querySelector("[data-aside-cut]")?.textContent).toBe(
      "cut off · Claude Code's output ended before the reply finished (exit status: 0)",
    );
    unmount(app!);
    app = null;
    document.body.innerHTML = "";
    expect(
      sheet({ ...asking, state: "done", answer: "whole" }).querySelector(
        "[data-aside-cut]",
      ),
    ).toBeNull();
  });

  it("not while it answers, and not on a failed one (its error says why)", () => {
    expect(
      sheet({ ...asking, answer: "so far", cutOff: "x" }).querySelector(
        "[data-aside-cut]",
      ),
    ).toBeNull();
    unmount(app!);
    app = null;
    document.body.innerHTML = "";
    expect(
      sheet({
        ...asking,
        state: "failed",
        error: "boom",
        cutOff: "x",
      }).querySelector("[data-aside-cut]"),
    ).toBeNull();
  });

  it("an earlier aside says it in its fold", () => {
    const target = sheet(null, {
      past: [
        {
          seq: 1,
          question: "q",
          answer: "Half",
          thread: "Open card",
          cutOff:
            "the reply reached the model's output limit (max_output_tokens)",
        },
      ],
    });
    expect(target.querySelector(".as-past [data-aside-cut]")?.textContent).toBe(
      "cut off · the reply reached the model's output limit (max_output_tokens)",
    );
  });
});
