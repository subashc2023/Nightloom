import { describe, expect, it } from "vitest";
import type { SessionEvent } from "../lib/types";
import { boxAfterRewind, rewoundText } from "./rewindBack";

const at = "2026-12-09T08:00:00Z";
const log = [
  { event: "user_message", text: "first question", at },
  { event: "assistant_message", model: "m", blocks: [{ type: "text", text: "an answer" }], stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 }, at },
  { event: "user_message", text: "second question", at },
] as unknown as SessionEvent[];

describe("1239: a Rewind on the phone puts his message back (the Mac's 247)", () => {
  it("names the dropped message's text", () => {
    expect(rewoundText(log, [{ op: "rewind", to: 2 }])).toBe("second question");
    expect(rewoundText(log, [{ op: "rewind", to: 0 }])).toBe("first question");
  });
  it("as it now reads, after an edit", () => {
    const edited = [...log, { event: "edit", target: 2, text: "second question, sharper", at }] as unknown as SessionEvent[];
    expect(rewoundText(edited, [{ op: "rewind", to: 2 }])).toBe("second question, sharper");
  });
  it("nothing for a rewind to a reply, any other action, or several", () => {
    expect(rewoundText(log, [{ op: "rewind", to: 1 }])).toBeNull();
    expect(rewoundText(log, [{ op: "fork", upto: 2 }])).toBeNull();
    expect(rewoundText(log, [{ op: "rewind", to: 2 }, { op: "rewind", to: 0 }])).toBeNull();
  });
  it("never loses a draft in the box: his text first, then the message", () => {
    expect(boxAfterRewind("", "second question")).toBe("second question");
    expect(boxAfterRewind("half typed  ", "second question")).toBe("half typed\n\nsecond question");
  });
});
