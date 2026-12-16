/**
 * Item 1218 (his bug, 2026-12-06: "claude is running a comamnd irhgtn ow nad hat's what it is waiting on … but
 * like there's no way for me to know that"): what a live turn is waiting on when that is a command — a call still
 * running (no result yet), or a Bash it started in the background (`run_in_background`; Claude Code answers at
 * once with "Command running in background with ID: …" and wakes the model when it ends). The aside called that
 * wait "may be stuck" and the working row "reading the chat"; both now name the command and how long it has run.
 *
 * Pure, for the suite. `seen` stamps when a call was first seen waiting (ms), so its clock survives redraws.
 */

/** The fields of a reply segment this reads (`Segment` in state.svelte.ts). */
export interface WaitSeg {
  kind: string;
  text?: string;
  done?: boolean;
  call?: { id: string; name: string; input: unknown; result: { content: string; is_error: boolean } | null; denied?: boolean };
}

export interface CommandWait {
  /** The step's own words: its `description`, else the command's first line. */
  label: string;
  background: boolean;
  /** When it was first seen waiting (ms). */
  since: number;
  /** Other commands waited on beside it. */
  more: number;
  /** Item 1285: the command's own text, whole (the background card's tip). */
  command?: string;
}

const BG_ID = /running in background with ID:\s*([A-Za-z0-9_-]+)/i;

function inputOf(call: WaitSeg["call"]): Record<string, unknown> {
  const i = call?.input;
  return i && typeof i === "object" ? (i as Record<string, unknown>) : {};
}

/** "Gloss actions 48 to 110 with GLM 5.3", or the command's first line, cut to 60 characters. */
export function stepLabel(call: NonNullable<WaitSeg["call"]>): string {
  const i = inputOf(call);
  const d = typeof i.description === "string" && i.description.trim() ? i.description.trim() : "";
  const c = typeof i.command === "string" ? (i.command.trim().split("\n")[0] ?? "") : "";
  const s = d || c || call.name;
  return s.length > 60 ? `${s.slice(0, 59)}…` : s;
}

/** Item 1285: the call's command text, whole. */
function commandOf(call: NonNullable<WaitSeg["call"]>): string {
  const c = inputOf(call).command;
  return typeof c === "string" ? c.trim() : "";
}

/** A background launch's task id, when this call started one. */
function backgroundId(call: NonNullable<WaitSeg["call"]>): string | null {
  const m = call.result && !call.result.is_error ? BG_ID.exec(call.result.content) : null;
  if (m) return m[1]!;
  return inputOf(call).run_in_background === true && call.result && !call.result.is_error ? "" : null;
}

const firstSeen = new Map<string, number>();
export function seenAt(id: string, now: number): number {
  let t = firstSeen.get(id);
  if (t === undefined) {
    if (firstSeen.size > 500) firstSeen.clear();
    t = now;
    firstSeen.set(id, t);
  }
  return t;
}

/**
 * The command the turn waits on, or null. A call with no result yet is running (the newest first). Else a
 * background launch with no later call naming its task id (a TaskOutput, a KillShell, a read of its output file
 * — each means the model has come back to it) is what the turn waits on once the reply has gone quiet.
 */
export function commandWait(segs: readonly WaitSeg[], now: number, seen: (id: string, now: number) => number = seenAt): CommandWait | null {
  const calls = segs.filter((s) => s.kind === "tool" && s.call).map((s) => s.call!);
  const running = calls.filter((c) => c.result === null && !c.denied);
  if (running.length) {
    const c = running[running.length - 1]!;
    return { label: stepLabel(c), background: false, since: seen(c.id, now), more: running.length - 1 };
  }
  const pending: NonNullable<WaitSeg["call"]>[] = [];
  calls.forEach((c, i) => {
    const id = backgroundId(c);
    if (id === null) return;
    const later = calls.slice(i + 1);
    if (id && later.some((x) => JSON.stringify(x.input ?? null).includes(id))) return;
    // No id to follow (an engine that says only `run_in_background`): a later call at all means it came back.
    if (!id && later.length) return;
    pending.push(c);
  });
  if (!pending.length) return null;
  const c = pending[pending.length - 1]!;
  return { label: stepLabel(c), background: true, since: seen(c.id, now), more: pending.length - 1, command: commandOf(c) };
}

/** "1 min 3 s", "45 s". */
export function runFor(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  if (s < 60) return `${s} s`;
  return `${Math.floor(s / 60)} min ${s % 60} s`;
}

/** The working row's words: `waiting on “Gloss actions 48 to 110 with GLM 5.3” · in the background · 4 min 2 s`. */
export function commandLine(w: CommandWait, now: number): string {
  const more = w.more ? ` and ${w.more} more` : "";
  return `waiting on “${w.label}”${more}${w.background ? " · in the background" : ""} · ${runFor(now - w.since)}`;
}

/** The working row's tip, two short lines. */
export function commandTip(w: CommandWait, now: number): string {
  return `${runFor(now - w.since)} on this ${w.background ? "background " : ""}command\nThe reply goes on when it ends`;
}

/**
 * Whether the reply's tail is a gap (item 1218, his note: "reading the chat" showed at the very end of a thinking
 * block): nothing yet, or every call back. A round that has streamed any block — thinking, text or a call — is
 * past reading, whatever the engine and whether or not its context reading has marked the round.
 */
export function tailIsGap(segs: readonly WaitSeg[]): boolean {
  const last = segs[segs.length - 1];
  if (!last) return true;
  return last.kind === "tool" && !!last.call && (last.call.result !== null || !!last.call.denied);
}

/** A signature that moves whenever the reply grows, so a caller can tell a quiet reply from a streaming one. */
export function growth(segs: readonly WaitSeg[]): string {
  const last = segs[segs.length - 1];
  const len = last?.text?.length ?? (last?.call ? JSON.stringify(last.call.input ?? null).length + (last.call.result ? 1 : 0) : 0);
  return `${segs.length}:${len}`;
}
