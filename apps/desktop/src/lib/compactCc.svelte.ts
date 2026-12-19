/**
 * Item 1058: his Compact on a Claude Code chat ("ledger + record"). The one path every control runs —
 * the right panel beside the chat, the same panel beside an aside (which compacts the aside's chat:
 * an aside keeps no CLI history of its own), and the phone's chat menu (`remoteHandlers.ts`).
 *
 * Only his click calls `compactNow`; nothing here watches a size or offers anything (item 1063's automatic
 * compaction runs in Rust and reaches the window only as `claude-compact` events with a `trigger`). The work is in
 * Rust (`compact_claude`): the record by code, the ledger by one Sonnet request, the next message on a
 * fresh session. `claude-compact` events keep every surface's busy state the same, whichever started it.
 */
import { listen } from "@tauri-apps/api/event";
import * as api from "./api";
import type { SessionEvent } from "./types";
import { undoGoesTo, undoneToast } from "./autoCompact";

/** Per chat: running, or the last outcome's sentence until the next click. */
export interface CompactState {
  stage: "running" | "done" | "failed";
  message: string;
}

export const compacting = $state<Record<string, CompactState>>({});

/** What a compact control needs to decide, read from the app by its caller. */
export interface CompactFacts {
  chat: string | null;
  engine: string | null | undefined;
  mode: string;
  busy: boolean;
  /** The chat's log has a Claude Code session (a turn has run). */
  hasSession: boolean;
}

/** Whether the control is drawn at all: Claude Code chats with a log only — and, item 1121, ChatGPT
 *  chats, on the same commands (Rust runs Codex's own compaction, `thread/compact/start`). */
export function compactShown(f: Pick<CompactFacts, "chat" | "engine" | "mode">): boolean {
  // Item 1125: drawn on a Gemini chat too, greyed with its one line (`compactBlock`).
  return !!f.chat && (f.engine === "claude-code" || f.engine === "codex" || f.engine === "gemini") && f.mode !== "incognito" && f.mode !== "ephemeral";
}

/** Why the control is off right now (a two-line tooltip), or null when it can go. */
export function compactBlock(f: CompactFacts, state: CompactState | undefined): string | null {
  // ~~Item 1125: greyed on a Gemini chat (`GEMINI_COMPACT_BLOCK`)~~ — item 1181: Nightloom's own compaction runs there.
  if (state?.stage === "running") return "Compacting now.\nThe summary takes a minute or two.";
  if (f.busy) return "A reply is running.\nCompact when it ends.";
  if (!f.hasSession) {
    if (f.engine === "codex") return "Nothing to compact yet.\nThis chat has no Codex thread.";
    if (f.engine === "gemini") return "Nothing to compact yet.\nThis chat has no Gemini reply.";
    return "Nothing to compact yet.\nThis chat has no Claude Code session.";
  }
  return null;
}

/** ~~Item 1125: Compact on a Gemini chat, greyed~~ (unused since item 1181; kept for the record) — Rust's `gemini::COMPACT_GREYED` in two short lines. */
export const GEMINI_COMPACT_BLOCK = "Compaction on Gemini comes later\nAntigravity compacts by itself when full";

/** The control's tooltip when it can go: two short lines, numbers first (memory `tooltips-two-short-lines`). */
export const COMPACT_TIP = "Sonnet writes a summary (~1–2 min)\nThe next message starts from it; nothing is deleted";
export const UNDO_TIP = "Resume the full chat's session\nThe summary and record stay on disk";
/** Item 1121: a ChatGPT chat's Compact — Codex compacts on OpenAI's server; there is no ledger to show. */
export const CODEX_COMPACT_TIP = "Codex compacts on OpenAI's server\nThe next message continues the thread";
export const CODEX_UNDO_TIP = "Continue the thread from before\nThe compaction is kept in Codex's history";
/** The control's tooltip on `engine` when it can go. */
export function compactTip(engine: string | null | undefined): string {
  return engine === "codex" ? CODEX_COMPACT_TIP : COMPACT_TIP;
}

/** The newest live Claude Code session named in the log, or null (mirrors `Session::agent_session`). */
export function chatSessionOf(events: readonly SessionEvent[]): string | null {
  for (let i = events.length - 1; i >= 0; i--) {
    const e = events[i];
    if (e.event === "hand_off") return null;
    if (e.event === "agent_session") return e.id;
  }
  return null;
}

/** Whether any Claude Code session was ever recorded — a compaction needs one (before it or after). */
export function hasAgentSession(events: readonly SessionEvent[]): boolean {
  return events.some((e) => e.event === "agent_session");
}

/** The compaction the chat lives on (mirrors `Session::active_compact`): the newest hand-off when it is
 *  a compact and no later session record took the chat back to the session it left. */
export function activeCompact(events: readonly SessionEvent[]): { from_session: string; record: string; turn: string; index: number } | null {
  // Newest hand-off first; an undone compaction passes the question to the one before it (undoing a
  // second compaction puts the chat back on the session the first one started — review 2026-12-01).
  let end = events.length;
  for (;;) {
    let at = -1;
    for (let i = end - 1; i >= 0; i--) {
      if (events[i].event === "hand_off") {
        at = i;
        break;
      }
    }
    if (at < 0) return null;
    const h = events[at];
    if (h.event !== "hand_off" || h.reason !== "compact" || !h.compact) return null;
    const from = h.compact.from_session;
    let undone = false;
    for (let i = at + 1; i < events.length; i++) {
      const e = events[i];
      if (e.event === "agent_session" && e.id === from) undone = true;
    }
    if (!undone) return { ...h.compact, index: at };
    end = at;
  }
}

/** The button's face: the busy word while it runs. */
export function compactLabel(state: CompactState | undefined): string {
  return state?.stage === "running" ? "Compacting…" : "Compact";
}

/** Record an event from Rust (or a direct call's outcome) under its chat. */
export function noteCompact(chat: string, stage: CompactState["stage"], message: string): void {
  compacting[chat] = { stage, message };
}

/**
 * Compact `chat`. `after` runs on success (the caller reloads the transcript); `toast` says the
 * outcome either way. A failure leaves the chat exactly as it was (Rust writes nothing) and says so.
 */
export async function compactNow(
  chat: string,
  project: string | null,
  toast: (text: string) => void,
  after: () => Promise<void> | void,
  surface: api.CompactSurface = "mac",
  trigger: api.CompactTrigger = "click",
  /** Item 1121: a ChatGPT chat — the same command; Codex compacts, and no ledger is written. */
  codex = false,
): Promise<api.ClaudeCompactResult | null> {
  if (compacting[chat]?.stage === "running") return null;
  noteCompact(chat, "running", codex ? "Compacting — Codex is summarizing the thread" : "Compacting — writing the record and the summary");
  try {
    const r = await api.compactClaude(chat, project, trigger, surface);
    noteCompact(chat, "done", `Compacted at ${r.turn}`);
    toast(codex ? `Compacted at ${r.turn} — the next message continues the compacted thread` : `Compacted at ${r.turn} — the next message starts from the summary`);
    await after();
    return r;
  } catch (e) {
    const why = String(e);
    noteCompact(chat, "failed", why);
    toast(`Compact did not happen: ${why}`);
    return null;
  }
}

/** "Continue from the full chat instead". `events`, the chat's log before the Undo, says where it goes:
 *  under a second compaction it is the earlier one, not the full chat (vet 2026-12-02, row 17 i). */
export async function undoCompact(
  chat: string,
  project: string | null,
  toast: (text: string) => void,
  after: () => Promise<void> | void,
  events?: readonly SessionEvent[] | null,
): Promise<boolean> {
  const goesTo = undoGoesTo(events);
  try {
    await api.uncompactClaude(chat, project);
    toast(undoneToast(goesTo));
    await after();
    onUndone?.(chat);
    return true;
  } catch (e) {
    toast(`Not undone: ${String(e)}`);
    return false;
  }
}

/** Item 1113: the window's reader of every Undo that went through (the hand-off card's re-reading). */
let onUndone: ((chat: string) => void) | null = null;
export function onCompactUndone(fn: (chat: string) => void): void {
  onUndone = fn;
}

let listening = false;

/** One `claude-compact` event. Item 1063: `trigger` names an automatic one; an older payload has none (his click). */
export interface CompactEvent {
  chat: string;
  stage: CompactState["stage"];
  message: string;
  trigger?: api.CompactTrigger;
  /** Item 1355: a busy-stretch summary swapped in at his send (its toast carries Undo for that turn). */
  at_send?: boolean;
}

/** Item 1063: the window's one extra reader of every event (`autoCompact.svelte.ts`: reload + toast). */
let onEvent: ((e: CompactEvent) => void) | null = null;
export function onCompactEvent(fn: (e: CompactEvent) => void): void {
  onEvent = fn;
}

/** Keep `compacting` in step with Rust's `claude-compact` events (a phone's Compact included). */
export async function listenCompact(): Promise<void> {
  if (listening) return;
  listening = true;
  await listen<CompactEvent>("claude-compact", (e) => {
    noteCompact(e.payload.chat, e.payload.stage, e.payload.message);
    onEvent?.(e.payload);
  });
}
