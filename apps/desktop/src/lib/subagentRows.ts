/**
 * The Running-tasks rows across chats (nightshift backlog 160, 2026-09-25).
 *
 * ~~One chat's rows, cleared on every chat switch~~ — until 160 the rows
 * (`app.subagents`) were the open chat's alone and were emptied whenever a
 * chat was opened, the same one included, and the top bar's chip read only
 * the current send's (`turnSeq`), so a finished agent left the chip at the
 * next send or the next open and left the panel with it. He saw the chip
 * "for a little bit, but then … it's gone". Now there is still **one store**
 * (backlog 160's Not-to-do), keyed by session and the spawning call's id:
 *
 * - every row names its chat (`session`), so opening another chat hides a
 *   row instead of dropping it, and a subagent tab of another chat still
 *   draws;
 * - the chip reads the open chat's **latest turn that had agents**, so it
 *   stays — `1 agent · done · 31k` — until a later turn spawns more;
 * - a chat opened from disk gets its rows back from the log's recorded
 *   `Agent` calls and `<subagent>` blocks (`rowsFromLog`), merged under any
 *   row the window still holds, which has the live figures.
 *
 * Pure: the state module holds the rows and calls these.
 */
import type { Segment, SubagentRow } from "./state.svelte";
import type { SessionEvent, Usage } from "./types";
import type { TabContent } from "./tabs";
import { parseSubagentBlock } from "./subagent";
import { fmtTokens } from "./tokens";
import { errorWeight } from "./errorWeight";

/** The call names that spawn a subagent: the CLI's `Agent` (`Task` in
 *  older builds). */
export function isAgentCall(name: string): boolean {
  return name === "Agent" || name === "Task";
}

/** What an `Agent` call's input says about the task. */
function taskOf(input: unknown): { description: string; subagent_type: string; prompt: string; model?: string } {
  const i = (input ?? {}) as Record<string, unknown>;
  const s = (k: string) => (typeof i[k] === "string" ? (i[k] as string) : "");
  const model = s("model");
  return {
    description: s("description"),
    subagent_type: s("subagent_type"),
    prompt: s("prompt"),
    ...(model ? { model } : {}),
  };
}

/** The tab an `Agent` call's row opens (backlog 160): the subagent's
 *  transcript, the same descriptor the panel's *View transcript* makes. */
export function agentCallContent(
  session: string,
  call: { id: string; input: unknown },
): Extract<TabContent, { kind: "subagent" }> {
  const t = taskOf(call.input);
  return { kind: "subagent", session, toolUseId: call.id, name: t.description || t.subagent_type || "subagent" };
}

/** `claude-haiku-4-5-20251001` → `haiku 4.5`; an alias (`sonnet`) as it is. */
export function shortModel(m: string | undefined): string {
  if (!m) return "";
  const x = /^claude-([a-z]+)-(\d+)-(\d+)/.exec(m);
  return x ? `${x[1]} ${x[2]}.${x[3]}` : m;
}

/** A row's state in a word, as the panel says it. */
export function stateWord(r: SubagentRow): string {
  if (r.status === "running") return "running";
  if (r.status === "completed") return "done";
  return r.status;
}

/** The Agent call's row in the transcript, once the panel knows its
 *  subagent (backlog 160): `sonnet · done · 31k · 6 calls`. */
export function agentRowLine(r: SubagentRow): string {
  const parts = [shortModel(r.model), stateWord(r)];
  if (r.tokens > 0) parts.push(fmtTokens(r.tokens));
  if (r.tool_uses > 0) parts.push(`${r.tool_uses} call${r.tool_uses === 1 ? "" : "s"}`);
  return parts.filter(Boolean).join(" · ");
}

/** A chat's rows, oldest first. */
export function rowsOf(rows: SubagentRow[], session: string | null): SubagentRow[] {
  return rows.filter((r) => r.session === session);
}

/**
 * The chip's rows (backlog 160): the chat's latest turn that spawned any,
 * with how many still run and the CLI's tokens summed. Stays after the
 * agents finish and after later turns that spawn none.
 */
export function latestAgents(
  rows: SubagentRow[],
  session: string | null,
): { rows: SubagentRow[]; running: number; tokens: number } {
  const mine = rowsOf(rows, session);
  if (mine.length === 0) return { rows: [], running: 0, tokens: 0 };
  const turn = Math.max(...mine.map((r) => r.turn));
  // One source with the Running-tasks page (backlog 331): the latest
  // send's rows plus every row still running from an earlier send — the
  // page's Running and "Finished, latest send" groups — so the chip's
  // running count is the page's. It read "1 agent · done" over a page
  // that said 10 running.
  const latest = mine.filter((r) => r.turn === turn || r.status === "running");
  return {
    rows: latest,
    running: latest.filter((r) => r.status === "running").length,
    tokens: latest.reduce((n, r) => n + r.tokens, 0),
  };
}

/** The word a row gets when its turn's process ended under it (backlog
 *  331) — the CLI stops what is still running when it exits. */
export const ENDED_WITH_TURN = "stopped";

/**
 * Close a chat's rows still `running` when its turn has ended (backlog
 * 331): the process that hosted them is gone, so nothing will ever report
 * them finished, and they sat "running 23m" with no tokens. Returns how
 * many it closed.
 */
export function closeRunningRows(rows: SubagentRow[], session: string | null, now = Date.now()): number {
  let n = 0;
  for (const r of rows) {
    if (r.session !== session || r.status !== "running") continue;
    r.status = ENDED_WITH_TURN;
    r.updatedAt = now;
    n += 1;
  }
  return n;
}

/**
 * The `turn` a row rebuilt from the log carries: its send's place in the
 * log, far below any live `turnSeq` (which counts up from 0 in this
 * window), so the log's turns order among themselves and every live turn
 * is later than all of them.
 */
export const LOG_TURN_BASE = -1_000_000;

/** The figures the CLI appends to an `Agent` result, when it did. Item 1077: ~~`total_tokens:`~~ — the CLI says
 *  `subagent_tokens:` since 2.1.33x (measured 2026-12-02); either is read. */
export function figuresOf(result: string): { tokens: number; tool_uses: number; duration_ms: number } {
  const n = (re: RegExp) => {
    const m = re.exec(result);
    return m ? Number(m[1]) : 0;
  };
  return {
    tokens: n(/(?:total_tokens|subagent_tokens):\s*(\d+)/),
    tool_uses: n(/tool_uses:\s*(\d+)/),
    duration_ms: n(/duration_ms:\s*(\d+)/),
  };
}

const NO_USAGE: Usage = { input_tokens: 0, output_tokens: 0 };

/** Item 1077: the helper's agent id an `Agent` result names (`agentId: a6262…`), what its transcript and
 *  SendMessage are keyed by; "" when it names none. */
export function agentIdOf(result: string): string {
  return /agentId:\s*([A-Za-z0-9_-]+)/.exec(result)?.[1] ?? "";
}

/** Item 1077: the calls a recorded narrative shows (`▸` lines), the hand-back not counted — a floor for a row
 *  whose figures were never recorded, until its transcript is read. */
function narrativeCalls(body: string): number {
  return body.split("\n").filter((l) => l.startsWith("▸ ") && !l.startsWith("▸ SubagentHandback")).length;
}

/** One run of a helper (item 1077): the first, then one per time a message woke it after it finished. */
export interface HelperRun {
  /** Its size at the run's end: the last request's whole context. */
  tokens: number;
  tool_uses: number;
  duration_ms: number;
}

/** A helper's figures read from its transcript (`helper_figures` in Rust). */
export interface HelperFigures {
  runs: HelperRun[];
  tokens: number;
  tool_uses: number;
  duration_ms: number;
  model?: string | null;
}

/** Item 1077: a row's figures from its transcript — size now, calls and time over every run, each run kept. */
export function applyHelperFigures(r: SubagentRow, f: HelperFigures): void {
  if (f.runs.length === 0) return;
  r.tokens = f.tokens;
  r.tool_uses = f.tool_uses;
  r.duration_ms = f.duration_ms;
  r.runs = f.runs.map(({ tokens, tool_uses, duration_ms }) => ({ tokens, tool_uses, duration_ms }));
  r.fromTranscript = true;
  if (!r.model && f.model) r.model = f.model;
}

/**
 * Item 1077, a live row: a run ended (running → done). The CLI's figures count over the helper's runs while one
 * process hosts it, so the run's own calls and time are what grew since the runs before; a figure below that sum
 * (the CLI restarted and counts afresh) is the run's own. Its size is the CLI's figure as it stands.
 */
export function closeRun(r: Pick<SubagentRow, "tokens" | "tool_uses" | "duration_ms" | "runs">): void {
  const before = r.runs ?? [];
  const sum = (k: "tool_uses" | "duration_ms") => before.reduce((n, x) => n + x[k], 0);
  const own = (k: "tool_uses" | "duration_ms") => (r[k] >= sum(k) ? r[k] - sum(k) : r[k]);
  r.runs = [...before, { tokens: r.tokens, tool_uses: own("tool_uses"), duration_ms: own("duration_ms") }];
}

/** Item 1077: the hover of a helper's runs, numbers first. */
export function runsLine(runs: readonly HelperRun[], fmt: (ms: number) => string): string {
  return runs
    .map((x, i) => `Run ${i + 1}: ${fmtTokens(x.tokens)} at its end · ${x.tool_uses} call${x.tool_uses === 1 ? "" : "s"} · ${fmt(x.duration_ms)}`)
    .join("\n");
}

/**
 * A chat's subagents as its log records them (backlog 160, the 152
 * report's "left"): one row per `Agent` call, its task from the call's
 * input, its state from the call's result, its figures from what the CLI
 * appended to the result when it did (else 0 — a floor, not a claim), and
 * its transcript the recorder's narrative (`<subagent>` block) as one text
 * segment, as the transcript draws it. Marked `restored`.
 */
export function rowsFromLog(events: SessionEvent[], session: string): SubagentRow[] {
  const results = new Map<string, { content: string; is_error: boolean }>();
  const narratives = new Map<string, string>();
  for (const e of events) {
    if (e.event === "tool_result") results.set(e.tool_use_id, { content: e.content, is_error: e.is_error ?? false });
    if (e.event === "assistant_message") {
      for (const b of e.blocks) {
        if (b.type !== "text") continue;
        const sub = parseSubagentBlock(b.text);
        if (sub) narratives.set(sub.parent, sub.body);
      }
    }
  }
  const out: SubagentRow[] = [];
  let sends = 0;
  for (const e of events) {
    if (e.event === "user_message") sends += 1;
    if (e.event !== "assistant_message") continue;
    const at = Date.parse(e.at) || 0;
    for (const b of e.blocks) {
      if (b.type !== "tool_use" || !isAgentCall(b.name)) continue;
      if (out.some((r) => r.tool_use_id === b.id)) continue;
      const task = taskOf(b.input);
      const result = results.get(b.id);
      const story = narratives.get(b.id);
      const launched = !!result && /launched/i.test(result.content) && !story;
      // Item 700: an Agent call the harness did not run ("not run, redo it")
      // is not a failed agent.
      const weight = errorWeight(result);
      const status = !result ? "no result" : weight === "soft" ? "not run" : weight === "hard" ? "failed" : launched ? "launched" : "completed";
      const figures = result ? figuresOf(result.content) : { tokens: 0, tool_uses: 0, duration_ms: 0 };
      // Item 1077: a background helper's result carries no figures; its recorded calls are a floor until the
      // transcript is read (`helperFigures.svelte.ts`).
      if (figures.tool_uses === 0 && story) figures.tool_uses = narrativeCalls(story);
      const segments: Segment[] = story ? [{ kind: "text", text: story }] : [];
      out.push({
        tool_use_id: b.id,
        // Item 1077: the agent id, so its transcript (and a SendMessage to it) can find it.
        task_id: result ? agentIdOf(result.content) : "",
        ...task,
        status,
        background: launched,
        ...figures,
        usage: NO_USAGE,
        rounds: 0,
        session,
        turn: LOG_TURN_BASE + sends,
        startedAt: at,
        updatedAt: at,
        segments,
        restored: true,
      });
    }
  }
  return out;
}

/** The rows with a chat's log rows added: a row the window holds wins —
 *  it has the live figures — and a log row joins only when none does. */
export function mergeRows(rows: SubagentRow[], fromLog: SubagentRow[]): SubagentRow[] {
  const have = new Set(rows.map((r) => r.tool_use_id));
  const add = fromLog.filter((r) => !have.has(r.tool_use_id));
  return add.length === 0 ? rows : [...rows, ...add];
}

/** A New chat's rows, made before its id was known, given the id its
 *  first turn made. */
export function adoptPending(rows: SubagentRow[], session: string): void {
  for (const r of rows) if (r.session === null) r.session = session;
}
