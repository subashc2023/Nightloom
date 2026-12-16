/**
 * Item 1316 (1): a read of the chat's log that lands while a turn runs (a reconnect, Away's `synced` refresh, switching
 * back to the chat) holds what the running turn has recorded so far — the rounds it finished and his messages it took
 * mid-reply (the recorder writes each as it comes, `agent/record.rs`). The live reply draws the same things from the
 * stream, so without this the phone drew them twice: his mid-turn message as a row of the log *and* as the joined
 * bubble in the live reply (and the finished rounds' text twice). The live reply is the one drawn; the log's copies of
 * what it already draws are left out until the turn's end read takes over (item 1184's hand-over is unchanged).
 *
 * Two rules, each only as far as it is known to be safe:
 * - **His joined messages:** the newest log copies of a joined message's words, as many as the live reply has joined
 *   with them — counted past the base (the log when the live fold started) when the base is this chat's, else only
 *   copies logged within `JOIN_WINDOW_MS` before the turn took it (an older identical message stays).
 * - **The turn's finished rounds:** only when the fold saw the turn from its start (`whole`: the phone's own send, or a
 *   first event that is Claude Code's `agent_init`) and the base is this chat's, the log's entries that move the
 *   conversation on past the base's count. A fold with a gap (a reconnect, a `lagged` stream) or one that started
 *   mid-turn leaves the log whole — a double, never a hole (no mechanic may hide his work, practices §7).
 * A compaction mid-turn rewrites the log: nothing is left out then.
 */
import { movesOn } from "../lib/turnEndView";

/** The chat's log when the live fold started. */
export interface LiveBase {
  chat: string;
  /** Entries that move the conversation on (`movesOn`). */
  moves: number;
  /** His messages by their words (normalised). */
  users: Record<string, number>;
}

/** A message the live turn took, and when the phone heard it (ms). */
export interface JoinedSeen {
  text: string;
  atMs: number;
}

/** How long before the turn took it a log copy of a joined message may be (clocks of two machines, and the read). */
export const JOIN_WINDOW_MS = 120_000;

type Ev = { event: string; text?: unknown; at?: unknown };

const norm = (t: string) => t.replace(/\s+/g, " ").trim();

export function liveBaseOf(chat: string, events: readonly Ev[]): LiveBase {
  let moves = 0;
  const users: Record<string, number> = {};
  for (const e of events) {
    if (e.event === "user_message" && typeof e.text === "string") {
      const t = norm(e.text);
      users[t] = (users[t] ?? 0) + 1;
    } else if (movesOn(e.event)) moves++;
  }
  return { chat, moves, users };
}

/** The indexes of `events` the live reply already draws (see the module's rules); empty when none. */
export function drawnLive(
  events: readonly Ev[],
  o: { chat: string | null; base: LiveBase | null; joined: readonly JoinedSeen[]; whole: boolean; compacted: boolean },
): Set<number> {
  const drop = new Set<number>();
  if (o.compacted || o.chat === null) return drop;
  const base = o.base && o.base.chat === o.chat ? o.base : null;
  if (base && o.whole) {
    let n = 0;
    events.forEach((e, i) => {
      if (movesOn(e.event) && ++n > base.moves) drop.add(i);
    });
  }
  const byText = new Map<string, { n: number; first: number }>();
  for (const j of o.joined) {
    const t = norm(j.text);
    const g = byText.get(t);
    byText.set(t, g ? { n: g.n + 1, first: Math.min(g.first, j.atMs) } : { n: 1, first: j.atMs });
  }
  for (const [t, g] of byText) {
    const at: number[] = [];
    events.forEach((e, i) => {
      if (e.event === "user_message" && typeof e.text === "string" && norm(e.text) === t) at.push(i);
    });
    let since: number;
    if (base) since = at.length - (base.users[t] ?? 0);
    else
      since = at.filter((i) => {
        const ms = typeof events[i]!.at === "string" ? Date.parse(events[i]!.at as string) : NaN;
        return Number.isFinite(ms) && ms >= g.first - JOIN_WINDOW_MS;
      }).length;
    const hide = Math.min(g.n, Math.max(0, since));
    for (const i of at.slice(at.length - hide)) drop.add(i);
  }
  return drop;
}
