/**
 * Item 1063: the window's glue for automatic compaction — Rust decides and compacts (just before an
 * idle chat's cache goes cold); this file only shows it and takes it back:
 * - the `claude-compact` events with a non-click trigger reload the chat wherever it is drawn (the
 *   open chat, a split pane) and say one toast;
 * - Undo from the divider, through the same `undoCompact` the rail's button runs;
 * - the Settings default and the per-chat "Never auto-compact this chat", both read from Rust.
 * The words and the pure rules are in `autoCompact.ts`.
 */
import * as api from "./api";
import { addToast, app, loadPaneLog } from "./state.svelte";
import type { SessionEvent } from "./types";
import { listenCompact, onCompactEvent, undoCompact } from "./compactCc.svelte";
import { autoCompactNotice, waitingChats } from "./autoCompact";
import { drafts } from "./drafts.svelte";
import { scheduled } from "./scheduled.svelte";
import { resumes } from "./state/resumes.svelte";
import { chatName } from "./notify";

/** Re-read `chat`'s log wherever the window draws it. */
export async function reloadChat(chat: string): Promise<void> {
  if (app.activeSessionId === chat) app.events = await api.transcript();
  if (app.paneLogs[chat]) await loadPaneLog(chat);
}

let started = false;

/** Listen once for the window (every rail calls it; one toast per event, not one per rail). */
export function startAutoCompactNotices(): void {
  if (!started) {
    started = true;
    onCompactEvent((e) => {
      // Another chat than the open one is named (its title, cut to ~40 characters).
      const open = e.chat === app.activeSessionId;
      const meta = open ? null : app.sessions.find((s) => s.id === e.chat);
      const n = autoCompactNotice(e.stage, e.trigger, open ? null : chatName(meta?.title, meta?.first_user));
      if (!n) return;
      if (n.reload) void reloadChat(e.chat).catch(() => {});
      addToast(n.toast);
    });
  }
  void listenCompact();
}

/** Undo from a compaction's divider: the rail's path, then the chat re-read. */
export function undoFromDivider(chat: string, project: string | null, events?: readonly SessionEvent[] | null): Promise<boolean> {
  return undoCompact(chat, project, (t) => addToast(t), () => reloadChat(chat), events ?? (chat === app.activeSessionId ? app.events : null));
}

// ---- the chats with a message waiting to go (follow-up): auto-compact holds back for them ----

let watching = false;

/** From app start: tell Rust the whole waiting set now and whenever it changes (`waitingChats`). */
export function watchAutoCompactQueued(): void {
  if (watching) return;
  watching = true;
  let last = "";
  $effect.root(() => {
    $effect(() => {
      const chats = waitingChats(drafts, scheduled, resumes);
      const key = chats.join("\n");
      if (key === last) return;
      last = key;
      void api.autoCompactQueued(chats).catch(() => {
        last = ""; // an older backend, or not ready yet: try again at the next change
      });
    });
  });
}

// ---- the Settings default ----

export const autoCompactDefaults = $state<{ on: boolean | null; floor: number | null }>({ on: null, floor: null });

export async function loadAutoCompactDefault(): Promise<void> {
  try {
    const d = await api.autoCompactDefault();
    autoCompactDefaults.on = d.on;
    autoCompactDefaults.floor = d.floor;
  } catch {
    // An older backend: the switch stays unknown and disabled.
  }
}

/** Set the default; resolves to the refusal's words, or null. */
export async function setAutoCompactDefault(on: boolean): Promise<string | null> {
  try {
    const d = await api.autoCompactSetDefault(on);
    autoCompactDefaults.on = d.on;
    autoCompactDefaults.floor = d.floor;
    return null;
  } catch (e) {
    return String(e);
  }
}

// ---- per chat: "Never auto-compact this chat" ----

/** Each chat's choice as Rust last said it; absent until read. */
export const autoCompactNever = $state<Record<string, boolean>>({});

export async function loadNever(chat: string, project: string | null): Promise<void> {
  try {
    autoCompactNever[chat] = (await api.autoCompactChat(chat, project)).never;
  } catch {
    // An older backend: the toggle stays unknown and disabled.
  }
}

export async function setNever(chat: string, project: string | null, never: boolean): Promise<void> {
  try {
    autoCompactNever[chat] = (await api.autoCompactChatSet(chat, project, never)).never;
  } catch (e) {
    addToast(`Auto-compact: ${String(e)}`);
  }
}
