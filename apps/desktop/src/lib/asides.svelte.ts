/**
 * The aside threads' keeper (nightshift backlog 137): watches the open
 * chat's card and writes every chat's thread to localStorage, debounced,
 * the way `drafts.svelte.ts` writes the drafts. `asides.ts` is the pure
 * part; `state.svelte.ts` holds the map (`asideStash`, loaded from the
 * store at launch) and the cards (~~`app.aside`~~ `app.asides`, a list
 * since backlog 176). Imported for its effect —
 * from `Transcript.svelte`, which every window loads.
 *
 * An incognito or ephemeral chat's threads are not written (blocker 217):
 * the open chat's mode is recorded while it is open (`markOpenChat`) and
 * every save skips a private chat, so one stored before the rule goes at
 * the next save. The stash itself keeps them for the window.
 */
import { untrack } from "svelte";
import { app, asideStash, chatMode } from "./state.svelte";
import { adoptVersionAsides } from "./state/asides.svelte";
import type { Aside } from "./state.svelte";
import { asideDraftKey, cleanAsideName, isPrivateChat, markChatMode, saveAsides, setAsideHeld } from "./asides";
import { drafts } from "./drafts.svelte";
import { initAwayPending, setChatSent, setMemoryProject, setNoteSkip, setSourceNamer } from "./asideNotes.svelte";
import { liveSource, projectForMemory } from "./sharedChanges";
import { setDismissSkip } from "./askDismiss.svelte";
import { chatOfDismissKey } from "./askDismiss";
import { foldAwayAsides, loadAsidesFromDisk, migrateAsidesToDisk, scheduleAsideDiskSave, setAwayFoldedHook } from "./asideServer.svelte";
import { listen } from "@tauri-apps/api/event";

// Item 775: a private chat's pending aside notes are kept for the window only.
setNoteSkip((chat) => isPrivateChat(chat, app.sessions));
// Item 1292b: a project's memory folder → that project, for its chats only.
setMemoryProject((folder) => projectForMemory(app.projects, folder));
// Item 1339: a change's source chat by what it is called now (its tab's title), or "a deleted chat".
setSourceNamer((source, project) => liveSource(source, project, { sessions: app.sessions, running: app.background, listed: app.project?.id ?? null }));
setChatSent((chat) => {
  const s = app.sessions.find((x) => x.id === chat);
  return !s || s.user_turns > 0 || !!s.last_message;
});
// Item 1032: and its dismissed question cards (item 1054: its asides' too).
setDismissSkip((key) => isPrivateChat(chatOfDismissKey(key), app.sessions));

// Backlog 283: a thread's composer keeps its chips and held messages in
// the drafts store; a draft card holding only those is still his.
setAsideHeld((a) => {
  const d = drafts[asideDraftKey(a)];
  return d !== undefined && (d.attachments.length > 0 || d.queue.length > 0);
});

/** Record the open chat's mode. Its log and its id change together in
 *  every opener, so the pair read here belongs to one chat. */
function markOpenChat(): void {
  const id = app.activeSessionId;
  if (id !== null) markChatMode(id, chatMode(app.events));
}

const SAVE_DELAY_MS = 400;
let timer: ReturnType<typeof setTimeout> | null = null;

/** Every thread as it stands: the stash, with the open chat's cards over
 *  its entry (the cards are the live copies; none means all dismissed). */
export function flushAsides(): void {
  if (timer !== null) clearTimeout(timer);
  timer = null;
  if (typeof localStorage === "undefined") return;
  markOpenChat();
  const map = new Map(asideStash);
  const id = app.activeSessionId;
  if (id !== null) {
    if (app.asides.length > 0) map.set(id, app.asides);
    else map.delete(id);
  }
  saveAsides(map, localStorage, (chat) => isPrivateChat(chat, app.sessions));
  // Item 1044: and beside each chat on disk, for the away server.
  scheduleAsideDiskSave();
}

function schedule(): void {
  if (timer !== null) clearTimeout(timer);
  timer = setTimeout(flushAsides, SAVE_DELAY_MS);
}

/**
 * A save for a change the effect below cannot see (nightshift backlog 238):
 * text typed in the composer of an aside tab whose chat is not the open
 * one lands on a stashed thread, and the effect watches only the open
 * chat's cards. Debounced with the rest.
 */
export function scheduleAsideSave(): void {
  schedule();
}

/**
 * Bumped when a thread changes where no reactive read would see it (item
 * 265): a stashed chat's threads sit in a plain map, so the sidebar's
 * list of another chat's asides reads this too, and a rename or a close
 * there redraws it.
 */
export const asideTick = $state({ n: 0 });

/** Name a thread (item 265); an empty or blank name clears it, and the
 *  thread is called by its first question again. Written with the thread,
 *  so it survives a relaunch. */
export function renameAside(a: Aside, name: string): void {
  const n = cleanAsideName(name);
  if (n === null) delete a.name;
  else a.name = n;
  asideTick.n++;
  schedule();
}

if (typeof window !== "undefined") {
  $effect.root(() => {
    $effect(() => {
      // Read what a save depends on, so a delta, an answer landing, a
      // cancel, a dismiss and a chat switch each schedule one.
      // The chat's mode is recorded while it is open (blocker 217), and a
      // listing refresh saves again so a private chat's old entry goes.
      void app.activeSessionId;
      void app.sessions;
      untrack(markOpenChat);
      for (const a of app.asides) {
        void a.draft;
        // Unsent text (backlog 228): each keystroke schedules the
        // debounced save, as a composer draft's does.
        void a.unsent;
        void a.name;
        // A fold's stage and text (backlog 282), his edit included.
        void a.fold?.stage;
        void a.fold?.text;
        void a.fold?.editing;
        void a.foldedInto?.length;
        // His model / effort picks (backlog 283).
        void a.model;
        void a.effort;
        void a.uid;
        // Item 734: where he moved the card, written with the thread.
        void a.moved;
        // Item 735: minimized, and its new-reply dot.
        void a.minimized;
        void a.newReply;
        for (const t of a.turns) {
          void t.partial;
          void t.answer;
          void t.error;
          void t.cancelled;
        }
      }
      untrack(schedule);
    });
  });
  window.addEventListener("pagehide", flushAsides);
  // Item 1044: once the chat list is in (a private chat is known by its
  // row), the window's stored threads go to disk once, read back equal.
  $effect.root(() => {
    $effect(() => {
      if (app.sessions.length === 0) return;
      untrack(() => void migrateAsidesToDisk());
    });
    // A chat opened with no threads here: its threads from disk, if any.
    $effect(() => {
      const id = app.activeSessionId;
      // Item 1044, phase 2: then what the phone asked of it on the away server, if the sync brought any.
      if (id !== null && app.sessions.length > 0)
        untrack(
          () =>
            void migrateAsidesToDisk()
              .then(() => loadAsidesFromDisk(id))
              .then(() => foldAwayAsides([id], false)),
        );
    });
  });
  // Item 1165: asides left on another version of the open chat (an edit's or a
  // Fork's parent no tab shows now) come to it — on the edit, and at launch for
  // threads left behind before this fix — so their Send is not greyed for good.
  $effect.root(() => {
    $effect(() => {
      void app.activeSessionId;
      void app.sessions;
      void asideTick.n;
      for (const p of app.tabs.panes) for (const t of p.tabs) void (t.content.kind === "chat" ? t.content.session : null);
      untrack(adoptVersionAsides);
    });
  });
  // Item 1315: the change strip's events from Away (his ×, the phone's sends).
  initAwayPending();
  // Item 1044, phase 2: a sync pass brought aside exchanges down for these chats.
  setAwayFoldedHook(schedule);
  void listen<{ chats: string[] }>("away-asides", (e) => {
    const chats = Array.isArray(e.payload?.chats) ? e.payload.chats.filter((c): c is string => typeof c === "string") : [];
    if (chats.length > 0) void foldAwayAsides(chats);
  }).catch(() => {});
}
