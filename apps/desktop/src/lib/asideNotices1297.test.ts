import { describe, expect, it } from "vitest";
import { asideTurnEvent, type AsideTurn, type Segment } from "./state.svelte";
import { COMPACTED_NOTICE, LIVE_NOTICE_TYPES, applyLiveNotice } from "./state/liveNotices";
import type { TurnEvent } from "./types";

/**
 * Item 1297a (the 1297 audit's #4-#6): an aside's running answer draws the chat's live lines — the CLI retrying,
 * helpers still running at its end, a message passed on to a helper, Nightloom waking the main agent, the tool round
 * limit, the model's own compaction — by the same `applyLiveNotice` the chat's `applyTurnEventTo` calls. Rust
 * forwards them (`aside_drawn`; `every_turn_event_reaches_an_aside_or_says_why`).
 */
const turn = (): AsideTurn => ({ seq: 4242, question: "q", partial: "", answer: null, error: null, cancelled: false, cacheRead: 0, startedAt: 0 });

const EVENTS: Record<(typeof LIVE_NOTICE_TYPES)[number], TurnEvent> = {
  retry: { type: "retry", attempt: 2, max_retries: 10, error: "overloaded", status: 529, delay_ms: 4000, waited_ms: null },
  still_running: { type: "still_running", tasks: ["Find the file"] },
  woke: { type: "woke", text: "x", agents: ["Find the file"] },
  budget_wake: { type: "budget_wake", text: "x", kind: ["near"], pct: 80, cap: 85, window: "five_hour" },
  round_limit: { type: "round_limit", rounds: 40 },
  relayed: { type: "relayed", to: "a1", agent_id: null, text: "also check b", ok: true, detail: "" },
  compacted: { type: "compacted", summary: "s" },
};

const kinds = (segs: Segment[] | undefined) => (segs ?? []).map((s) => s.kind);

describe("1297a: an aside's answer draws the chat's live lines", () => {
  it("each live line lands in the aside's segments as it does in the chat's", () => {
    for (const [type, ev] of Object.entries(EVENTS)) {
      const t = turn();
      asideTurnEvent(t, ev);
      const chat: Segment[] = [];
      applyLiveNotice(chat, ev, { chat: null });
      expect(t.segments, type).toEqual(chat);
      expect(t.segments?.length, type).toBe(1);
    }
  });

  it("the retry line updates in place and goes when the answer's first word arrives", () => {
    const t = turn();
    asideTurnEvent(t, EVENTS.retry);
    asideTurnEvent(t, { ...EVENTS.retry, attempt: 3 } as TurnEvent);
    expect(kinds(t.segments)).toEqual(["retry"]);
    expect((t.segments![0] as unknown as { attempt: number }).attempt).toBe(3);
    asideTurnEvent(t, { type: "text_delta", text: "Hi" });
    expect(kinds(t.segments)).toEqual(["text"]);
  });

  it("the aside's still-running line has no Stop (no turn key: its Stop would reach the open chat's session)", () => {
    const t = turn();
    asideTurnEvent(t, EVENTS.still_running);
    const seg = t.segments![0] as unknown as { kind: string; turn?: string; tasks: string[] };
    expect(seg.kind).toBe("still_running");
    expect(seg.tasks).toEqual(["Find the file"]);
    expect(seg.turn).toBeUndefined();
  });

  it("the model's compaction says so in the reply", () => {
    const t = turn();
    asideTurnEvent(t, EVENTS.compacted);
    expect(t.segments).toEqual([{ kind: "notice", text: COMPACTED_NOTICE }]);
  });

  it("an answered or stopped exchange takes no more lines", () => {
    const done = { ...turn(), answer: "x" };
    asideTurnEvent(done, EVENTS.round_limit);
    expect(done.segments).toBeUndefined();
    const stopped = { ...turn(), cancelled: true };
    asideTurnEvent(stopped, EVENTS.retry);
    expect(stopped.segments).toBeUndefined();
  });
});
