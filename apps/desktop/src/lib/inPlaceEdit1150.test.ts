import { describe, expect, it } from "vitest";
import { inPlaceVersions, replacesInPlace } from "./inPlaceEdit";
import { NO_REPLY_PREFIX, STOPPED_BEFORE_REPLY } from "./replyFooter";
import type { SessionEvent } from "./types";

// Item 1150 (his report 2026-12-03, 11:05 PM): Stop ~2 s after sending,
// before any reply, then edit and send — it still forked. The log of that
// chat (ICS 51, 6f984381…, index 141) shows why: on Stop the service writes
// item 361's stand-in reply, one text block "Stopped before any reply
// arrived." with stop_reason "stopped" and zero usage. 1117's check read that
// block as reply text. Nightloom's own words are not the model's output.

const at = (m: number) => `2026-12-03T23:${String(m).padStart(2, "0")}:00Z`;
const user = (text: string, m: number): SessionEvent => ({ event: "user_message", text, at: at(m) }) as SessionEvent;
const reply = (blocks: unknown[], stop: string | null, out = 0): SessionEvent =>
  ({ event: "assistant_message", model: "claude-opus-5-5", blocks, stop_reason: stop, usage: { input_tokens: 0, output_tokens: out }, at: at(59) }) as SessionEvent;
const created: SessionEvent = { event: "session_created", id: "c", at: at(0) } as SessionEvent;
const use = { type: "tool_use", id: "t1", name: "Bash", input: {} };
const ran = { event: "tool_result", tool_use_id: "t1", name: "Bash", content: "ok", is_error: false, at: at(1) } as SessionEvent;
// The chat's shape before the edit: a turn with a tool call, then an answer.
const answered = [created, user("q", 1), reply([use], "tool_use", 9), ran, reply([{ type: "text", text: "answer" }], "end_turn", 50)];
const standIn = reply([{ type: "text", text: STOPPED_BEFORE_REPLY }], "stopped");

describe("1150 — the stop stand-in is not reply text", () => {
  it("his exact case: Stop before any reply, the stand-in logged → in place, no fork", () => {
    expect(replacesInPlace([...answered, user("p", 2), standIn], 5)).toBe(true);
  });
  it("an error before any reply (\"No reply: …\" stand-in) → in place", () => {
    const failed = reply([{ type: "text", text: `${NO_REPLY_PREFIX}API Error 529` }], "error: overloaded");
    expect(replacesInPlace([...answered, user("p", 2), failed], 5)).toBe(true);
  });
  it("signed-out stand-in → in place", () => {
    const out = reply([{ type: "text", text: `${NO_REPLY_PREFIX}not logged in` }], "error: signed out: please log in");
    expect(replacesInPlace([...answered, user("p", 2), out], 5)).toBe(true);
  });
  it("stand-in after tool calls ran → still in place (blocker 2446)", () => {
    expect(replacesInPlace([...answered, user("p", 2), reply([use], "tool_use", 9), ran, standIn], 5)).toBe(true);
  });
  it("the same words as the model's own reply (usage > 0, or end_turn) are output → fork", () => {
    expect(replacesInPlace([...answered, user("p", 2), reply([{ type: "text", text: STOPPED_BEFORE_REPLY }], "stopped", 7)], 5)).toBe(false);
    expect(replacesInPlace([...answered, user("p", 2), reply([{ type: "text", text: STOPPED_BEFORE_REPLY }], "end_turn")], 5)).toBe(false);
  });
  it("real partial text then Stop → fork, as before", () => {
    expect(replacesInPlace([...answered, user("p", 2), reply([{ type: "text", text: "The mid" }], "stopped", 3)], 5)).toBe(false);
  });
  it("the version switcher: a rewind over the stand-in still shows ‹ 1/2 ›", () => {
    const ev = [...answered, user("p", 2), standIn, { event: "rewind", to: 5, at: at(3) } as unknown as SessionEvent, user("p2", 4)];
    expect(inPlaceVersions(ev, 8)).toEqual([5, 8]);
  });
});
