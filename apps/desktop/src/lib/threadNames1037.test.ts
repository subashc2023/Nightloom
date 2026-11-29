import { describe, expect, it } from "vitest";
import {
  acceptWith,
  forgetCounts,
  loadCounts,
  nudgeDue,
  offerDue,
  offerStale,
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

  // Review 2026-11-28, finding 4: he edits the keyword and clicks Rename
  // before the refetch lands — the names written are the edited keyword's.
  it("accepts against the keyword in the field, fetching it first when the offer is for another", async () => {
    const hertz: Offer = {
      keyword: "Hertz",
      renames: [{ id: "a", from: "WPE investor scope", to: "Hertz 1 (WPE investor scope)" }],
    };
    const asked: string[] = [];
    const written: string[][] = [];
    const load = async (k: string) => {
      asked.push(k);
      return hertz;
    };
    const write = async (r: { to: string }[]) => {
      written.push(r.map((x) => x.to));
      return { done: [], skipped: 0 };
    };
    expect(offerStale(offer, "Hertz", null)).toBe(true);
    const got = await acceptWith(offer, " Hertz ", null, load, write);
    expect(asked).toEqual(["Hertz"]);
    expect(written).toEqual([["Hertz 1 (WPE investor scope)"]]);
    expect(got.offer).toBe(hertz);
    // Unchanged field (or the server's cleaned spelling): no refetch.
    expect(offerStale(offer, "Stuart POC", null)).toBe(false);
    expect(offerStale(hertz, "hertz", "hertz")).toBe(false);
    expect(offerStale(offer, "", null)).toBe(false);
    await acceptWith(offer, "Stuart POC", null, load, write);
    expect(asked).toEqual(["Hertz"]);
  });

  // Review 2026-11-28, finding 5: every thread's nudge shares one count
  // call per project, not one offer per thread.
  it("asks for the counts once per project while they are fresh", async () => {
    forgetCounts();
    let calls = 0;
    const call = async () => {
      calls += 1;
      return { poc: 2 };
    };
    const a = await loadCounts("p1", call, 1000);
    const b = await loadCounts("p1", call, 2000);
    expect(a).toEqual({ poc: 2 });
    expect(b).toBe(a);
    expect(calls).toBe(1);
    await loadCounts("p2", call, 3000);
    expect(calls).toBe(2);
    await loadCounts("p2", call, 3000 + 61_000);
    expect(calls).toBe(3);
    forgetCounts();
    await loadCounts("p2", call, 3000 + 61_001);
    expect(calls).toBe(4);
    expect(nudgeDue(undefined, 2)).toBe(true);
    expect(nudgeDue(undefined, 0)).toBe(false);
    expect(nudgeDue(undefined, undefined)).toBe(false);
    expect(nudgeDue({ state: "later" }, 2)).toBe(false);
  });
});
