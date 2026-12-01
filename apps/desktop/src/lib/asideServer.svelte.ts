/**
 * Item 1044's keeper: writes each chat's aside threads beside the chat on
 * disk when they change (after the window's own localStorage save, which
 * stays), migrates the threads localStorage already holds once at launch
 * (`asideServer.ts`), and reads a chat's threads back from disk when the
 * window holds none for it (a fresh store, another Mac's window). A
 * private chat's are never sent, and the service refuses them too.
 */
import * as api from "./api";
import { app, asideStash } from "./state.svelte";
import type { Aside } from "./state.svelte";
import { isPrivateChat } from "./asides";
import type { PastAside, PastMap } from "./asideHistory";
import { canonical, chatAsidesDoc, docHolds, loadMigrated, migrateAsides, parseDoc, saveMigrated, threadsOf } from "./asideServer";

/** The closed threads' store (`asideHistory.svelte.ts` registers it, so
 *  this file does not import that one, which imports the state). */
let pastSource: () => PastMap = () => ({});
let pastSink: (chat: string, past: PastAside[]) => void = () => {};
export function setPastHooks(source: () => PastMap, sink: (chat: string, past: PastAside[]) => void): void {
  pastSource = source;
  pastSink = sink;
}

/** What was last written (or read back equal) per chat, canonical. */
const written = new Map<string, string>();
let migration: Promise<void> | null = null;
const DELAY_MS = 600;
let timer: ReturnType<typeof setTimeout> | null = null;
let writing: Promise<void> = Promise.resolve();

const skip = (chat: string): boolean => isPrivateChat(chat, app.sessions);

/** Every chat's open threads as they stand: the stash, with the open
 *  chat's cards over its entry (as `flushAsides` builds it). */
function openMap(): Map<string, readonly Aside[]> {
  const map = new Map<string, readonly Aside[]>(asideStash);
  const id = app.activeSessionId;
  if (id !== null) {
    if (app.asides.length > 0) map.set(id, app.asides);
    else map.delete(id);
  }
  return map;
}

async function writeChanged(): Promise<void> {
  if (migration) await migration;
  const open = openMap();
  const past = pastSource();
  const chats = new Set<string>([...open.keys(), ...Object.keys(past), ...written.keys()]);
  for (const chat of chats) {
    if (skip(chat)) continue;
    const doc = chatAsidesDoc(open.get(chat) ?? [], past[chat] ?? []);
    const c = canonical(doc);
    if (written.get(chat) === c) continue;
    // A chat never written with nothing in it has nothing to say on disk.
    if (!docHolds(doc) && !written.has(chat)) continue;
    try {
      await api.saveChatAsides(chat, doc);
      written.set(chat, c);
    } catch {
      // The window's own store still holds it; the next change tries again.
    }
  }
}

/** Write what changed, debounced; called after each localStorage save. */
export function scheduleAsideDiskSave(): void {
  if (typeof window === "undefined") return;
  if (timer !== null) clearTimeout(timer);
  timer = setTimeout(() => {
    timer = null;
    writing = writing.then(writeChanged, writeChanged);
  }, DELAY_MS);
}

/** The launch's one-time migration (from the window's store to disk). */
export function migrateAsidesToDisk(): Promise<void> {
  if (migration) return migration;
  migration = (async () => {
    const done = loadMigrated(localStorage);
    const report = await migrateAsides(
      openMap(),
      pastSource(),
      {
        read: (chat) => api.loadChatAsides(chat),
        write: async (chat, doc) => {
          await api.saveChatAsides(chat, doc);
        },
      },
      done,
      skip,
    );
    for (const chat of report.migrated) {
      done.add(chat);
      written.set(chat, canonical(chatAsidesDoc(openMap().get(chat) ?? [], pastSource()[chat] ?? [])));
    }
    if (report.migrated.length > 0) saveMigrated(done, localStorage);
  })().catch(() => {});
  return migration;
}

/**
 * A chat opened with no threads in this window: its threads from disk, if
 * any, put in — only while the window still holds none for it (anything he
 * opened meanwhile wins; nothing is merged over it).
 */
export async function loadAsidesFromDisk(chat: string): Promise<void> {
  if (skip(chat)) return;
  const hasOpen = () => (app.activeSessionId === chat ? app.asides.length > 0 : (asideStash.get(chat)?.length ?? 0) > 0);
  if (hasOpen() || (pastSource()[chat]?.length ?? 0) > 0) return;
  let raw: unknown;
  try {
    raw = await api.loadChatAsides(chat);
  } catch {
    return;
  }
  const doc = parseDoc(raw);
  if (!doc || !docHolds(doc)) return;
  if (hasOpen() || (pastSource()[chat]?.length ?? 0) > 0) return;
  const { open, past } = threadsOf(doc);
  written.set(chat, canonical(raw));
  if (open.length > 0) {
    if (app.activeSessionId === chat) {
      app.asides = open;
      app.aside = open[open.length - 1] ?? null;
    } else asideStash.set(chat, open);
  }
  if (past.length > 0) pastSink(chat, past);
}
