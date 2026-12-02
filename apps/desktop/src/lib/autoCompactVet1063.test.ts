// 1063 vet (2026-12-02), row 17: the four wording fixes — where Undo goes under a second compaction (toast,
// divider tip, rail label), the never toggle with Settings off (Mac tip, phone row, the note that carries it),
// and no cache or context reading of the full chat while a compaction is live. Logic only.
import { describe, expect, it } from "vitest";
import { neverSub, neverTip, undoGoesTo, undoLabel, undoneToast, undoTip } from "./autoCompact";
import { settingsOnOf, floorOf, neverOf } from "../remote/autoCompactPhone";
import { cacheState } from "./cache";
import type { SessionEvent } from "./types";

const at = "2026-12-02T11:56:00Z";
const sess = (id: string): SessionEvent => ({ event: "agent_session", agent: "claude-code", id, at }) as SessionEvent;
const comp = (from: string): SessionEvent =>
  ({ event: "hand_off", brief: "# ledger", context: 11_000, reason: "compact", compact: { from_session: from, record: "/r", turn: "T1", trigger: "auto-cold" }, at }) as SessionEvent;
const reply = (sentAt: string): SessionEvent =>
  ({
    event: "assistant_message",
    text: "ok",
    usage: { input_tokens: 10_000, output_tokens: 500, cache_read_input_tokens: 0, cache_creation_input_tokens: 10_000 },
    sent_at: sentAt,
    cache_ttl: "1h",
    at: sentAt,
  }) as unknown as SessionEvent;

describe("row 17 i: where Undo goes", () => {
  it("the full chat under one compaction, the earlier one under a second", () => {
    const one = [sess("a"), comp("a"), sess("b")];
    const two = [...one, comp("b"), sess("c")];
    expect(undoGoesTo(one)).toBe("full");
    expect(undoGoesTo(two)).toBe("earlier");
    // Undoing the second puts the first back live: its own Undo goes to the full chat.
    expect(undoGoesTo([...two, sess("b")])).toBe("full");
    expect(undoGoesTo([sess("a")])).toBeNull();
    expect(undoGoesTo(null)).toBeNull();
  });

  it("the toast, the divider's tip and the rail's label say so", () => {
    expect(undoneToast("full")).toBe("Back on the full chat — the next message resumes its session");
    expect(undoneToast("earlier")).toBe("Back on the earlier compaction — its divider has Undo for the full chat");
    expect(undoneToast("full", "Mac")).toBe("Back on the full chat on Mac");
    expect(undoneToast("earlier", "Mac")).toMatch(/^Back on the earlier compaction on Mac/);
    expect(undoneToast(null)).toMatch(/full chat/);
    const t = undoTip(false, true).split("\n");
    expect(t).toHaveLength(2);
    expect(t[0]).toBe("Back to the earlier compaction");
    expect(undoTip(false)).toMatch(/^Back to the full chat's session/);
    expect(undoTip(true, true)).toMatch(/^A reply is running/);
    expect(undoLabel(false)).toBe("Continue from the full chat instead");
    expect(undoLabel(true)).toBe("Continue from the earlier compaction instead");
  });
});

describe("row 17 iii: the never toggle with Settings off", () => {
  it("does not claim a compaction is coming", () => {
    expect(neverTip(false, 150_000, false)).toBe("Follows Settings, which is off\nNot compacted while idle");
    expect(neverTip(false, 150_000, true)).toMatch(/Compacted just before its cache goes cold/);
    // Not yet read from Rust: the old words (the default is on).
    expect(neverTip(false, 150_000, null)).toMatch(/Compacted just before/);
    expect(neverTip(true, 150_000, false)).toMatch(/^Off for this chat/);
    expect(neverSub(false, 150_000, false)).toBe("Off — the Mac's Settings has automatic compaction off");
    expect(neverSub(false, 150_000)).toMatch(/^Off — compacted just before/);
  });

  it("the phone reads the switch off the note, an older Mac's as on", () => {
    expect(settingsOnOf({ note: "auto 150000 off" })).toBe(false);
    expect(settingsOnOf({ note: "auto - off" })).toBe(false);
    expect(floorOf({ note: "auto - off" })).toBeNull();
    expect(floorOf({ note: "auto 150000 off" })).toBe(150000);
    expect(neverOf({ note: "auto 150000 off" })).toBe(false);
    expect(settingsOnOf({ note: "auto 150000" })).toBe(true);
    expect(settingsOnOf({ note: "never" })).toBe(true);
    expect(settingsOnOf(null)).toBe(true);
  });
});

describe("row 17 iv: no full-chat cache reading while a compaction is live", () => {
  const sent = "2026-12-02T11:55:57.000Z";
  const now = Date.parse(sent) + 60_000;
  it("the reply's cache before, none after the compaction, back after an Undo", () => {
    const before = [sess("a"), reply(sent)];
    expect(cacheState(before, now)?.warm).toBe(true);
    const after = [...before, comp("a"), sess("b")];
    expect(cacheState(after, now)).toBeNull();
    expect(cacheState([...after, sess("a")], now)?.warm).toBe(true);
    // The ledger session's own first reply times its own entry.
    const next = "2026-12-02T11:58:22.000Z";
    expect(cacheState([...after, reply(next)], Date.parse(next) + 1000)?.sentAt).toBe(Date.parse(next));
  });
});
