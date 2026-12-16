// Item 1198: a reply the API's safety classifier stopped — drawn once, with one short line, in the chat and asides.
import { describe, expect, it } from "vitest";
import { asideEvents } from "./asideTranscript";
import { REFUSED_LINE, REFUSED_REASON, footerStopNote, refusedError, stopNote } from "./replyFooter";
import type { AsideTurn } from "./state.svelte";

const reply = "Here is the labeling page plan, step one of three.";
const turn = (over: Partial<AsideTurn>): AsideTurn => ({
  seq: 1,
  question: "q",
  partial: reply,
  answer: reply,
  error: null,
  cancelled: false,
  cacheRead: 0,
  ...over,
});

describe("1198: a classifier stop", () => {
  it("the chat's footer says the one line, not 'stopped · …' around it", () => {
    expect(stopNote(REFUSED_REASON)).toBe(REFUSED_LINE);
    expect(footerStopNote(REFUSED_REASON, false)).toBe(REFUSED_LINE);
    // Nightloom's stand-in (refused before a word) says it once, in its own notice.
    expect(footerStopNote(REFUSED_REASON, true)).toBeNull();
    // Other errors read as before.
    expect(stopNote("error: API Error: 500 boom")).toBe("stopped · API Error: 500 boom");
  });

  it("an aside's refused answer is drawn once, its footer carries the line, and no error banner repeats it", () => {
    const ev = asideEvents({ turns: [turn({ error: REFUSED_LINE })] });
    const a = ev.events.find((e) => e.event === "assistant_message");
    if (a?.event !== "assistant_message") throw new Error("no reply");
    expect(a.stop_reason).toBe(REFUSED_REASON);
    const texts = a.blocks.filter((b) => b.type === "text").map((b) => (b as { text: string }).text);
    expect(texts).toEqual([reply]);
    expect(ev.notes.size).toBe(0);
  });

  it("the aside keeps any other notice beside the stop as its note", () => {
    const ev = asideEvents({ turns: [turn({ error: `${REFUSED_LINE}; reply arrived whole` })] });
    expect([...ev.notes.values()].flat()).toEqual([{ kind: "error", text: "reply arrived whole" }]);
  });

  // ~~"refused before any text: the line is the exchange's note"~~ (2026-12-15) — item 1297c (a235dc29) draws an
  // exchange with no answer as the chat does: Nightloom's stand-in "No reply: <line>", stop reason REFUSED_REASON,
  // whose footer stays quiet (`footerStopNote(…, true)` is null) — the line said once, no note.
  it("refused before any text: the chat's stand-in says the line once (1297c), no note", () => {
    const ev = asideEvents({ turns: [turn({ partial: "", answer: "", error: REFUSED_LINE })] });
    expect(ev.events.map((e) => e.event)).toEqual(["user_message", "assistant_message"]);
    const a = ev.events[1];
    if (a?.event !== "assistant_message") throw new Error("no stand-in");
    expect(a.stop_reason).toBe(REFUSED_REASON);
    expect(a.blocks).toEqual([{ type: "text", text: `No reply: ${REFUSED_LINE}` }]);
    expect(footerStopNote(a.stop_reason, true)).toBeNull();
    expect(ev.notes.size).toBe(0);
  });

  // ~~"any other aside error stays the banner it was" (stop_reason null + a red note)~~ (2026-12-15) — item 1297c
  // (a235dc29): an answer that ended on an error carries it as the chat's footer, "stopped · <error>", no red note.
  it("any other aside error is the footer's stop note, as the chat's (1297c), not a banner", () => {
    const ev = asideEvents({ turns: [turn({ error: "the aside failed" })] });
    const a = ev.events.find((e) => e.event === "assistant_message");
    expect(a && a.event === "assistant_message" ? a.stop_reason : "x").toBe("error: the aside failed");
    expect(stopNote("error: the aside failed")).toBe("stopped · the aside failed");
    expect(ev.notes.size).toBe(0);
  });

  it("splits a stored error into the stop and the rest", () => {
    expect(refusedError(null)).toEqual({ refused: false, rest: null });
    expect(refusedError("boom")).toEqual({ refused: false, rest: "boom" });
    expect(refusedError(REFUSED_LINE)).toEqual({ refused: true, rest: null });
  });
});
