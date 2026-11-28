import { describe, expect, it } from "vitest";
import {
  offerDue,
  readMarks,
  resultLine,
  threadKey,
  undoOf,
  writeMark,
  type Offer,
} from "./threadNames";

// Item 1037 (N2): the thread rename offer's memory and wording. The names
// themselves are Rust's (chat_series::rename_offer, tested there).

function memStore() {
  const m = new Map<string, string>();
  return {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => void m.set(k, v),
  };
}

const offer: Offer = {
  keyword: "Stuart POC",
  renames: [{ id: "a", from: "WPE investor scope", to: "Stuart POC 3 (WPE investor scope)" }],
};

describe("the rename offer", () => {
  it("shows once: due until Accept or Not now settles it, and never with nothing to rename", () => {
    expect(offerDue(undefined, offer)).toBe(true);
    expect(offerDue(undefined, { keyword: "k", renames: [] })).toBe(false);
    expect(offerDue(undefined, null)).toBe(false);
    expect(offerDue({ state: "later" }, offer)).toBe(false);
    expect(offerDue({ state: "accepted", undo: [] }, offer)).toBe(false);
  });

  it("keeps each thread's mark apart, per project, and forgets one on null", () => {
    const s = memStore();
    writeMark(threadKey("p1", "poc"), { state: "later" }, s);
    writeMark(threadKey("p2", "poc"), { state: "accepted", undo: undoOf(offer.renames) }, s);
    const all = readMarks(s);
    expect(all["p1/poc"]).toEqual({ state: "later" });
    expect(all["p2/poc"]).toEqual({
      state: "accepted",
      undo: [{ id: "a", from: "Stuart POC 3 (WPE investor scope)", to: "WPE investor scope" }],
    });
    writeMark("p1/poc", null, s);
    expect(readMarks(s)["p1/poc"]).toBeUndefined();
    expect(threadKey(null, "poc")).toBe("-/poc");
  });

  it("says what was written and what was left alone", () => {
    expect(resultLine("Renamed", { done: offer.renames, skipped: 0 })).toBe("Renamed 1 chat");
    expect(resultLine("Put back", { done: [], skipped: 2 })).toBe(
      "Put back 0 chats; 2 left as they were (renamed since, or running a turn)",
    );
  });
});
