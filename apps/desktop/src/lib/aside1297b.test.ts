// Item 1297 (w-1297b, his rule "every main-chat surface exists in asides too"): the Mac aside's surfaces the audit
// (nightshift notes/runner-design/1297-audit-2026-12-15.md, rows #7-#14) found missing — each tested at the pure
// layer that feeds the shared transcript, rail and top bar.
import { describe, expect, it } from "vitest";
import { asideEvents, compactPlace } from "./asideTranscript";
import { asideAgents, asideTodos } from "./asideAgents";
import { handOffsOf } from "./home";
import { liveCompaction } from "./autoCompact";
import { modelFloor, partsOf } from "./fullHistory.svelte";
import type { AsideCompactView } from "./api";
import type { AsideTurn, Segment, SubagentRow } from "./state.svelte";

const turn = (over: Partial<AsideTurn>): AsideTurn => ({
  seq: 1,
  question: "q",
  partial: "a",
  answer: "a",
  error: null,
  cancelled: false,
  cacheRead: 0,
  segments: [{ kind: "text", text: "a" }],
  ...over,
});
const at = (iso: string) => new Date(iso).getTime();
const view = (over: Partial<AsideCompactView> = {}): AsideCompactView => ({
  stage: "pending",
  at_ms: at("2026-12-15T10:00:00Z"),
  seed: "# Summary\n## 1. Goal\n- ship it",
  trigger: "auto-cold",
  from_session: "s-old",
  record: "/r/record.txt",
  turn: "T0009",
  undone: false,
  in_flight: false,
  ...over,
});

describe("1297 #7: a pinned aside's compaction is drawn as the chat's", () => {
  const before = turn({ seq: 1, startedAt: at("2026-12-15T09:00:00Z"), at: "2026-12-15T09:01:00Z", context: 212_000 });
  const after = turn({ seq: 2, startedAt: at("2026-12-15T11:00:00Z"), at: "2026-12-15T11:01:00Z" });

  it("a hand_off (compact) goes before the first exchange asked after it, with the summary and the context it replaced", () => {
    const ev = asideEvents({ turns: [before, after] }, undefined, null, view());
    const hs = handOffsOf(ev.events);
    expect(hs).toHaveLength(1);
    expect(hs[0]).toMatchObject({ reason: "compact", trigger: "auto-cold", context: 212_000, brief: view().seed, undone: false });
    const userAfter = ev.events.findIndex((e, i) => e.event === "user_message" && ev.turnOf[i] === 1);
    expect(hs[0].index).toBe(userAfter - 1);
    // Live: the divider carries Undo, and Summary view draws from the exchange after it.
    expect(liveCompaction(ev.events)?.index).toBe(hs[0].index);
    const items = ev.events.map((_, index) => ({ index })).filter((x) => ev.events[x.index].event !== "hand_off");
    expect(modelFloor(items, hs[0].index, "model")).toBe(items.findIndex((x) => x.index === userAfter));
    // The rail's view switch has its parts.
    expect(partsOf(ev.events, 5_000).length).toBe(2);
  });

  it("written while idle with no question since: at the thread's end", () => {
    expect(compactPlace([before], view().at_ms)).toBe(1);
    const ev = asideEvents({ turns: [before] }, undefined, null, view());
    expect(ev.events[ev.events.length - 1].event).toBe("hand_off");
    expect(ev.turnOf[ev.events.length - 1]).toBe(0);
  });

  it("his Undo: the divider says undone, nothing is live, no view switch", () => {
    const ev = asideEvents({ turns: [before, after] }, undefined, null, view({ stage: "live", undone: true }));
    expect(handOffsOf(ev.events)[0].undone).toBe(true);
    expect(liveCompaction(ev.events)).toBeNull();
    expect(partsOf(ev.events, 5_000)).toEqual([]);
  });

  it("no compaction: no divider (as before)", () => {
    expect(handOffsOf(asideEvents({ turns: [before, after] }).events)).toEqual([]);
  });
});

describe("1297 #8: the reply's $ on its footer", () => {
  it("is what the answer itself added, never the CLI's running figure", () => {
    const ev = asideEvents({ turns: [turn({ added: 0.42, cost: 40.47, usage: { input_tokens: 9, output_tokens: 3 } })] });
    const reply = ev.events.find((e) => e.event === "assistant_message");
    expect(reply && "cost" in reply ? reply.cost : undefined).toBe(0.42);
  });
  it("none kept: none drawn", () => {
    const ev = asideEvents({ turns: [turn({ cost: 40.47 })] });
    const reply = ev.events.find((e) => e.event === "assistant_message");
    expect(reply && "cost" in reply ? reply.cost : undefined).toBeUndefined();
  });
});

const row = (id: string, status: string, tokens = 10): SubagentRow =>
  ({ tool_use_id: id, status, tokens, session: "chat-1", turn: 1, startedAt: 0, updatedAt: 0, heardAt: 0, segments: [] }) as unknown as SubagentRow;
const agentCall = (id: string): Segment => ({ kind: "tool", call: { id, name: "Agent", input: {}, result: null } });

describe("1297 #11: the agents chip over an aside reads the aside's own subagents", () => {
  const rows = [row("a1", "completed", 5), row("a2", "running", 7), row("chat-own", "running", 100)];
  it("its newest exchange with agents, plus any still running; never the chat's own", () => {
    const got = asideAgents([{ segments: [agentCall("a2")] }, { segments: [agentCall("a1")] }], rows);
    expect(got.rows.map((r) => r.tool_use_id).sort()).toEqual(["a1", "a2"]);
    expect(got.running).toBe(1);
    expect(got.tokens).toBe(12);
  });
  it("none spawned: no chip", () => {
    expect(asideAgents([{ segments: [{ kind: "text", text: "x" }] }], rows).rows).toEqual([]);
  });
});

describe("1297 #12: the aside's own to-do list", () => {
  const todo = (id: string, todos: unknown): Segment => ({ kind: "tool", call: { id, name: "TodoWrite", input: { todos }, result: null } });
  it("the newest TodoWrite of its answers", () => {
    const turns = [
      { segments: [todo("t1", [{ content: "old", status: "pending" }])] },
      { segments: [todo("t2", [{ content: "read", status: "completed" }, { content: "fix", status: "in_progress" }, { content: "ship", status: "weird" }])] },
    ];
    expect(asideTodos(turns)).toEqual([
      { content: "read", status: "completed" },
      { content: "fix", status: "in_progress" },
      { content: "ship", status: "pending" },
    ]);
  });
  it("none written: empty", () => {
    expect(asideTodos([{ segments: [agentCall("x")] }])).toEqual([]);
  });
});
