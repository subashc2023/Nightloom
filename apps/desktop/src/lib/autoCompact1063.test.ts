// Item 1063: automatic compaction's front end — the divider's words for each trigger and after an undo,
// Undo only on the live compaction, the toast rule, the Settings sub-line, the phone's never op.
// Logic only; no component source is read.
import { describe, expect, it } from "vitest";
import { handOffLine, handOffTip, handOffsOf } from "./home";
import { autoCompactNotice, autoCompactSubline, floorForModel, liveCompactLine, liveCompaction, neverSub, neverTip, shortTitle, triggerOf, undoOffered, undoTip, waitingChats } from "./autoCompact";
import { floorOf, neverAction, neverOf, readNever, setNeverOn } from "../remote/autoCompactPhone";
import type { SessionEvent } from "./types";

const at = "2026-12-01T12:12:00Z";
const sess = (id: string): SessionEvent => ({ event: "agent_session", agent: "claude-code", id, at }) as SessionEvent;
const comp = (from: string, trigger?: "auto-cold" | "fly"): SessionEvent =>
  ({
    event: "hand_off",
    brief: "# ledger",
    context: 212_000,
    reason: "compact",
    compact: { from_session: from, record: "/r", turn: "T9", ...(trigger ? { trigger } : {}) },
    at,
  }) as SessionEvent;

describe("the divider's line", () => {
  it("says what triggered it", () => {
    const [click] = handOffsOf([sess("a"), comp("a")]);
    const [cold] = handOffsOf([sess("a"), comp("a", "auto-cold")]);
    const [fly] = handOffsOf([sess("a"), comp("a", "fly")]);
    expect(click.trigger).toBe("click");
    expect(handOffLine(click)).toMatch(/^Compacted · 212k → summary · /);
    expect(handOffLine(cold, new Date(at))).toMatch(/^Compacted automatically while idle · 212k → summary · \d{1,2}:\d{2} [AP]M$/);
    expect(handOffLine(fly)).toMatch(/^Compacted automatically while your Mac was closed · 212k → summary · /);
  });

  it("says undone after an Undo (the chat resumed the session it left)", () => {
    const [cold] = handOffsOf([sess("a"), comp("a", "auto-cold"), sess("a")]);
    expect(cold.undone).toBe(true);
    expect(handOffLine(cold)).toBe("Compacted automatically while idle · undone");
    const [click] = handOffsOf([sess("a"), comp("a"), sess("a")]);
    expect(handOffLine(click)).toBe("Compacted · undone");
  });

  it("keeps a two-line tooltip, numbers first", () => {
    const [cold] = handOffsOf([sess("a"), comp("a", "auto-cold")]);
    const t = handOffTip(cold).split("\n");
    expect(t).toHaveLength(2);
    expect(t[0].startsWith("212k")).toBe(true);
    expect(undoTip(false).split("\n")).toHaveLength(2);
    expect(undoTip(true)).toMatch(/^A reply is running/);
    expect(neverTip(true).split("\n")).toHaveLength(2);
  });
});

describe("Undo is offered only on the live compaction", () => {
  it("the newest, not undone", () => {
    const evs = [sess("a"), comp("a", "auto-cold"), sess("b"), comp("b", "auto-cold")];
    const hs = handOffsOf(evs);
    const live = liveCompaction(evs)?.index ?? null;
    expect(live).toBe(3);
    expect(hs.map((h) => undoOffered(h, live))).toEqual([false, true]);
  });

  it("after undoing the second, the first is live again; after undoing both, none", () => {
    const one = [sess("a"), comp("a"), sess("b"), comp("b", "auto-cold"), sess("b")];
    expect(liveCompaction(one)?.index).toBe(1);
    const both = [...one, sess("a")];
    expect(liveCompaction(both)).toBeNull();
    expect(handOffsOf(both).some((h) => undoOffered(h, liveCompaction(both)?.index))).toBe(false);
  });

  it("a later plain hand-off ends the compaction's life", () => {
    const evs = [sess("a"), comp("a"), { event: "hand_off", brief: "", context: 1, reason: "soft", at } as SessionEvent];
    expect(liveCompaction(evs)).toBeNull();
  });

  it("the phone's notice is the live divider's line", () => {
    expect(liveCompactLine([sess("a"), comp("a", "auto-cold")])).toMatch(/^Compacted automatically while idle · 212k/);
    expect(liveCompactLine([sess("a")])).toBeNull();
  });
});

describe("the window's reaction to a claude-compact event", () => {
  it("toasts and reloads only a finished automatic compaction", () => {
    expect(autoCompactNotice("done", "auto-cold")).toEqual({ reload: true, toast: "Compacted automatically while idle — Undo is on the divider" });
    expect(autoCompactNotice("done", "fly")?.toast).toBe("Compacted automatically while your Mac was closed — Undo is on the divider");
    expect(autoCompactNotice("failed", "auto-cold")).toBeNull();
    expect(autoCompactNotice("running", "auto-cold")).toBeNull();
    expect(autoCompactNotice("done", "click")).toBeNull();
    // An older payload has no trigger: his click.
    expect(autoCompactNotice("done", undefined)).toBeNull();
    expect(triggerOf(undefined)).toBe("click");
  });
});

describe("the Settings switch's sub-line", () => {
  it("shows the floor from Rust", () => {
    expect(autoCompactSubline(200_000)).toBe(
      "Claude Code chats over 200k, 5 min before their cache goes cold · Undo on the divider keeps the cache for those 5 min; turns sent since stay out",
    );
    // Vet row 17 ii: never "Undo any time" (after the 5 min an Undo re-sends the full chat cold).
    expect(autoCompactSubline(200_000)).not.toMatch(/any time/);
    expect(autoCompactSubline(300_000)).toMatch(/over 300k/);
    expect(autoCompactSubline(null)).toMatch(/over 175k/);
  });

  it("says the per-model floors when Rust gives them (1064)", () => {
    const sub = autoCompactSubline(200_000, { fable: 125_000, sonnetNever: true });
    expect(sub).toMatch(/^Claude Code chats over 200k \(Fable over 125k, Sonnet never\), 5 min/);
    expect(autoCompactSubline(200_000, { fable: 200_000, sonnetNever: false })).not.toMatch(/Fable|Sonnet/);
  });

  it("picks a chat's floor by the model of its last reply", () => {
    const d = { floor: 200_000, fable: 125_000, sonnetNever: true };
    expect(floorForModel("claude-opus-5-5", d)).toBe(200_000);
    expect(floorForModel("claude-fable-5-2", d)).toBe(125_000);
    expect(floorForModel("claude-sonnet-5-5", d)).toBe("never");
    expect(floorForModel(undefined, d)).toBe(200_000);
    expect(floorForModel("claude-sonnet-5-5", { floor: 200_000 })).toBe(200_000);
    expect(floorForModel("claude-opus-5-5", {})).toBeNull();
    expect(neverTip(false, "never")).toBe("This model never auto-compacts\nCompact still works");
    expect(neverTip(false, 125_000)).toMatch(/over 125k/);
    expect(neverSub(false, "never")).toBe("Off — this model never auto-compacts; Compact still works");
  });
});

describe("the phone's per-chat toggle", () => {
  it("reads without never, sets with it, and reads the note", async () => {
    expect(neverAction()).toEqual({ op: "auto_compact_never" });
    expect(neverAction(true)).toEqual({ op: "auto_compact_never", never: true });
    expect(neverOf({ note: "never" })).toBe(true);
    expect(neverOf({ note: "auto" })).toBe(false);
    expect(neverOf({ note: "never 150000" })).toBe(true);
    expect(floorOf({ note: "auto 150000" })).toBe(150000);
    expect(floorOf({ note: "auto" })).toBeNull();
    // 1064: a Sonnet chat's note says "never" for the floor; an older Mac sends the number.
    expect(floorOf({ note: "auto never" })).toBe("never");
    expect(floorOf({ note: "auto never off" })).toBe("never");
    const sent: unknown[] = [];
    const via = {
      act: async (chat: string, a: unknown) => {
        sent.push([chat, a]);
        const n = (a as { never?: boolean }).never;
        return { chat, events: [], note: n ? "never" : "auto 200000" };
      },
    };
    expect(await readNever(via, "c1", null)).toEqual({ never: false, floor: 200000, on: true });
    expect(await setNeverOn(via, "c1", null, true)).toBe(true);
    expect(sent).toEqual([
      ["c1", { op: "auto_compact_never" }],
      ["c1", { op: "auto_compact_never", never: true }],
    ]);
    // An older Mac refuses the op: unknown, so the row stays disabled.
    expect(await readNever({ act: async () => Promise.reject(new Error("409")) }, "c1", null)).toBeNull();
  });
});

describe("follow-up: the floor and the chat's name", () => {
  it("names the floor Rust gives, 175k only when it gave none", () => {
    expect(neverTip(false, 200_000)).toMatch(/over 200k/);
    expect(neverTip(false, null)).toMatch(/over 175k/);
    expect(neverSub(false, 180_000)).toBe("Off — compacted just before its cache goes cold, over 180k");
    expect(neverSub(null, 180_000)).toBe("Reading this chat's choice…");
  });

  it("names another chat in the toast, cut to ~40 characters", () => {
    expect(autoCompactNotice("done", "auto-cold", "Refactor the sync engine")?.toast).toBe(
      "“Refactor the sync engine” compacted automatically while idle — Undo is on its divider",
    );
    const long = "A very long chat title that goes on and on past forty characters";
    expect(shortTitle(long)).toHaveLength(40);
    expect(shortTitle(long).endsWith("…")).toBe(true);
    expect(shortTitle("  ")).toBe("a chat");
    // The open chat's stays unnamed.
    expect(autoCompactNotice("done", "auto-cold", null)?.toast).toBe("Compacted automatically while idle — Undo is on the divider");
  });
});

describe("follow-up: the chats with a message waiting (auto-compact holds back)", () => {
  it("collects queued rows, scheduled sends and waiting resumes, by chat id", () => {
    const drafts = { c1: { queue: [{ id: 1 }] }, c2: { queue: [] }, "new:p1:normal": { queue: [{ id: 2 }] }, "aside:abc": { queue: [{ id: 3 }] } };
    const scheduled = { c3: { key: "c3" }, "new:unfiled:normal": { key: "x" } };
    const resumes = { c4: { chat: "c4" }, c1: { chat: "c1" } };
    expect(waitingChats(drafts, scheduled, resumes)).toEqual(["c1", "c3", "c4"]);
  });

  it("is empty when nothing waits (the call clears Rust's set)", () => {
    expect(waitingChats({ c1: { queue: [] }, c2: undefined }, {}, {})).toEqual([]);
  });
});
