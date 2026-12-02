// Item 1077: a helper rebuilt from the log gets real figures — the CLI's `subagent_tokens:` footer, the agent id
// for its transcript, a floor from its recorded calls — and a continued helper's runs are kept apart.
import { describe, expect, it } from "vitest";
import type { SubagentRow } from "./state.svelte";
import type { SessionEvent } from "./types";
import { agentIdOf, applyHelperFigures, closeRun, figuresOf, rowsFromLog, runsLine } from "./subagentRows";

const LAUNCHED =
  "Async agent launched successfully.\nagentId: a626208c84e034ef2 (internal ID - do not mention to user. Use SendMessage with to: 'a626208c84e034ef2')\nThe agent is working in the background.";

function events(result: string, story: string | null): SessionEvent[] {
  const ev: SessionEvent[] = [
    { event: "user_message", text: "go", at: "2026-12-01T22:57:00Z" } as unknown as SessionEvent,
    {
      event: "assistant_message",
      model: "m",
      stop_reason: null,
      usage: { input_tokens: 0, output_tokens: 0 },
      at: "2026-12-01T22:57:51Z",
      blocks: [{ type: "tool_use", id: "toolu_g7", name: "Agent", input: { description: "Research value-relevant context", subagent_type: "general-purpose", prompt: "p", model: "opus" } }],
    } as unknown as SessionEvent,
    { event: "tool_result", tool_use_id: "toolu_g7", name: "Agent", content: result, is_error: false, at: "2026-12-01T22:57:51Z" } as unknown as SessionEvent,
  ];
  if (story) {
    ev.push({
      event: "assistant_message",
      model: "m",
      stop_reason: null,
      usage: { input_tokens: 0, output_tokens: 0 },
      at: "2026-12-01T23:02:00Z",
      blocks: [{ type: "text", text: `<subagent parent="toolu_g7">\n${story}\n</subagent>` }],
    } as unknown as SessionEvent);
  }
  return ev;
}

describe("1077: figures a rebuilt row can read", () => {
  it("reads the CLI's footer under its new name and its old", () => {
    expect(figuresOf("…\n<usage>subagent_tokens: 17882\ntool_uses: 2\nduration_ms: 11808</usage>")).toEqual({ tokens: 17882, tool_uses: 2, duration_ms: 11808 });
    expect(figuresOf("<usage>total_tokens: 31000\ntool_uses: 6\nduration_ms: 9000</usage>").tokens).toBe(31000);
  });
  it("takes the agent id from the result", () => {
    expect(agentIdOf(LAUNCHED)).toBe("a626208c84e034ef2");
    expect(agentIdOf("no id here")).toBe("");
  });
  it("a background helper's row: its id, and its recorded calls as a floor (the hand-back not counted)", () => {
    const [r] = rowsFromLog(events(LAUNCHED, "▸ Read /a\n  ↳ ok\n▸ Bash ls\n  ↳ x\n▸ SubagentHandback done"), "c1");
    expect(r.task_id).toBe("a626208c84e034ef2");
    expect(r.status).toBe("completed");
    expect(r.tool_uses).toBe(2);
    expect(r.restored).toBe(true);
  });
});

function row(over: Partial<SubagentRow> = {}): SubagentRow {
  return {
    tool_use_id: "toolu_g7",
    task_id: "a6",
    subagent_type: "general-purpose",
    description: "d",
    prompt: "p",
    status: "completed",
    background: true,
    tokens: 0,
    tool_uses: 0,
    duration_ms: 0,
    usage: { input_tokens: 0, output_tokens: 0 },
    rounds: 0,
    session: "c1",
    turn: 1,
    startedAt: 0,
    updatedAt: 0,
    segments: [],
    restored: true,
    ...over,
  };
}

describe("1077: a continued helper's runs", () => {
  it("his row from the transcript: size now 87k, calls and time over both runs, each run kept", () => {
    const r = row();
    applyHelperFigures(r, {
      runs: [
        { tokens: 79551, tool_uses: 21, duration_ms: 246000 },
        { tokens: 87078, tool_uses: 1, duration_ms: 109000 },
      ],
      tokens: 87078,
      tool_uses: 22,
      duration_ms: 355000,
      model: "claude-opus-5-5",
    });
    expect([r.tokens, r.tool_uses, r.duration_ms, r.runs?.length, r.fromTranscript]).toEqual([87078, 22, 355000, 2, true]);
    expect(runsLine(r.runs ?? [], (ms) => `${ms / 1000}s`)).toBe("Run 1: 80k at its end · 21 calls · 246s\nRun 2: 87k at its end · 1 call · 109s");
  });
  it("a live row's run ends: the run's own calls and time are what grew; a restarted count is the run's own", () => {
    const r: Pick<SubagentRow, "tokens" | "tool_uses" | "duration_ms" | "runs"> = { tokens: 79000, tool_uses: 21, duration_ms: 246000 };
    closeRun(r);
    Object.assign(r, { tokens: 87000, tool_uses: 22, duration_ms: 355000 });
    closeRun(r);
    expect(r.runs).toEqual([
      { tokens: 79000, tool_uses: 21, duration_ms: 246000 },
      { tokens: 87000, tool_uses: 1, duration_ms: 109000 },
    ]);
    Object.assign(r, { tokens: 90000, tool_uses: 3, duration_ms: 40000 });
    closeRun(r);
    expect(r.runs?.[2]).toEqual({ tokens: 90000, tool_uses: 3, duration_ms: 40000 });
  });
});
