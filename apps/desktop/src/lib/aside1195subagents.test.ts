import { beforeEach, describe, expect, it } from "vitest";
import { app, asideStash, asideTurnEvent, type Aside, type AsideTurn } from "./state.svelte";
import { asideSubagentEvent } from "./state/segments.svelte";
import { findAsideChat } from "./state/asides.svelte";
import { rowsOf } from "./subagentRows";
import type { SubagentStatus, TurnEvent } from "./types";

/**
 * Item 1195: an aside's subagent shows where the chat's does — a row in the
 * chat's Running tasks (the rail's subagents panel reads the same rows), its
 * calls on that row and under the aside's spawning call.
 */
const status = (over: Partial<SubagentStatus> = {}): TurnEvent => ({
  type: "subagent_status",
  tool_use_id: "toolu_A",
  task_id: "a1",
  subagent_type: "general-purpose",
  description: "Find the file",
  prompt: "<nightloom-subagent-brief>…</nightloom-subagent-brief>\n\nFind the file.",
  status: "running",
  background: false,
  tokens: 0,
  tool_uses: 0,
  duration_ms: 0,
  usage: { input_tokens: 0, output_tokens: 0, cache_read_input_tokens: 0, cache_creation_input_tokens: 0 } as never,
  rounds: 0,
  ...over,
});
const turn = (seq: number): AsideTurn => ({ seq, question: "q", partial: "", answer: null, error: null, cancelled: false, cacheRead: 0, startedAt: 0 });
const aside = (t: AsideTurn): Aside => ({ id: t.seq, quote: null, draft: false, turns: [t] }) as unknown as Aside;

beforeEach(() => {
  app.activeSessionId = "chat-open";
  app.asides = [];
  asideStash.clear();
  app.subagents = [];
});

describe("an aside's subagents (item 1195)", () => {
  it("are rows of the open chat's Running tasks, updated in place", () => {
    const t = turn(11);
    app.asides = [aside(t)];
    asideSubagentEvent(11, status());
    expect(rowsOf(app.subagents, "chat-open").map((r) => r.description)).toEqual(["Find the file"]);
    asideSubagentEvent(11, status({ status: "completed", tokens: 900 }));
    expect(app.subagents).toHaveLength(1);
    expect(app.subagents[0].status).toBe("completed");
  });

  it("belong to a stashed chat when the aside's chat is not the open one", () => {
    const t = turn(12);
    asideStash.set("chat-left", [aside(t)]);
    expect(findAsideChat(12)).toBe("chat-left");
    asideSubagentEvent(12, status({ tool_use_id: "toolu_B" }));
    expect(rowsOf(app.subagents, "chat-left")).toHaveLength(1);
    expect(rowsOf(app.subagents, "chat-open")).toHaveLength(0);
  });

  it("a child's call lands on its row and under the aside's spawning call", () => {
    const t = turn(13);
    app.asides = [aside(t)];
    asideTurnEvent(t, { type: "tool_call", id: "toolu_A", name: "Agent", input: { prompt: "Find the file." } });
    asideSubagentEvent(13, status());
    const child: TurnEvent = { type: "subagent", parent_tool_use_id: "toolu_A", event: { type: "tool_call", id: "c1", name: "Read", input: { file_path: "/w/a" } } };
    asideTurnEvent(t, child);
    asideSubagentEvent(13, child);
    expect(app.subagents[0].segments.map((s) => s.kind)).toEqual(["tool"]);
    const call = t.segments!.find((s) => s.kind === "tool") as { call: { children?: { kind: string }[] } };
    expect(call.call.children?.map((s) => s.kind)).toEqual(["tool"]);
    // The aside's own segments gain no stray top-level row for the child.
    expect(t.segments!.filter((s) => s.kind === "tool")).toHaveLength(1);
  });
});
