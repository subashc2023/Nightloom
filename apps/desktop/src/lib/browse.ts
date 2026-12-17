/**
 * Browsing while a turn runs (nightshift backlog 159, pass 1, 2026-09-18).
 *
 * The turn runs in the service and needs nothing from the window; what
 * pinned him to the running chat was the front end's assumption that
 * `app.events`, `app.live` and the composer are the *open* chat's, and
 * the backend's one open session, which the turn holds for its whole
 * length (`send_agent` takes `state.session` from its first append to its
 * last — so `open_session` would wait a turn). Pass 1 keeps one live turn
 * and lets him look elsewhere meanwhile:
 *
 * - Opening another chat during a turn **parks** the running chat — its
 *   events, its live stream, its pending kind — and shows the other
 *   chat's log read straight from disk (`peek_session`, a reader that
 *   touches no lock). The stream keeps landing in the parked live state,
 *   so coming back shows the reply where it got to, still streaming.
 * - A message typed into the viewed chat queues *there* (the drafts are
 *   per chat already) with the toast naming the running chat; it goes
 *   when the turn ends, since the turn's end re-aligns the backend to
 *   the chat on screen before the composer drains.
 * - At the turn's end with a chat parked: the running chat's reply is
 *   on disk, the pending chat's draft follows the chat it made, and the
 *   backend is re-opened on the viewed chat (or told New chat). Nothing
 *   the running chat recorded is copied into the view.
 *
 * Not tonight: two live turns (pass 2, blocker 182) and the nine commands
 * that still wait on the lock (pass 3). One honest limit: while the
 * running turn is the *pending* chat's first, New chat is refused — the
 * pending key is one slot per project and kind, and a second pending
 * draft under it would be moved into the chat the running turn makes.
 *
 * The pure half here — what a parked state holds, where a stream event
 * lands, and what the turn's end does — is what the suite pins.
 */
import type { AgentInit, ChatKind, ChatMode, SessionEvent, TurnBudget, Usage } from "./types";


/** The running chat, set aside while another is on screen. */
export interface Parked<Segment = unknown> {
  /** The chat the turn runs in; null for the pending chat's first turn. */
  session: string | null;
  pendingMode: ChatMode;
  pendingKind: ChatKind;
  events: SessionEvent[];
  live: { segments: Segment[] } | null;
  liveUsage: Usage | null;
}


/** Where a stream event lands: the parked chat's live state while one is
 *  parked, the open chat's otherwise. */
export function liveHost<L>(app: {
  parked: { live: L; liveUsage: Usage | null } | null;
  live: L;
  liveUsage: Usage | null;
}): { live: L; liveUsage: Usage | null } {
  return app.parked ?? app;
}

/** What the turn's end does to the view and the backend. */
export interface SettlePlan {
  /** Adopt the re-synced events as the view (the chat on screen is the
   *  one that ran). */
  adopt: boolean;
  /** The open chat's id after: the chat the turn made when it ran from
   *  the pending chat and is still on screen, else unchanged. */
  activeSessionId: string | null | undefined;
  /** The pending chat's draft moved to the chat it made. */
  moveDraft: [string, string] | null;
  /** Re-align the backend with what is on screen. */
  realign: { kind: "open"; id: string } | { kind: "new" } | null;
}

/**
 * The plan for a turn's end. `made` is the id off the re-synced log's
 * `session_created` line, `viewed` the chat on screen now, `parked` the
 * running chat if he browsed away, `pendingKey` the draft key the send
 * computed when it ran from the pending chat.
 */
export function settlePlan(args: {
  parked: Parked | null;
  viewed: string | null;
  made: string | null;
  pendingKey: string | null;
}): SettlePlan {
  const { parked, viewed, made, pendingKey } = args;
  if (!parked) {
    const fromPending = made !== null && pendingKey !== null && viewed === null;
    return {
      adopt: true,
      activeSessionId: made ?? undefined,
      moveDraft: fromPending ? [pendingKey, made] : null,
      realign: null,
    };
  }
  return {
    adopt: false,
    activeSessionId: undefined,
    moveDraft: parked.session === null && made !== null && pendingKey !== null ? [pendingKey, made] : null,
    realign: viewed !== null ? { kind: "open", id: viewed } : { kind: "new" },
  };
}

/** The toast for a message queued in a chat that is not the running one. */
export function queuedElsewhereToast(runningName: string): string {
  return `A turn is running in ${runningName} — this sends when that ends`;
}

/*
 * Two live turns (nightshift backlog 159, pass 2 step A2, 2026-09-25).
 *
 * The backend runs one Claude Code agent per chat now, and every event a
 * turn sends names its chat. So the chat he leaves while its turn runs no
 * longer has to be parked with the window still "busy": it goes to the
 * **background** — its log, its stream and the prompts it asked are kept
 * under its id, its events land there — and the chat he opens is idle:
 * he can send there at once, edit, rewind (blocker 206: nothing waits).
 * Opening the background chat again brings it back on screen, streaming,
 * and sends whatever is on screen to the background in its place.
 *
 * Parking stays for the two cases the background cannot take: a turn on
 * the provider engine (one provider chat holds the whole turn), and the
 * first moment of a New chat's first turn, before its first event has
 * named the chat.
 */

/** A running chat's turn off screen, under its id. */
export interface Background<Segment = unknown, Approval = unknown> extends Parked<Segment> {
  session: string;
  /** The prompts it asked while off screen (backlog 079's card, A2). */
  approvals: Approval[];
  /** Its budget meter's latest ledger (A4): polled while it runs off
   *  screen, back on the meter when it comes back on screen. */
  budget?: TurnBudget | null;
  /** Its CLI's init line (A4): the slash commands and connectors the
   *  composer and the Context page show, back with the chat. */
  agentInit?: AgentInit | null;
  /** The project it runs in, and that project's name (A4, blocker 630:
   *  he may switch projects while it runs): its row, toast and banner say
   *  where it is, and opening it goes back to that project first. */
  project?: string | null;
  projectName?: string | null;
  /** Its name as its project's list gave it when it left the screen — the
   *  list on screen may be another project's by the time it ends. */
  name?: string | null;
  /** Its `pendingMode`/`pendingKind` are the screen's as it left it
   *  (`detach`), and go back on screen with it (559, the review's 535-5).
   *  A record made off screen (a scheduled message, a queued send, an
   *  edit's fork) carries only placeholders, which `attach` leaves alone:
   *  the New-chat mode and kind on screen are the project's, not another
   *  page's from the moment it was sent. */
  pendingFromScreen?: boolean;
  /** Item 1334: a record made off screen (`runInChat`, `runCliInChat`) starts as the message alone; true until its
   *  chat's log is read under it. While true, `attach` puts the log it reads under what is on screen — a chat
   *  opened mid-turn never shows the message alone under the chat's birth banner, its history hidden. */
  logPending?: boolean;
}

/**
 * Item 1334: the chat's log with what the window holds past it — its own messages the log has not written yet
 * (a send off screen is shown before its line lands). A message already in the log is not drawn twice.
 *
 * Review (2026-12-16): ~~a message whose text is in the log's last 8 lines~~ hid a repeated identical message (a
 * second "continue") and an attachment-only one (empty text) until the turn's end. Log lines carry no id, so the
 * match is the message's own moment: the log's line for a message is written when the backend takes it, at or after
 * the window stamped it (same clock; `SKEW_MS` for rounding). An earlier identical message is older than that and
 * does not match. A stamp that cannot be read falls back to the text in the log's last line of his.
 */
const SKEW_MS = 2_000;
export function underLog<E extends { event: string; text?: string; at?: string }>(log: readonly E[], shown: readonly E[]): E[] {
  const users = log.filter((l) => l.event === "user_message");
  const written = (e: E): boolean => {
    const at = e.at ? Date.parse(e.at) : NaN;
    if (Number.isNaN(at)) return users.at(-1)?.text === e.text;
    return users.some((l) => {
      const lat = l.at ? Date.parse(l.at) : NaN;
      return (l.text ?? "") === (e.text ?? "") && !Number.isNaN(lat) && lat >= at - SKEW_MS;
    });
  };
  const extra = shown.filter((e) => e.event === "user_message" && !written(e));
  return [...log, ...extra];
}

/** Whether a background record runs in a project other than `open`. */
export function inOtherProject(b: { project?: string | null }, open: string | null): boolean {
  return b.project !== undefined && (b.project ?? null) !== open;
}

/** The background chat an event belongs to, or null for the chat on
 *  screen (or parked) — an event without a chat is the provider engine's,
 *  which runs one turn at a time. */
export function eventHost<H>(background: Record<string, H>, chat: string | null | undefined): H | null {
  return chat ? (background[chat] ?? null) : null;
}

/** Whether the turn on screen may go to the background: ~~on the Claude
 *  Code engine~~ on either engine since A4 (the provider engine's turn no
 *  longer holds the engine), once the chat it runs in has a name. */
export function canDetach(engine: string | null | undefined, chat: string | null): boolean {
  return !!engine && chat !== null;
}

/** The first message of a chat's log, for naming a chat that has no
 *  sidebar row — an ephemeral chat, or one the list has not re-read yet
 *  (A4: the toast said "another chat"). */
export function firstUserText(events: SessionEvent[]): string | null {
  for (const e of events) if (e.event === "user_message" && e.text.trim()) return e.text;
  return null;
}

/** The toast for a reply that finished off screen. */
export function backgroundEndToast(name: string, failed: string | null): string {
  return failed ? `The turn in ${name} ended with an error: ${failed}` : `Reply finished in ${name}`;
}

/** The light toast for a prompt a background chat is waiting on (guess
 *  pass 5, his answer 2026-09-25: the tab's dot and the banner, and a
 *  light toast in the chat he has open). */
export function backgroundAskToast(name: string): string {
  return `${name} is waiting on you`;
}

/*
 * Both panes live (nightshift backlog 159, piece 5, 2026-09-30).
 *
 * With two panes, each pane's chat shows its own live state when its turn
 * runs — not only the focused pane's. Nothing new is streamed: A2's
 * per-chat agents already land each chat's events in its own record
 * (`eventHost`). What changes is the drawing: a pane draws the live state
 * of the chat it shows, wherever that state lives — the screen's globals
 * for the open chat, `app.parked` for a parked one, `app.background[id]`
 * for one running off screen, and a log read from disk (`paneLogs`) for an
 * idle chat that is not the open one. Focus decides only where the
 * composer types: a click in the other pane opens its chat there, and
 * whatever ran on screen goes to the background as it always has.
 */

/** What a pane draws of one chat. `where` says which state it came from. */
export interface PaneChat<Segment = unknown, Approval = unknown> {
  events: SessionEvent[];
  live: { segments: Segment[] } | null;
  liveUsage: Usage | null;
  /** The prompts it waits on. A pane that is not the open chat names them
   *  and does not answer them: the click that answers opens the chat. */
  approvals: Approval[];
  budget: TurnBudget | null;
  running: boolean;
  where: "screen" | "parked" | "background" | "idle";
}

/**
 * The live state of chat `id`, for the pane that shows it: its background
 * record first (a chat running off screen), then the parked turn, then the
 * open chat's globals, then its log read for the pane. Null when none of
 * these has it yet — the pane reads its log.
 */
export function paneChatOf<Segment, Approval extends { chat?: string | null }>(
  app: {
    activeSessionId: string | null;
    events: SessionEvent[];
    live: { segments: Segment[] } | null;
    liveUsage: Usage | null;
    busy: boolean;
    parked: Parked<Segment> | null;
    background: Record<string, Background<Segment, Approval>>;
    pendingApprovals: Approval[];
    budgetSession: string | null;
    turnBudget: TurnBudget | null;
    paneLogs: Record<string, SessionEvent[]>;
  },
  id: string,
): PaneChat<Segment, Approval> | null {
  const b = app.background[id];
  if (b) {
    return {
      events: b.events,
      live: b.live,
      liveUsage: b.liveUsage,
      approvals: b.approvals,
      budget: b.budget ?? null,
      running: true,
      where: "background",
    };
  }
  const budget = app.budgetSession === id ? app.turnBudget : null;
  const p = app.parked;
  if (p && p.session === id) {
    return {
      events: p.events,
      live: p.live,
      liveUsage: p.liveUsage,
      // While a turn is parked the chat on screen runs nothing: the
      // screen's prompts are the parked turn's.
      approvals: app.pendingApprovals.filter((r) => !r.chat || r.chat === id),
      budget,
      running: true,
      where: "parked",
    };
  }
  if (id === app.activeSessionId) {
    return {
      events: app.events,
      live: app.live,
      liveUsage: app.liveUsage,
      approvals: app.pendingApprovals,
      budget,
      running: app.busy && !p,
      where: "screen",
    };
  }
  const log = app.paneLogs[id];
  if (log) {
    return { events: log, live: null, liveUsage: null, approvals: [], budget: null, running: false, where: "idle" };
  }
  return null;
}

/** The pane logs worth keeping: those of the chats a pane shows now. */
export function keptPaneLogs(logs: Record<string, SessionEvent[]>, shown: Iterable<string>): Record<string, SessionEvent[]> {
  const keep = new Set(shown);
  const out: Record<string, SessionEvent[]> = {};
  for (const [id, events] of Object.entries(logs)) if (keep.has(id)) out[id] = events;
  return out;
}

/** The line over a pane whose chat is not the open one: what it is doing,
 *  and that a click there types into it. */
export function paneLine(v: {
  running: boolean;
  approvals: unknown[];
  tokens: number | null;
  /** Its budget meter's chip (`budgetChip`), when its turn has a ledger. */
  budget?: string | null;
}): string {
  const tail = "click to type here";
  if (v.approvals.length > 0) {
    const n = v.approvals.length;
    return `Waiting on you — ${n === 1 ? "a prompt" : `${n} prompts`} · ${tail} to answer`;
  }
  if (v.running) {
    const tokens = v.tokens !== null ? ` · ${v.tokens.toLocaleString("en-US")} tokens` : "";
    const budget = v.budget ? ` · ${v.budget}` : "";
    return `Running${tokens}${budget} · ${tail}`;
  }
  return `Not the open chat · ${tail}`;
}
