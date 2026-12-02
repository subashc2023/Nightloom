/**
 * Item 1077: a chat's helpers rebuilt from the log get their figures from their own transcripts. A background
 * helper's `Agent` result says only "launched", and the figures it reported later were never logged, so a chat
 * reopened after a relaunch drew `0s · – · 0` (his screenshot, 2026-12-01). The backend reads
 * `<session>/subagents/agent-<id>.jsonl` under any of the chat's CLI sessions (`helper_figures.rs`): each run's
 * size at its end, calls and time.
 */
import * as api from "./api";
import { app, chatAgentSessions } from "./state.svelte";
import { applyHelperFigures } from "./subagentRows";
import type { SessionEvent } from "./types";

/** Fill `session`'s rebuilt rows from their transcripts; rows the window ran itself keep their live figures. */
export async function fillHelperFigures(session: string, events: SessionEvent[]): Promise<void> {
  const want = app.subagents.filter((r) => r.session === session && r.restored && !r.fromTranscript && r.task_id);
  if (want.length === 0) return;
  const sessions = chatAgentSessions(events);
  if (sessions.length === 0) return;
  let got: Record<string, import("./subagentRows").HelperFigures>;
  try {
    got = await api.helperFigures(
      sessions,
      want.map((r) => r.task_id),
    );
  } catch {
    return; // An older backend, or no transcript: the row keeps what the log had.
  }
  for (const r of app.subagents) {
    if (r.session !== session || !r.restored) continue;
    const f = got[r.task_id];
    if (f) applyHelperFigures(r, f);
  }
}
