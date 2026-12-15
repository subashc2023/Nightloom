import { describe, expect, it } from "vitest";
import { actToast, UNCUT_MS } from "./uncutNote";

const NOTICE =
  "Rewind could not find that message in Claude Code's own history, so its copy of the conversation was not cut there: the model may still see the rewound reply and its tool calls.";

describe("item 1264: the phone says when a rewind could not cut the history", () => {
  it("a rewind with the host's notice shows it after the label, long enough to read", () => {
    expect(actToast("Rewound", [{ op: "rewind" }], NOTICE)).toEqual({ text: `Rewound. ${NOTICE}`, ms: UNCUT_MS });
  });
  it("a fork and an edit-and-send too", () => {
    expect(actToast("Forked", [{ op: "fork" }], NOTICE).ms).toBe(UNCUT_MS);
    expect(actToast("Sent", [{ op: "edit" }], NOTICE).text).toContain("may still see the rewound reply");
  });
  it("no notice, or another action's note: the label alone", () => {
    expect(actToast("Rewound", [{ op: "rewind" }], null)).toEqual({ text: "Rewound", ms: null });
    expect(actToast("Resume set for 3:42 PM", [{ op: "resume_limit" }], "scheduled for 3:42 PM")).toEqual({
      text: "Resume set for 3:42 PM",
      ms: null,
    });
  });
});
