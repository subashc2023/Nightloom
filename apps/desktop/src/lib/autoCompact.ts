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
export function autoCompactNotice(stage: string, trigger: unknown): { reload: boolean; toast: string } | null {
  const t = triggerOf(trigger);
  if (t === "click" || stage !== "done") return null;
  const why = t === "fly" ? "while your Mac was closed" : "while idle";
  return { reload: true, toast: `Compacted automatically ${why} — Undo is on the divider` };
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

/** The Settings switch's sub-line, the floor from Rust (150000 → "150k"). */
export function autoCompactSubline(floor: number | null | undefined): string {
  const f = floor != null && Number.isFinite(floor) && floor > 0 ? kTokens(floor) : "150k";
  return `Claude Code chats over ${f}, just before their cache goes cold · Undo any time`;
}

export const AUTO_COMPACT_LABEL = "Compact idle chats automatically";
export const NEVER_LABEL = "Never auto-compact this chat";

/** The per-chat toggle's tooltip: two short lines. */
export function neverTip(never: boolean | null): string {
  if (never === null) return "Reading this chat's choice…\nThe Settings default applies";
  return never ? "Off for this chat\nIt is never compacted while idle" : "Follows Settings (over 150k)\nCompacted just before its cache goes cold";
}
