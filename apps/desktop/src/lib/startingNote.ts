/**
 * Item 1283 (Nightloom under load), fix 5: what a turn waits on before its first streamed event, in one short line.
 * Under load the Claude Code process took 70 s to start (turn-timing: init +73 s), and all the screen showed was the
 * moon — read as a hang. Past `STARTING_AFTER_MS` with nothing streamed the line says what it waits on, and that the
 * Mac is busy when its load says so (`BUSY_LOAD`, the 1-minute load the heavy-job gate also uses).
 */
export const STARTING_AFTER_MS = 8_000;
export const BUSY_LOAD = 16;

export interface StartingFacts {
  /** When the turn (or the aside's exchange) was sent; null: not known, no line. */
  since: number | null;
  now: number;
  /** `false`: the CLI has not reported its start yet (its init line); `true`: it has (no line — the model is
   *  answering, and the moon says so); `null`: this source cannot tell (an aside) — the line says "Waiting for". */
  started: boolean | null;
  /** The Mac's 1-minute load, or null when not read (yet). */
  load: number | null;
  /** Where the line is read: "phone" adds "on the Mac". */
  on?: "mac" | "phone";
}

/** The line, or null while the wait is short, the CLI has started, or nothing is known. */
export function startingNote(f: StartingFacts): string | null {
  if (f.since === null || f.started === true) return null;
  if (f.now - f.since < STARTING_AFTER_MS) return null;
  const what = f.started === false ? "Starting Claude Code" : "Waiting for Claude Code";
  const where = f.on === "phone" ? " on the Mac" : "";
  const busy = f.load !== null && f.load >= BUSY_LOAD ? ` — the Mac is busy (load ${Math.round(f.load)})` : "";
  return `${what}${where}${busy}`;
}

/** Item 1310: the Mac's load as the phone may use it for the line — only a Mac host's (Away has no Mac load), only
 *  for a chat on that host (another host's chat would borrow this one's load), and only a real number. */
export function phoneLoad(state: { host?: string; load?: number | null }, sameHost: boolean): number | null {
  if (!sameHost || state.host === "serve") return null;
  return typeof state.load === "number" && Number.isFinite(state.load) ? state.load : null;
}

/** Item 1310: where the phone says the wait is. Away (`host: "serve"`) runs the turn itself, so its line names no
 *  Mac ("Waiting for Claude Code"); a Mac host, or one from before `host` was sent, says "on the Mac". */
export function phoneWhere(host: string | null | undefined): "mac" | "phone" {
  return host === "serve" ? "mac" : "phone";
}

/** Item 1310 review: the host whose wording a chat's waiting line uses — the chat's own host's state when read, else
 *  its role (`away` is Away's `serve`), else the active host's. A chat on the other host never borrows "on the Mac". */
export function chatLineHost(
  chatState: { host?: string } | null,
  chatRole: "mac" | "away" | null,
  activeHost: string | undefined,
): string | undefined {
  if (chatState?.host) return chatState.host;
  if (chatRole === "away") return "serve";
  if (chatRole === "mac") return "mac";
  return activeHost;
}

/** Item 1310 review: the longest the phone re-reads the state for one asking aside's load (a stream that dropped
 *  before its end event must not poll forever). */
export const ASIDE_LOAD_POLL_CAP_MS = 10 * 60_000;

/** Item 1310 review: whether the 3 s state poll runs for the aside's load — only for the open sheet's own aside while
 *  it asks, the page visible, and not past the cap from when it was first seen asking. */
export function asideLoadPoll(f: { sheetOpen: boolean; asking: boolean; visible: boolean; since: number | null; now: number }): boolean {
  return f.sheetOpen && f.asking && f.visible && f.since !== null && f.now - f.since < ASIDE_LOAD_POLL_CAP_MS;
}
