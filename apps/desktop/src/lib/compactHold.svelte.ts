/**
 * Item 1299: is a compaction being written for this chat (or pinned aside) right now? Then a Send does not go to
 * the session being summarised — it waits in the composer's queue (`QueuedMessage.compactWait`) and goes to the
 * compacted session when the compaction lands (or to the old one, if it failed). Without this a message sent
 * mid-compaction moved the chat and silently aborted the compaction ("A message went in while compacting").
 *
 * Three sources: his Compact / an automatic one / the phone's on a chat (`compacting`, from `claude-compact`
 * events); a pinned aside's automatic compaction (Rust's `compact-hold` event); and his "Continue from summary"
 * being written (`busyActing`). Not the busy-stretch summary being made unseen: a send is meant to cancel that
 * (item 1271), and holding his Send behind a job he cannot see would read as a frozen box.
 */
import { listen } from "@tauri-apps/api/event";
import { compacting } from "./compactCc.svelte";
import { busyActing } from "./busySwap.svelte";
import { offerKey } from "./busySwap";

/** Started-at (ms) of each hold Rust reported, by `offerKey(chat, thread)`. */
export const holds = $state<Record<string, number>>({});

/** A hold older than this is taken as a lost "off" event: a send is never held behind it. */
export const HOLD_STALE_MS = 6 * 60_000;

export const WAITS_LINE = "Waits for the compaction — sends when it lands";

/** The phone's answer when it asks in a pinned aside being compacted: it keeps the words; nothing went. */
export const ASIDE_COMPACTING = "that aside is being compacted — send again when it lands (about a minute)";

export function noteHold(chat: string, thread: string | null | undefined, on: boolean, now = Date.now()): void {
  const k = offerKey(chat, thread);
  if (on) holds[k] = now;
  else delete holds[k];
}

/** Whether a send in `chat` (or its pinned aside `thread`) must wait for a compaction now. */
export function compactHolds(chat: string | null | undefined, thread?: string | null, now = Date.now()): boolean {
  if (!chat) return false;
  const k = offerKey(chat, thread);
  const at = holds[k];
  if (at !== undefined && now - at < HOLD_STALE_MS) return true;
  if (busyActing[k]) return true;
  // The chat's own compaction (his click, the clock's, the phone's) — a pinned aside has its own session.
  return !thread && compacting[chat]?.stage === "running";
}

/** An aside's Continue after the usage limit, held while its compaction runs (the full review's should-fix 1). */
export const ASIDE_CONTINUE_COMPACTING = "that aside is being compacted — press Continue again when it lands (about a minute)";

/**
 * Whether a send into aside `a` of `chat` must wait for a compaction — the composer's rule for that aside (Composer's
 * `asidePinnedOwn`): a thread with its own session waits on its own compaction, one without on its chat's. Used by
 * every aside Continue (the Mac card's, its held entry at the reset, the phone's) — a send there aborts the compaction.
 */
export function asideCompactHolds(chat: string | null | undefined, a: { uid?: string | null; cli?: { session?: string | null } | null }, now = Date.now()): boolean {
  return a.cli?.session ? compactHolds(chat, a.uid ?? null, now) : compactHolds(chat, null, now);
}

let listening = false;

/** Keep `holds` in step with Rust (once per window). */
export async function listenCompactHold(): Promise<void> {
  if (listening) return;
  listening = true;
  try {
    await listen<{ chat: string; thread: string | null; on: boolean }>("compact-hold", (e) => {
      noteHold(e.payload.chat, e.payload.thread, e.payload.on);
    });
  } catch {
    listening = false;
  }
}
