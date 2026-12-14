// Item 1260 (blocker 2624, 2026-12-13): the cache-miss toast fires when the turn's first request returns —
// seconds after Send — priced at that request's re-write, not the run's total; the run's end adds no second one.
import { describe, expect, it } from "vitest";
import { firstRoundMiss, missToast, rewriteUsd, turnBase, turnMiss } from "./cacheCost";
import { app, firstRoundArrived, type TurnCtx } from "./state.svelte";
import { toastHistory } from "./state/toasts.svelte";
import type { SessionEvent, Usage } from "./types";

const at = "2026-12-13T19:24:30Z";
const sess = (id: string): SessionEvent => ({ event: "agent_session", agent: "claude-code", id, at }) as SessionEvent;
const reply = (input: number, read: number): SessionEvent =>
  ({ event: "assistant_message", text: "ok", usage: { input_tokens: input, output_tokens: 500, cache_read_tokens: read, cache_write_tokens: input - read }, at }) as unknown as SessionEvent;
const user = { event: "user_message", text: "q", at } as unknown as SessionEvent;
const comp = { event: "hand_off", brief: "seed", context: 220_677, reason: "compact", compact: { from_session: "a", record: "/r", turn: "T1", trigger: "auto-cold" }, at } as SessionEvent;
/** 1253's miss: 61k re-written, nothing read. */
const first: Usage = { input_tokens: 61_000, output_tokens: 0, cache_read_tokens: 0, cache_write_tokens: 61_000 };
/** Opus-shaped rates, USD per MTok: read $0.50, 1-hour write $8. */
const opus = { read: 0.5, write: 8, from: "test" };

describe("1260: the first round's miss, priced at its re-write", () => {
  it("61k written at the Opus write rate is ≈ $0.49, not the run's $3.41", () => {
    const base = turnBase([sess("a"), reply(60_000, 59_000)]);
    const f = firstRoundMiss(base, first, false);
    expect(f).toEqual({ what: "turn", read: 0, context: 60_000, written: 61_000 });
    const costUsd = rewriteUsd(f!.read, f!.written, opus);
    expect(costUsd).toBeCloseTo(0.488, 3);
    expect(missToast({ ...f!, costUsd, est: { five_hour: 0.7, seven_day: null } })).toBe(
      "Cache missed on this turn (read 0%) — re-wrote 61k · ≈ $0.49 API · ≈ 0.7% of 5 h",
    );
  });

  it("a hit, a chosen change (1253's compaction, a pending setting) and a first turn toast nothing", () => {
    const hit: Usage = { input_tokens: 61_000, output_tokens: 0, cache_read_tokens: 59_000, cache_write_tokens: 2_000 };
    expect(firstRoundMiss(turnBase([sess("a"), reply(60_000, 59_000)]), hit, false)).toBeNull();
    expect(firstRoundMiss(turnBase([sess("a"), reply(220_000, 219_000), comp, sess("b")]), first, false)).toBeNull();
    expect(firstRoundMiss(turnBase([sess("a"), reply(60_000, 59_000)]), first, true)).toBeNull();
    expect(firstRoundMiss(turnBase([sess("a"), user]), first, false)).toBeNull();
  });

  it("the run-end fallback judges the log as before (1253's undone compaction still misses)", () => {
    const evs = [sess("a"), reply(220_000, 219_000), comp, sess("b"), sess("a"), user, reply(221_000, 0)];
    expect(turnMiss(evs, 1)?.what).toBe("turn");
    expect(turnMiss([sess("a"), reply(220_000, 219_000), comp, sess("b"), user, reply(60_754, 0)], 1)).toBeNull();
  });
});

describe("1260: one toast per turn, at its first round", () => {
  it("toasts at the first round's arrival, priced from the rates, and never again for the turn", async () => {
    app.activeSessionId = "c1";
    app.parked = null;
    app.events = [sess("a"), reply(60_000, 59_000)];
    app.connection = { engine: "anthropic", price: { input: 5, cache_read: 0.5, cache_write: 8 } } as unknown as typeof app.connection;
    const turn = {
      chat: "c1",
      detached: false,
      key: "t1",
      miss: { base: turnBase(app.events), keyChosen: false, chat: "c1", done: false },
    } as TurnCtx;
    const before = toastHistory.length;
    firstRoundArrived(turn, first);
    // The round's own `usage` later, and the run's end (which checks `done`), add nothing.
    firstRoundArrived(turn, { ...first, output_tokens: 900 });
    expect(turn.miss?.done).toBe(true);
    await new Promise((r) => setTimeout(r, 0));
    await new Promise((r) => setTimeout(r, 0));
    const added = toastHistory.slice(before).filter((t) => t.text.startsWith("Cache missed"));
    expect(added.map((t) => t.text)).toEqual(["Cache missed on this turn (read 0%) — re-wrote 61k · ≈ $0.49 API"]);
  });
});
