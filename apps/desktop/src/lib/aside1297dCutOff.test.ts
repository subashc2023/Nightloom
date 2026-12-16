/*
 * Item 1297d (2026-12-16): an aside whose stream ended before its result shows the chat's "cut off" ending — the
 * footer's "cut off · <why>" under what it said (backlog 332), or the chat's "No reply: <why>" stand-in when nothing
 * was said (item 896) — and keeps it through a relaunch. Before, Rust told it only as a notice the window drops on an
 * answer that is not an error, so a cut-off aside ended silently mid-word.
 */
import { describe, expect, it } from "vitest";
import { asideEvents } from "./asideTranscript";
import { NO_REPLY_PREFIX, stopNote } from "./replyFooter";
import { asideFromStored, storedAsideOf } from "./asides";
import type { AsideTurn, Segment } from "./state.svelte";

const said: Segment[] = [{ kind: "text", text: "Part of an answer." }];
const turn = (over: Partial<AsideTurn>): AsideTurn =>
  ({ seq: 1, question: "q", partial: "", answer: null, error: null, cancelled: false, cacheRead: 0, ...over }) as AsideTurn;
const replies = (t: AsideTurn) => asideEvents({ turns: [t] }).events.filter((e) => e.event === "assistant_message");

describe("1297d: a cut-off aside ends as the chat's cut-off reply does", () => {
  it("what it said stands, with the footer's cut off · <why>", () => {
    const [r] = replies(turn({ answer: "Part of an answer.", partial: "Part of an answer.", segments: said, cutOff: "the CLI exited (exit status: 1)" }));
    expect(r!.stop_reason).toBe("cut off: the CLI exited (exit status: 1)");
    expect(stopNote(r!.stop_reason!)).toBe("cut off · the CLI exited (exit status: 1)");
  });

  it("with nothing said, the chat's stand-in No reply: <why>", () => {
    const [r] = replies(turn({ answer: "", cutOff: "connection reset" }));
    expect(r!.stop_reason).toBe("error: connection reset");
    expect(JSON.stringify(r!.blocks)).toContain(`${NO_REPLY_PREFIX}connection reset`);
  });

  it("an error or his stop wins over the cut-off; a whole answer has none", () => {
    const errored = replies(turn({ answer: "x", partial: "x", segments: [{ kind: "text", text: "x" }], error: "API Error: 500", cutOff: "y" }));
    expect(errored[0]!.stop_reason).toBe("error: API Error: 500");
    const whole = replies(turn({ answer: "x", partial: "x", segments: [{ kind: "text", text: "x" }] }));
    expect(whole[0]!.stop_reason).toBeNull();
  });

  it("is kept with the exchange through a relaunch", () => {
    const t = turn({ answer: "Part of an answer.", partial: "Part of an answer.", segments: said, cutOff: "connection reset" });
    const kept = JSON.parse(JSON.stringify(storedAsideOf({ uid: "u1", quote: null, turns: [t] } as never)));
    expect(asideFromStored(kept)?.turns[0]?.cutOff).toBe("connection reset");
  });
});
