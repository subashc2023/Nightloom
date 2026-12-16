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
import { reloadOpen } from "./state/sessions.svelte";
import type { SessionEvent } from "./types";
import { listenCompact, onCompactEvent, onCompactUndone, undoCompact } from "./compactCc.svelte";
import { noteCompacted, noteRewound } from "./handoff.svelte";
import { contextUsed } from "./state/edits.svelte";
import { asideCompactToast, autoCompactNotice, waitingChats } from "./autoCompact";
import { listen } from "@tauri-apps/api/event";
import { listenBusySwap } from "./busySwap.svelte";
import { drafts } from "./drafts.svelte";
import { listenCompactHold } from "./compactHold.svelte";
import { scheduled } from "./scheduled.svelte";
import { resumes } from "./state/resumes.svelte";
import { chatName } from "./notify";
import { loadAsideCompact, undoAsideCompact } from "./asideCompactView.svelte";

/** Re-read `chat`'s log wherever the window draws it. */
export async function reloadChat(chat: string): Promise<void> {
  // Item 1283: checked after the read, a refused one asked again (`reloadOpen`).
  if (app.activeSessionId === chat) await reloadOpen(chat);
  if (app.paneLogs[chat]) await loadPaneLog(chat);
}

let started = false;

/** Listen once for the window (every rail calls it; one toast per event, not one per rail). */
export function startAutoCompactNotices(): void {
  if (!started) {
    started = true;
    onCompactEvent((e) => {
      // Item 1113 (a): any compaction — his click, the clock's, the away
      // server's — puts the chat's hand-off card away.
      if (e.stage === "done") noteCompacted(e.chat);
      // Another chat than the open one is named (its title, cut to ~40 characters).
      const open = e.chat === app.activeSessionId;
      const meta = open ? null : app.sessions.find((s) => s.id === e.chat);
      const n = autoCompactNotice(e.stage, e.trigger, open ? null : chatName(meta?.title, meta?.first_user));
      if (!n) return;
      if (n.reload) void reloadChat(e.chat).catch(() => {});
      addToast(n.toast);
    });
    // Item 1113 (d): an Undo brings the full chat back, and its reading
    // with it: the card returns if that is past the mark (read as a rewind
    // is — never as away, so nothing is queued). The open chat is read
    // here; another chat at its next showing (the composer's `noteShown`).
    onCompactUndone((chat) => {
      if (chat === app.activeSessionId) noteRewound(chat, contextUsed(), app.connection?.contextLimit ?? null);
    });
  }
  void listenCompact();
  void listenAsideCompact();
  // Item 1271: the busy-stretch cards.
  void listenBusySwap();
  // Item 1299: a send waits while a compaction is being written.
  void listenCompactHold();
}

let asideListening = false;

/** Item 1265g: the clock compacted a pinned aside — one toast, with Undo (the aside's thread on screen does not
 *  change; only what its next message starts from). */
async function listenAsideCompact(): Promise<void> {
  if (asideListening) return;
  asideListening = true;
  try {
    await listen<{ chat: string; thread: string; stage: string; title?: string | null; trigger?: string | null }>("aside-compact", (e) => {
      const { chat, thread, stage, title, trigger } = e.payload;
      // Item 1297 (#7): the thread draws its compaction's divider and Summary — re-read it.
      void loadAsideCompact(chat, thread);
      const toast = asideCompactToast(stage, title, trigger);
      if (!toast) return;
      addToast(toast, {
        label: "Undo",
        run: () => undoAsideCompact(chat, thread),
      });
    });
  } catch {
    asideListening = false; // no Tauri (a test page): try again at the next start
  }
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

export const autoCompactDefaults = $state<{ on: boolean | null; floor: number | null; fable: number | null; sonnetNever: boolean | null }>({
  on: null,
  floor: null,
  fable: null,
  sonnetNever: null,
});

export async function loadAutoCompactDefault(): Promise<void> {
  try {
    const d = await api.autoCompactDefault();
    autoCompactDefaults.on = d.on;
    autoCompactDefaults.floor = d.floor;
    autoCompactDefaults.fable = d.fable_floor ?? null;
    autoCompactDefaults.sonnetNever = d.sonnet_never ?? null;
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
    autoCompactDefaults.fable = d.fable_floor ?? null;
    autoCompactDefaults.sonnetNever = d.sonnet_never ?? null;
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
