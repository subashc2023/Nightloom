/**
 * Item 1063: the pure half of automatic compaction's front end — the words, and which compaction
 * Undo is offered on. No state and no Tauri here, so the phone page and the tests read it too.
 * The window's glue (the event listener, the reloads, the per-chat switch) is `autoCompact.svelte.ts`.
 */
import { handOffLine, handOffsOf, kTokens, type HandOff } from "./home";
import type { SessionEvent } from "./types";

export type CompactTriggerWord = "click" | "auto-cold" | "fly";

/** A `claude-compact` payload's trigger; an older payload without one was his click. */
export function triggerOf(t: unknown): CompactTriggerWord {
  return t === "auto-cold" || t === "fly" ? t : "click";
}

/** What the window does on a `claude-compact` event: reload the chat if it is on screen, and say one toast.
 *  Only an automatic compaction that finished does anything here — his click has its own toast and reload
 *  (`compactNow`), and a failed automatic one changed nothing, so it says nothing (Rust logs it). */
export function autoCompactNotice(stage: string, trigger: unknown, chatTitle: string | null = null): { reload: boolean; toast: string } | null {
  const t = triggerOf(trigger);
  if (t === "click" || stage !== "done") return null;
  return { reload: true, toast: autoCompactToast(t, chatTitle) };
}

/** Undo sits on a compaction's divider only while it is the live one (the chat lives on it). */
export function undoOffered(d: Pick<HandOff, "index" | "reason" | "undone">, liveIndex: number | null | undefined): boolean {
  return d.reason === "compact" && !d.undone && liveIndex != null && liveIndex === d.index;
}

/** The live compaction of a log, read as `activeCompact` reads it: the newest hand-off when it is a
 *  compaction no Undo took back; an undone one passes the question to the hand-off before it. */
export function liveCompaction(events: readonly SessionEvent[]): HandOff | null {
  const hs = handOffsOf(events);
  for (let i = hs.length - 1; i >= 0; i--) {
    const h = hs[i];
    if (h.reason !== "compact") return null;
    if (!h.undone) return h;
  }
  return null;
}

/** The phone's notice for the live compaction: its divider line, or null when none is live. */
export function liveCompactLine(events: readonly SessionEvent[]): string | null {
  const h = liveCompaction(events);
  return h ? handOffLine(h) : null;
}

/** The Undo button's tooltip on the divider: two short lines. */
export function undoTip(busy: boolean): string {
  return busy ? "A reply is running.\nUndo when it ends." : "Back to the full chat's session\nThe ledger and record stay on disk";
}

/** The floor in words (150000 → "150k"); "150k", the built-in floor, when Rust has not said. */
export function floorWords(floor: number | null | undefined): string {
  return floor != null && Number.isFinite(floor) && floor > 0 ? kTokens(floor) : "150k";
}

/** The Settings switch's sub-line, the floor from Rust. */
export function autoCompactSubline(floor: number | null | undefined): string {
  return `Claude Code chats over ${floorWords(floor)}, just before their cache goes cold · Undo any time`;
}

export const AUTO_COMPACT_LABEL = "Compact idle chats automatically";
export const NEVER_LABEL = "Never auto-compact this chat";

/** The per-chat toggle's tooltip: two short lines. */
export function neverTip(never: boolean | null, floor?: number | null): string {
  if (never === null) return "Reading this chat's choice…\nThe Settings default applies";
  return never ? "Off for this chat\nIt is never compacted while idle" : `Follows Settings (over ${floorWords(floor)})\nCompacted just before its cache goes cold`;
}

/** The phone row's sub-line for "Never auto-compact this chat". */
export function neverSub(never: boolean | null | undefined, floor?: number | null): string {
  if (never == null) return "Reading this chat's choice…";
  return never ? "On — this chat is never compacted while idle" : `Off — compacted just before its cache goes cold, over ${floorWords(floor)}`;
}

/** A chat's title for a toast, cut to `max` characters with an ellipsis. */
export function shortTitle(title: string | null | undefined, max = 40): string {
  const t = (title ?? "").replace(/\s+/g, " ").trim();
  if (!t) return "a chat";
  return t.length > max ? `${t.slice(0, max - 1).trimEnd()}…` : t;
}

/** The toast for an automatic compaction: the open chat's says where Undo is; another chat's names it. */
export function autoCompactToast(trigger: unknown, chatTitle: string | null): string {
  const why = triggerOf(trigger) === "fly" ? "while your Mac was closed" : "while idle";
  if (chatTitle === null) return `Compacted automatically ${why} — Undo is on the divider`;
  return `“${shortTitle(chatTitle)}” compacted automatically ${why} — Undo is on its divider`;
}

/**
 * Item 1063 follow-up: the chats with a message of his that will be sent later in that chat — auto-compact
 * holds back for them (the message would otherwise land on a freshly compacted chat he never saw).
 * - `drafts`: a composer's queue (messages sent mid-turn, `drafts.svelte.ts`; `state/queue.svelte.ts` only
 *   moves rows of that same queue), keyed by chat id;
 * - `scheduled`: a scheduled send (`scheduled.svelte.ts`), keyed by chat id;
 * - `resumes`: a waiting resume (`state/resumes.svelte.ts`: the usage limit's, or one the chat asked for).
 * Keys that are not a chat's id are skipped: a pending new chat (`new…`, no session yet) and an aside's
 * composer (`aside:…`, which talks to its own model call, not the chat's session). Sorted, no repeats.
 */
export function waitingChats(
  drafts: Readonly<Record<string, { queue?: readonly unknown[] } | undefined>>,
  scheduled: Readonly<Record<string, unknown>>,
  resumes: Readonly<Record<string, { chat?: string | null } | undefined>>,
): string[] {
  const isChat = (k: string) => !!k && k !== "new" && !k.startsWith("new:") && !k.startsWith("aside:");
  const out = new Set<string>();
  for (const [k, d] of Object.entries(drafts)) if (isChat(k) && (d?.queue?.length ?? 0) > 0) out.add(k);
  for (const [k, s] of Object.entries(scheduled)) if (isChat(k) && s) out.add(k);
  for (const [k, r] of Object.entries(resumes)) {
    const c = r?.chat || k;
    if (r && isChat(c)) out.add(c);
  }
  return [...out].sort();
}
