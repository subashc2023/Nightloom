/**
 * A turn paused by the plan's usage limit (nightshift backlog 164, pass 1,
 * 2026-09-18). Six subagent scans were running when the five-hour window
 * ran out: the CLI answered every request with a synthetic message
 * ("You've hit your session limit · resets 11:50pm"), the turn ended with
 * `stop_reason: error`, and on "continue" the parent relaunched the child
 * that had died and paid its whole search again. So: the backend reads
 * the limit off the stream (`agent::LimitHit` — the reset time, the
 * window, the sentence, the spawning calls of the children that died) and
 * the transcript marks the turn *paused by the usage limit · resumes at
 * HH:MM* with one Resume. Resume before the reset schedules the continue
 * for the reset (never into a window that is still exhausted — a 429
 * loop); after it, the continue goes at once. What it sends names the
 * children that died, so the parent continues them rather than starting
 * over (the engine note carries the same rule).
 *
 * Pure over its inputs, so the suite pins the message and the timing.
 */
import type { AgentTurnResult, StoppedAgent } from "./types";
import { clockText } from "./schedule";

export interface LimitPause {
  /** The chat the turn ran in; null for the pending chat. */
  session: string | null;
  /** When the window opens again, ms since the epoch; null when the CLI
   *  did not say. */
  resetsAtMs: number | null;
  /** `five_hour`, `seven_day`, when known. */
  window: string | null;
  /** The CLI's own sentence. */
  text: string;
  /** The `tool_use_id`s of the subagents that died on it. */
  subagents: string[];
  /** Every child that had not returned, with its agent id (backlog 164,
   *  pass 2): what Resume names. */
  agents: StoppedAgent[];
  /** When the turn ended. */
  hitAtMs: number;
  /** Item 1363: a continue-later card whose time a later reply moved — the time it said before (ms). Absent: never
   *  moved (a reply repeating the same ask keeps the first time, `chatResume.ts` `keepAskedTime`). */
  movedFromMs?: number | null;
}

/** Margin after the reset before a scheduled resume goes: the clocks
 *  are two, and a resume one second early is the loop this guards. */
export const RESUME_MARGIN_MS = 30_000;

/** The pause a turn's result describes, or null when it ended otherwise. */
export function limitPauseFrom(
  res: Pick<AgentTurnResult, "limit">,
  session: string | null,
  nowMs: number = Date.now(),
): LimitPause | null {
  const l = res.limit;
  if (!l) return null;
  return {
    session,
    resetsAtMs: l.resets_at == null ? null : l.resets_at * 1000,
    window: l.window ?? null,
    text: l.text,
    subagents: l.subagents ?? [],
    agents: stoppedOf(l),
    hitAtMs: nowMs,
  };
}

/** `2:05 PM` (or `Nov 12 2:05 PM` on another day) in the local zone, 12-hour
 *  whatever the locale (item 611b; was the locale's `02:05 PM` / `14:05`), or
 *  "later" when the CLI gave no time. */
export function resetLabel(p: Pick<LimitPause, "resetsAtMs">, nowMs: number = Date.now()): string {
  if (p.resetsAtMs == null) return "later";
  const d = new Date(p.resetsAtMs);
  const hm = clockText(p.resetsAtMs);
  return d.toDateString() === new Date(nowMs).toDateString()
    ? hm
    : `${d.toLocaleDateString([], { month: "short", day: "numeric" })} ${hm}`;
}

/** How long a resume asked for now must wait: zero once the window has
 *  reset (plus the margin), the whole wait before. No reset known: zero —
 *  his click is the consent, and the CLI will say again if it is early. */
export function resumeDelayMs(p: Pick<LimitPause, "resetsAtMs">, nowMs: number = Date.now()): number {
  if (p.resetsAtMs == null) return 0;
  return Math.max(0, p.resetsAtMs + RESUME_MARGIN_MS - nowMs);
}

/** The line the transcript's card shows. `then` (item 674's follow-up):
 *  what happens at the reset — the chat's turn `resumes`; an aside's
 *  question is `asked again`. */
export function pauseLabel(p: Pick<LimitPause, "resetsAtMs" | "window">, nowMs: number = Date.now(), then = "continues"): string {
  // The chat asked to be continued later (backlog 543b, `chatResume.ts`):
  // not a limit pause, the same card.
  if (p.window === "asked") {
    return resumeDelayMs(p, nowMs) === 0
      ? "asked to be continued · its time has come"
      : `asked to be continued · at ${resetLabel({ resetsAtMs: (p.resetsAtMs ?? nowMs) + RESUME_MARGIN_MS }, nowMs)}`;
  }
  const which = p.window === "seven_day" ? "weekly" : p.window === "five_hour" ? "5-hour" : "usage";
  const when = resetLabel(p, nowMs);
  return resumeDelayMs(p, nowMs) === 0 && p.resetsAtMs != null
    ? `paused by the ${which} limit · the window has reset`
    : `paused by the ${which} limit · ${then} at ${when}`;
}

/** The card's sentence under its chip (item 1294): the CLI's own words while the window is still exhausted; once it
 *  has reset, a short line of ours instead — the CLI's "resets 3:10am (America/Los_Angeles)" was still shown hours
 *  after that time had passed. A continue-later card ("asked") keeps its own text. */
export function limitSentence(p: Pick<LimitPause, "resetsAtMs" | "window" | "text">, nowMs: number = Date.now()): string {
  if (p.window === "asked" || p.resetsAtMs == null || resumeDelayMs(p, nowMs) > 0) return p.text;
  return `The window reset at ${resetLabel(p, nowMs)}.`;
}

/** `1:47:12` / `4:05` — the time left to the reset, for the card's countdown (item 1294); "" once it has reset or
 *  when the CLI gave no time. */
export function untilReset(p: Pick<LimitPause, "resetsAtMs">, nowMs: number = Date.now()): string {
  if (p.resetsAtMs == null) return "";
  const s = Math.max(0, Math.ceil((p.resetsAtMs - nowMs) / 1000));
  if (s === 0) return "";
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** The stopped children of a result; one from before pass 2 (no
 *  `agents`) is named by its spawning calls alone. */
function stoppedOf(l: { subagents?: string[]; agents?: StoppedAgent[] }): StoppedAgent[] {
  if (l.agents) return l.agents;
  return (l.subagents ?? []).map((id) => ({ tool_use_id: id, agent_id: "", description: "", status: "" }));
}

/** How the card and the message name one stopped child. */
export function stoppedName(a: StoppedAgent): string {
  const call = `spawned by \`${a.tool_use_id}\``;
  if (!a.agent_id) return `the one ${call}`;
  return a.description ? `\`${a.agent_id}\` (${a.description}; ${call})` : `\`${a.agent_id}\` (${call})`;
}

/**
 * What Resume sends — `serve.rs`'s `resume_message`, word for word: the
 * model is told the turn was cut by the limit and the window has opened,
 * and which subagents had not returned — by the agent id SendMessage
 * takes, with the description and the spawning call the transcript's
 * `<subagent parent="…">` blocks carry (pass 2, 2026-10-09: pass 1 named
 * the spawning call alone, which SendMessage does not take) — with the
 * rule: continue them, do not relaunch.
 */
export function resumeMessage(p: Pick<LimitPause, "subagents"> & { agents?: StoppedAgent[] }): string {
  const head =
    "The last turn was paused by the plan's usage limit and the window has now reset. Continue exactly where it stopped; everything before the limit stands.";
  const stopped = stoppedOf(p);
  if (stopped.length === 0) return head;
  const one = stopped.length === 1;
  return (
    `${head} ${one ? "One subagent" : `${stopped.length} subagents`} stopped on the limit before returning: ` +
    `${stopped.map(stoppedName).join(", ")}. Resume ${one ? "it" : "each"} with SendMessage to its agent id rather than launching a new one; ` +
    "if that fails, read its transcript (agent-<id>.jsonl in this session's subagents folder under ~/.claude/projects; the .meta.json beside it names the spawning call) and take up from its last result instead of repeating the search."
  );
}
