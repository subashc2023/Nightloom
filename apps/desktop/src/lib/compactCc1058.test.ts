// Item 1058: his Compact on a Claude Code chat — the control's rules, the undo's reading of the log, the
// divider's words, and that only a call (his click) compacts. Logic only; no component source is read.
import { describe, expect, it, vi, beforeEach } from "vitest";

const calls: string[] = [];
let fail: string | null = null;
vi.mock("./api", () => ({
  compactClaude: vi.fn(async (chat: string) => {
    calls.push(`compact:${chat}`);
    if (fail) throw new Error(fail);
    return { record: "/p/.nightloom/compact/c1/record.txt", ledger: "/p/.nightloom/compact/c1/ledger.md", turn: "T0042", ledger_chars: 9000 };
  }),
  uncompactClaude: vi.fn(async (chat: string) => {
    calls.push(`undo:${chat}`);
  }),
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));

import { activeCompact, chatSessionOf, compactBlock, compactLabel, compactNow, compactShown, compacting, hasAgentSession, undoCompact } from "./compactCc.svelte";
import { handOffLine, handOffTip, handOffsOf } from "./home";
import { chaptersOf } from "./chapters";
import type { SessionEvent } from "./types";

const at = "2026-12-01T12:00:00Z";
const user = (text: string): SessionEvent => ({ event: "user_message", text, at }) as unknown as SessionEvent;
const sess = (id: string): SessionEvent => ({ event: "agent_session", agent: "claude-code", id, at });
const compactEv = (from: string): SessionEvent => ({
  event: "hand_off",
  brief: "# Carried ledger for this chat",
  context: 312_000,
  reason: "compact",
  compact: { from_session: from, record: "/p/.nightloom/compact/c1/record.txt", turn: "T0042" },
  at,
});

const facts = { chat: "c1", engine: "claude-code", mode: "normal", busy: false, hasSession: true };

beforeEach(() => {
  calls.length = 0;
  fail = null;
  for (const k of Object.keys(compacting)) delete compacting[k];
});

describe("item 1058: where the control is drawn", () => {
  it("is drawn on a Claude Code chat with a log, and absent elsewhere", () => {
    expect(compactShown(facts)).toBe(true);
    expect(compactShown({ ...facts, engine: "provider" })).toBe(false);
    expect(compactShown({ ...facts, mode: "incognito" })).toBe(false);
    expect(compactShown({ ...facts, mode: "ephemeral" })).toBe(false);
    expect(compactShown({ ...facts, chat: null })).toBe(false);
  });

  it("is off, with a two-line reason, while a reply runs, while it compacts, and before any session", () => {
    expect(compactBlock(facts, undefined)).toBeNull();
    // ~~A running reply blocked Compact on every engine~~ — item 1362 (2026-12-19): on a Claude Code chat it arms
    // "compact when it ends" (compactAfter1362.test.ts); a ChatGPT chat keeps the refusal.
    expect(compactBlock({ ...facts, busy: true }, undefined)).toBeNull();
    const busy = compactBlock({ ...facts, engine: "codex", busy: true }, undefined);
    expect(busy).toBe("A reply is running.\nCompact when it ends.");
    expect(compactBlock(facts, { stage: "running", message: "" })?.split("\n")).toHaveLength(2);
    expect(compactBlock({ ...facts, hasSession: false }, undefined)).toMatch(/^Nothing to compact yet\.\n/);
    expect(compactLabel({ stage: "running", message: "" })).toBe("Compacting…");
    expect(compactLabel(undefined)).toBe("Compact");
  });
});

describe("item 1058: the log after a compaction", () => {
  it("reads the live compaction, and the undo's session record as its end", () => {
    const evs = [user("hi"), sess("old"), compactEv("old")];
    expect(activeCompact(evs)).toMatchObject({ from_session: "old", turn: "T0042", index: 2 });
    expect(chatSessionOf(evs)).toBeNull();
    expect(hasAgentSession(evs)).toBe(true);
    const continued = [...evs, sess("new"), user("next")];
    expect(activeCompact(continued)?.from_session).toBe("old");
    expect(chatSessionOf(continued)).toBe("new");
    const undone = [...continued, sess("old")];
    expect(activeCompact(undone)).toBeNull();
    expect(chatSessionOf(undone)).toBe("old");
  });

  it("after undoing a second compaction, the first is live again (review 2026-12-01)", () => {
    const evs = [user("hi"), sess("s0"), compactEv("s0"), sess("s1"), compactEv("s1"), sess("s2")];
    expect(activeCompact(evs)).toMatchObject({ from_session: "s1", index: 4 });
    const back = [...evs, sess("s1")];
    expect(activeCompact(back)).toMatchObject({ from_session: "s0", index: 2 });
    expect(activeCompact([...back, sess("s0")])).toBeNull();
  });

  it("does not read a plain hand-off as a compaction", () => {
    const plain: SessionEvent = { event: "hand_off", brief: "b", context: 10, reason: "soft", at };
    expect(activeCompact([sess("a"), plain])).toBeNull();
  });

  it("draws the divider as a compaction, in both transcripts and on the phone's chapters", () => {
    const [h] = handOffsOf([sess("old"), compactEv("old")]);
    expect(h.reason).toBe("compact");
    expect(handOffLine(h)).toMatch(/^Compacted · 312k → summary/);
    expect(handOffTip(h).split("\n")).toHaveLength(2);
    expect(handOffLine({ context: 212_000, at, reason: "soft" })).toMatch(/^Handed off in place/);
    const ch = chaptersOf([user("hi"), sess("old"), compactEv("old"), user("after")], [true, true, true, true]);
    expect(ch.find((c) => c.kind === "hand_off")?.title).toBe("Compacted");
  });
});

describe("item 1058: only a call compacts", () => {
  it("compacts once per click, says the outcome, and reloads", async () => {
    const toasts: string[] = [];
    let reloaded = 0;
    const r = await compactNow("c1", null, (t) => toasts.push(t), () => void reloaded++);
    expect(r?.turn).toBe("T0042");
    expect(calls).toEqual(["compact:c1"]);
    expect(compacting.c1.stage).toBe("done");
    expect(reloaded).toBe(1);
    expect(toasts[0]).toMatch(/^Compacted at T0042/);
  });

  it("a failure says so, changes nothing on screen, and leaves the button ready", async () => {
    fail = "The ledger request failed: timeout — nothing changed";
    const toasts: string[] = [];
    let reloaded = 0;
    expect(await compactNow("c1", null, (t) => toasts.push(t), () => void reloaded++)).toBeNull();
    expect(reloaded).toBe(0);
    expect(toasts[0]).toMatch(/^Compact did not happen: .*nothing changed/);
    expect(compacting.c1.stage).toBe("failed");
    expect(compactBlock(facts, compacting.c1)).toBeNull();
  });

  it("refuses a second click while one runs", async () => {
    compacting.c1 = { stage: "running", message: "" };
    expect(await compactNow("c1", null, () => {}, () => {})).toBeNull();
    expect(calls).toEqual([]);
  });

  it("undo calls the Mac's undo", async () => {
    expect(await undoCompact("c1", "p", () => {}, () => {})).toBe(true);
    expect(calls).toEqual(["undo:c1"]);
  });
});
