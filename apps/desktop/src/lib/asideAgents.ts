/**
 * Item 1297 (#11, his rule "every main-chat surface exists in asides too"): the top bar's agents chip over an aside —
 * the aside's own subagents, as the chat's chip shows the chat's (backlog 152 / 160): its newest exchange that spawned
 * any, plus every one still running, with the CLI's tokens summed.
 *
 * An aside's subagent rows live in the window's Running-tasks rows under its chat (item 1195, `asideSubagentEvent`),
 * mixed with the chat's own; an aside's are told apart by the call that spawned them — a tool call in one of its
 * exchanges. Pure: the rows and the turns are passed in.
 */
import type { Segment, SubagentRow } from "./state.svelte";
import type { TodoItem } from "./types";

/** Every tool call id in `segs`, its subagents' calls too. */
function callIds(segs: readonly Segment[] | undefined, out: Set<string>): Set<string> {
  for (const s of segs ?? []) {
    if (s.kind !== "tool") continue;
    out.add(s.call.id);
    if (s.call.children?.length) callIds(s.call.children, out);
  }
  return out;
}

export function asideAgents(
  turns: readonly { segments?: Segment[] }[],
  rows: readonly SubagentRow[],
): { rows: SubagentRow[]; running: number; tokens: number } {
  let latest: SubagentRow[] = [];
  const running: SubagentRow[] = [];
  for (const t of turns) {
    const ids = callIds(t.segments, new Set());
    if (ids.size === 0) continue;
    const mine = rows.filter((r) => ids.has(r.tool_use_id));
    if (mine.length > 0) latest = mine;
    for (const r of mine) if (r.status === "running") running.push(r);
  }
  const shown = [...latest, ...running.filter((r) => !latest.includes(r))];
  return {
    rows: shown,
    running: shown.filter((r) => r.status === "running").length,
    tokens: shown.reduce((n, r) => n + r.tokens, 0),
  };
}

/**
 * Item 1297 (#12): the aside's own to-do list, for the rail's Tasks — the newest list its answers wrote with Claude
 * Code's `TodoWrite` (a pinned aside runs its own session, so its list is its own, never the chat's). Empty when it
 * wrote none.
 */
export function asideTodos(turns: readonly { segments?: Segment[] }[]): TodoItem[] {
  for (let i = turns.length - 1; i >= 0; i--) {
    const segs = turns[i].segments ?? [];
    for (let k = segs.length - 1; k >= 0; k--) {
      const s = segs[k];
      if (s.kind !== "tool" || s.call.name !== "TodoWrite") continue;
      const todos = (s.call.input as { todos?: unknown } | null)?.todos;
      if (!Array.isArray(todos)) continue;
      return todos.flatMap((t): TodoItem[] => {
        const o = t as { content?: unknown; status?: unknown };
        if (typeof o?.content !== "string") return [];
        const status = o.status === "completed" || o.status === "in_progress" ? o.status : "pending";
        return [{ content: o.content, status }];
      });
    }
  }
  return [];
}
