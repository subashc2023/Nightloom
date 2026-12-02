/*
 * Item 1091: a message handed to the model mid-turn (a subagent's hand-back, a notification) makes the model's next
 * words a new message. The translator sends `text_boundary` and leads the next text with a paragraph break; every
 * surface keeps the two apart — the main chat's live reply and an aside (`applyToSegments`, a new text segment),
 * the phone's live reply (`foldTurnEvent`, the break in its text). His 1080 turn's shape, replayed.
 */
import { describe, expect, it } from "vitest";
import { Marked } from "marked";
import { askTag } from "./askTag";
import { applyToSegments, asideTurnEvent, type AsideTurn, type Segment } from "./state.svelte";
import { emptyTurn, foldTurnEvent } from "../remote/client";
import type { TurnEvent } from "./types";

const replay: TurnEvent[] = [
  { type: "text_delta", text: "<ask>\nShould I make the fixes?\n- Yes\n- No, leave the repo as it is for now\n</ask>" },
  { type: "text_boundary" },
  { type: "text_delta", text: "\n\nThe researcher has " },
  { type: "text_delta", text: "reviewed your method." },
];

const texts = (segs: Segment[]) => segs.flatMap((s) => (s.kind === "text" ? [s.text] : []));

describe("1091: a mid-turn message starts a new text block", () => {
  const md = new Marked();
  md.use(askTag);

  it("the main chat's live reply: two text segments, each drawn as its own block", () => {
    const segs: Segment[] = [];
    for (const ev of replay) applyToSegments(segs, ev);
    const [first, second] = texts(segs);
    expect(texts(segs)).toHaveLength(2);
    expect(first).toMatch(/<\/ask>$/);
    expect(second).toBe("\n\nThe researcher has reviewed your method.");
    expect(md.parse(first!)).toContain('<div class="nl-ask">');
    expect(md.parse(second!)).toBe("<p>The researcher has reviewed your method.</p>\n");
  });

  it("without a boundary, deltas still join one segment", () => {
    const segs: Segment[] = [];
    applyToSegments(segs, { type: "text_delta", text: "Done." });
    applyToSegments(segs, { type: "text_delta", text: " Next." });
    expect(texts(segs)).toEqual(["Done. Next."]);
  });

  it("a boundary before any text, or after a call, changes nothing", () => {
    const segs: Segment[] = [];
    applyToSegments(segs, { type: "text_boundary" });
    applyToSegments(segs, { type: "tool_call", id: "c1", name: "Read", input: {} });
    applyToSegments(segs, { type: "text_boundary" });
    applyToSegments(segs, { type: "text_delta", text: "Read it." });
    expect(segs.map((s) => s.kind)).toEqual(["tool", "text"]);
  });

  it("an aside: two text segments, and its joined text keeps the break", () => {
    const t: AsideTurn = { seq: 1, question: "q", partial: "", answer: null, error: null, cancelled: false, cacheRead: 0, startedAt: 0 };
    for (const ev of replay) asideTurnEvent(t, ev, 1);
    expect(texts(t.segments!)).toHaveLength(2);
    expect(t.partial).toContain("</ask>\n\nThe researcher");
  });

  it("the phone's live reply: the text keeps the paragraph break", () => {
    let live = emptyTurn();
    for (const ev of replay) live = foldTurnEvent(live, ev);
    expect(live.text).toContain("</ask>\n\nThe researcher has reviewed your method.");
    expect(md.parse(live.text)).toMatch(/<p>The researcher has reviewed your method\.<\/p>/);
  });
});
