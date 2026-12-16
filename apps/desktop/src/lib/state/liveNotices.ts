/**
 * Item 1297a (2026-12-15): the live reply's own lines that are not the
 * model's words — the CLI retrying, helpers still running at the reply's
 * end, a message passed on to a helper, Nightloom waking the main agent,
 * the tool round limit, the model's own compaction, a helper starting a
 * helper — written into a reply's segments by one function, so the chat's
 * live turn (`applyTurnEventTo`) and an aside's (`asideTurnEvent`) draw the
 * same lines. Before, only the chat had them (the 1297 audit, #4-#6), and
 * the aside dropped every one of them in Rust as well (`aside_drawn`).
 *
 * Segments only: toasts, the chat's own clocks and anything about which
 * chat is on screen stay with the caller.
 */
import type { TurnEvent } from "../types";
import { type Segment, app, closeThinking } from "../state.svelte";
import { applyRetry, clearRetry } from "../retryLine";
import { matchTasks, type StillRunningSegment } from "../stillRunning";
import { wakeNotice } from "../capWake";
import { recordRelay } from "../relay.svelte";
import { rowsOf } from "../subagentRows";
import { subagentRow, subagentRunning } from "./segments.svelte";

/** The notice the model's own compaction leaves in the live reply. */
export const COMPACTED_NOTICE = "context compacted — earlier turns replaced by a summary";

/** Whose reply it is: the chat whose helpers it reads, and the turn key
 *  Stop on the still-running line stops by — absent, the line has no Stop
 *  (an aside's: `stop_subagents` would tell the open chat's session). */
export interface NoticeHost {
  chat: string | null;
  turn?: string;
}

/** The event types this file draws — the aside's forwarding test reads it. */
export const LIVE_NOTICE_TYPES = ["retry", "still_running", "woke", "budget_wake", "round_limit", "relayed", "compacted"] as const;

/** The reply's first word or call clears the retry line (items 440 + 441). */
export function contentArrived(segments: Segment[], ev: TurnEvent): void {
  switch (ev.type) {
    case "text_delta":
    case "text_boundary":
    case "thinking_delta":
    case "redacted_thinking":
    case "tool_call":
    case "tool_result":
    case "tool_denied":
      clearRetry(segments);
  }
}

/**
 * One of `LIVE_NOTICE_TYPES` into the reply's segments; the segment it
 * pushed or updated, or null when the event is not one of them.
 */
export function applyLiveNotice(segments: Segment[], ev: TurnEvent, host: NoticeHost): Segment | null {
  switch (ev.type) {
    case "retry": {
      // The CLI retrying (items 440 + 441): one line, updated in place —
      // never a toast; a Stop's line is left saying "stopping".
      if (!segments.some((g) => g.kind === "retry")) closeThinking(segments);
      applyRetry(segments, ev);
      return segments.find((g) => g.kind === "retry") ?? null;
    }
    case "still_running": {
      // The main reply ended with its subagents still running (backlog
      // 329): the turn waits for them — the CLI wakes the main agent as
      // each ends — unless he stops them.
      // ~~A notice worded as a question, Stop on a toast~~ — backlog 357:
      // a status line of its own, Stop on it, each name opening the
      // Running-tasks panel on its row, turning to done or stopped as the
      // rows end (`StillRunningLine.svelte`).
      const seg: StillRunningSegment = {
        kind: "still_running",
        tasks: [...ev.tasks],
        ids: matchTasks(ev.tasks, rowsOf(app.subagents, host.chat)),
        ...(host.turn ? { turn: host.turn } : {}),
      };
      closeThinking(segments);
      segments.push(seg);
      return seg;
    }
    case "woke": {
      // A subagent's end the main agent was never told of (backlog 406):
      // Nightloom wrote it a line of its own, and the reply says so in
      // place — Nightloom's words, not his, so a notice and not a message.
      const names = ev.agents.map((a) => `“${a}”`).join(", ");
      return pushNotice(segments, `${names} finished but its report never reached the main agent — Nightloom told it to continue`);
    }
    case "budget_wake":
      // Nightloom woke the main agent for the message's usage cap (item
      // 538): its words, not his — a notice, as for `woke`.
      return pushNotice(segments, wakeNotice(ev.kind, ev.pct, ev.cap, ev.window));
    case "round_limit":
      return pushNotice(segments, `tool round limit reached (${ev.rounds} rounds)`);
    case "compacted":
      // The Compaction event itself arrives with the post-turn transcript
      // re-sync and renders there; this only makes the moment visible.
      return pushNotice(segments, COMPACTED_NOTICE);
    case "relayed": {
      // The main model passed his words on to a running subagent (backlog
      // 339): the agent's box shows it, and the reply says so in place.
      const row = ev.agent_id ? app.subagents.find((r) => r.task_id === ev.agent_id) : undefined;
      if (row && ev.agent_id)
        recordRelay(ev.agent_id, { text: ev.text, at: Date.now(), ok: ev.ok, detail: ev.detail, segAt: row.segments.length });
      const first = ev.text.split("\n")[0] ?? "";
      const what = `“${first.length > 100 ? first.slice(0, 99) + "…" : first}”`;
      return pushNotice(
        segments,
        ev.ok
          ? `passed on to the subagent ${row ? `“${row.description}”` : ev.to}: ${what} — it reaches it at its next step`
          : `could not pass it on to ${ev.to}: ${ev.detail.slice(0, 160)}`,
      );
    }
    default:
      return null;
  }
}

/**
 * A subagent starting one of its own (backlog 329): said in the main reply
 * — who, its task, how many run — as the main agent is told. Called with a
 * `subagent` event before it is nested; nothing for any other.
 */
export function subagentSpawnNotice(segments: Segment[], ev: TurnEvent, chat: string | null): void {
  if (ev.type !== "subagent") return;
  if (!(ev.event.type === "tool_call" && (ev.event.name === "Agent" || ev.event.name === "Task"))) return;
  const who = subagentRow(ev.parent_tool_use_id)?.description ?? "a subagent";
  const input = ev.event.input as { description?: unknown; prompt?: unknown } | null;
  const task = typeof input?.description === "string" ? input.description : typeof input?.prompt === "string" ? input.prompt.split("\n")[0] : "";
  const running = rowsOf(app.subagents, chat).filter((r) => subagentRunning(r)).length;
  pushNotice(segments, `subagent “${who}” started a subagent of its own${task ? `: “${task}”` : ""} — ${running + 1} running · the main agent is told`);
}

function pushNotice(segments: Segment[], text: string): Segment {
  closeThinking(segments);
  const seg: Segment = { kind: "notice", text };
  segments.push(seg);
  return seg;
}
