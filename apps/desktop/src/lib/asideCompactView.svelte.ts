/**
 * Item 1297 (#7, his rule "every main-chat surface exists in asides too"; blocker 2499's premise "an aside has no
 * compaction" false since 1265g): a pinned aside's newest compaction, read from its thread's folder in Rust
 * (`aside_compact_state`), so its thread draws the chat's divider, the Summary under it in the Summary view, Undo on
 * both, and the rail's view switch. Before, the clock's toast was the only sign.
 *
 * Kept per thread (`<chat>|<uid>`); re-read when the thread is drawn, when an exchange ends, on the clock's
 * `aside-compact` event and after his Undo.
 */
import * as api from "./api";
import { addToast } from "./state.svelte";
import { asideUndoToast } from "./autoCompact";

const views = $state<Record<string, api.AsideCompactView | null>>({});

const keyOf = (chat: string, uid: string): string => `${chat}|${uid}`;

/** The thread's newest compaction as last read, or null (none, or not read yet). */
export function asideCompactOf(chat: string | null | undefined, uid: string | null | undefined): api.AsideCompactView | null {
  if (!chat || !uid) return null;
  return views[keyOf(chat, uid)] ?? null;
}

/** Read the thread's compaction from Rust (a test page with no Tauri: left as it was). */
export async function loadAsideCompact(chat: string | null | undefined, uid: string | null | undefined): Promise<void> {
  if (!chat || !uid) return;
  try {
    views[keyOf(chat, uid)] = (await api.asideCompactState(chat, uid)) ?? null;
  } catch {
    /* no Tauri, or the thread has no folder: nothing to draw */
  }
}

/** His Undo from the thread's divider or Summary — the clock toast's path — then the thread re-read. */
export function undoAsideCompact(chat: string | null | undefined, uid: string | null | undefined): void {
  if (!chat || !uid) return;
  api.asideCompactUndo(chat, uid).then(
    (u) => {
      addToast(asideUndoToast(u));
      void loadAsideCompact(chat, uid);
    },
    (err) => addToast(`Undo: ${String(err)}`),
  );
}
