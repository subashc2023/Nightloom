import { describe, expect, it } from "vitest";
import { modelFloor, partsOf, summarySections, wholeOf } from "./fullHistory.svelte";
import type { SessionEvent } from "./types";

// Item 1173: the Summary's sections, the parts of a compacted chat, and Model's view's first drawn item.
const BRIEF = [
  "# Carried ledger for this chat (written when the chat was compacted)",
  "Read the record before guessing.",
  "",
  "## 1. Now",
  "- the drop line",
  "- pinned tabs",
  "## 2. Open questions",
  "Is 150% the only zoom?",
  "## 6. His messages, copied by code word for word (cut at 260 characters)",
  "- fix the drop line",
].join("\n");

describe("summarySections", () => {
  it("drops the # title, keeps the rules before the first section as its own, and never leaves a raw ##", () => {
    const s = summarySections(BRIEF);
    expect(s.map((x) => x.title)).toEqual(["How it starts", "Now", "Open questions", "His messages, copied by code word for word (cut at 260 characters)"]);
    expect(s.map((x) => x.items)).toEqual([1, 2, 1, 1]);
    expect(s.map((x) => x.his)).toEqual([false, false, false, true]);
    expect(s.some((x) => x.title.includes("#") || x.title.toLowerCase().includes("ledger"))).toBe(false);
  });
  it("a summary with no sections is one", () => {
    expect(summarySections("Codex keeps its summary to itself.")).toEqual([{ title: "Summary", body: "Codex keeps its summary to itself.", items: 1, his: false }]);
    expect(summarySections("")).toEqual([]);
  });
});

const AT = "2026-12-05T10:00:00Z";
const compact = (from: string, context: number, brief = "x".repeat(400)) =>
  ({ event: "hand_off", reason: "compact", brief, context, at: AT, compact: { from_session: from, record: "r", turn: "t", trigger: "click" } }) as unknown as SessionEvent;
const user = (text: string) => ({ event: "user_message", text, at: AT }) as unknown as SessionEvent;

describe("partsOf / modelFloor", () => {
  it("no compaction: no parts, no floor", () => {
    expect(partsOf([user("a")], 10)).toEqual([]);
    expect(modelFloor([{ index: 0 }], null, "model")).toBe(0);
  });
  it("two compactions: three parts, the summary each started from taken off", () => {
    const evs = [user("a"), compact("s1", 300_000), user("b"), compact("s2", 250_000), user("c")];
    const p = partsOf(evs, 40_000);
    expect(p.map((x) => x.tokens)).toEqual([300_000, 250_000 - 100, 40_000]);
    expect(wholeOf(p)).toBe(300_000 + 249_900 + 40_000);
  });
  it("Model's view starts at the first item after the live compaction; Whole chat at 0", () => {
    const items = [{ index: 0 }, { index: 2 }, { index: 4 }];
    expect(modelFloor(items, 3, "model")).toBe(2);
    expect(modelFloor(items, 3, "whole")).toBe(0);
    expect(modelFloor(items, 9, "model")).toBe(3);
  });
});
