// Item 1265g: a long pinned aside compacts like a main chat — its dial row, its floor's model, its toast and Undo.
import { describe, expect, it } from "vitest";
import { asideCompactToast, asideCompacts, asideFloorModel, asideUndoToast, compactLine, floorForModel } from "./autoCompact";

describe("a pinned aside compacts by itself (item 1265g)", () => {
  it("shows the Compaction row only for a pinned aside", () => {
    expect(asideCompacts({ cli: { session: "s-1" } })).toBe(true);
    expect(asideCompacts({ cli: {} })).toBe(false);
    expect(asideCompacts({})).toBe(false);
    expect(asideCompacts(null)).toBe(false);
  });
  it("reads its floor for the model its newest answer ran on", () => {
    const floors = { floor: 175_000, fable: 125_000, sonnetNever: true };
    const aside = { model: "opus", turns: [{ model: "claude-fable-5-2" }, { model: null }] };
    expect(asideFloorModel(aside, "claude-opus-5-5")).toBe("claude-fable-5-2");
    expect(floorForModel(asideFloorModel(aside, "claude-opus-5-5"), floors)).toBe(125_000);
    expect(asideFloorModel({ model: null, turns: [] }, "claude-sonnet-5")).toBe("claude-sonnet-5");
    expect(compactLine(null, floorForModel(asideFloorModel({ turns: [{ model: "claude-sonnet-5" }] }, null), floors), true)).toBe(
      "on Compact only",
    );
    expect(compactLine(null, floorForModel(asideFloorModel(null, "claude-opus-5-5"), floors), true)).toBe("over 175k, when cold");
  });
  it("says one toast when it is compacted, none when it failed", () => {
    expect(asideCompactToast("done", "why is the build red")).toBe(
      'Compacted the aside "why is the build red" before its cache went cold — its next message starts from a summary',
    );
    expect(asideCompactToast("done", null)).toContain('"untitled"');
    expect(asideCompactToast("failed", "x")).toBeNull();
  });
  it("says what Undo did", () => {
    expect(asideUndoToast("dropped")).toBe("Undone — the aside continues its full session");
    expect(asideUndoToast("next-question")).toBe("Undone — the aside's next message goes back to its full session");
    expect(asideUndoToast("while-running")).toBe(
      "Undone — the message running now started from the summary; the aside's next message goes back to its full session",
    );
  });
});
