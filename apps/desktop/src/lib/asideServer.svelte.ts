/**
 * Item 1044's keeper: writes each chat's aside threads beside the chat on
 * disk when they change (after the window's own localStorage save, which
 * stays), migrates the threads localStorage already holds once at launch
 * (`asideServer.ts`), and reads a chat's threads back from disk when the
 * window holds none for it (a fresh store, another Mac's window). A
 * private chat's are never sent, and the service refuses them too.
 */
import * as api from "./api";
import { addToast, app, asideStash } from "./state.svelte";
import type { Aside } from "./state.svelte";
import { isPrivateChat } from "./asides";
import type { PastAside, PastMap } from "./asideHistory";
import { canonical, chatAsidesDoc, docHolds, loadMigrated, migrateAsides, parseDoc, saveMigrated, threadsOf } from "./asideServer";
import { foldAway, loadAwaySeen, parseAwayDoc, saveAwaySeen } from "./asideAway";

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

/** Item 1044, phase 2: the away server's exchange ids taken into each chat's threads (`asideAway.ts`). */
const awaySeen = typeof localStorage === "undefined" ? new Map<string, Set<string>>() : loadAwaySeen(localStorage);
const seenOf = (chat: string): string[] => [...(awaySeen.get(chat) ?? [])];
/** A chat's doc as it stands, the ids taken with it. */
const docOf = (chat: string, open: readonly Aside[], past: readonly PastAside[]) => chatAsidesDoc(open, past, seenOf(chat));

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
    // Item 1219: a chat this window has neither read nor written, with no open threads here, is read first — its
    // open threads may be on disk only (the window's store dropped them) and must not be written over. A failed
    // read writes nothing.
    if (!written.has(chat) && (open.get(chat)?.length ?? 0) === 0) {
      const got = await loadAsidesFromDisk(chat);
      // Read back (now `written`), threads arrived meanwhile, or a failed read: the next change writes it.
      if (got !== "none") continue;
    }
    const doc = docOf(chat, open.get(chat) ?? [], past[chat] ?? []);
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

/** Item 1165: `chat`'s open threads moved to another version of it — its doc
 *  on disk is written again (its open list empty, its past kept) on the next
 *  save, so a later open of it does not read the moved threads back. */
export function noteAsidesMovedOff(chat: string): void {
  written.set(chat, "\u0000moved");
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
      written.set(chat, canonical(docOf(chat, openMap().get(chat) ?? [], pastSource()[chat] ?? [])));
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
export async function loadAsidesFromDisk(chat: string): Promise<"kept" | "failed" | "none" | "read"> {
  if (skip(chat)) return "kept";
  const hasOpen = () => (app.activeSessionId === chat ? app.asides.length > 0 : (asideStash.get(chat)?.length ?? 0) > 0);
  // Item 1219: ~~a chat with past threads in this window was skipped~~ — the window's store drops whole chats past
  // its cap, so its open threads could be gone here while its past ones stayed; they were never read back, and the
  // next disk save wrote the doc with no open threads, losing them. The open threads come from disk whenever the
  // window holds none; the past ones only when it holds none of those either.
  if (hasOpen()) return "kept";
  let raw: unknown;
  try {
    raw = await api.loadChatAsides(chat);
  } catch {
    return "failed";
  }
  const doc = parseDoc(raw);
  if (!doc) return "failed";
  if (!docHolds(doc)) return "none";
  if (hasOpen()) return "kept";
  const { open: read, past } = threadsOf(doc);
  // A thread closed here since the doc was written (its uid among the window's past) stays closed.
  const closed = new Set((pastSource()[chat] ?? []).map((p) => (p.thread as { uid?: string }).uid).filter((u): u is string => !!u));
  const open = read.filter((a) => !a.uid || !closed.has(a.uid));
  // Item 1044, phase 2: a fresh window learns which away exchanges were taken before it.
  if (doc.awaySeen && doc.awaySeen.length > 0) {
    const seen = awaySeen.get(chat) ?? new Set<string>();
    for (const id of doc.awaySeen) seen.add(id);
    awaySeen.set(chat, seen);
    saveAwaySeen(awaySeen, localStorage);
  }
  written.set(chat, canonical(raw));
  if (open.length > 0) {
    if (app.activeSessionId === chat) {
      app.asides = open;
      app.aside = open[open.length - 1] ?? null;
    } else asideStash.set(chat, open);
  }
  if (past.length > 0 && (pastSource()[chat]?.length ?? 0) === 0) pastSink(chat, past);
  return "read";
}

// ---- Item 1044, phase 2: asides asked on the away server, folded in ----

let onFolded: () => void = () => {};
/** The window store's save, registered by `asides.svelte.ts` (which imports this file). */
export function setAwayFoldedHook(fn: () => void): void {
  onFolded = fn;
}

let folding: Promise<unknown> = Promise.resolve();

async function foldOne(chat: string): Promise<number> {
  if (skip(chat)) return 0;
  // The chat's own threads from disk first, when this window holds none for it (a fresh store, or a pull
  // that lands before the chat-open read): a fold into an empty list would otherwise be written over the
  // disk doc and drop the threads it holds. A no-op when the window has the chat's threads.
  await loadAsidesFromDisk(chat);
  let raw: unknown;
  try {
    raw = await api.loadAwayAsides(chat);
  } catch {
    return 0;
  }
  const doc = parseAwayDoc(raw);
  if (!doc || doc.threads.length === 0) return 0;
  const active = app.activeSessionId === chat;
  // The live list: the open chat's cards, else the chat's stashed threads.
  const list = active ? app.asides : (asideStash.get(chat) ?? []);
  const seen = awaySeen.get(chat) ?? new Set<string>();
  const before = seen.size;
  const got = foldAway(list, pastSource()[chat] ?? [], seen, doc);
  if (seen.size !== before) {
    awaySeen.set(chat, seen);
    saveAwaySeen(awaySeen, localStorage);
  }
  if (got.added === 0) return 0;
  if (active) app.aside = app.asides[app.asides.length - 1] ?? null;
  else asideStash.set(chat, list);
  onFolded();
  return got.added;
}

/**
 * Fold the away server's aside exchanges for `chats` into this window's
 * threads (`asideAway.ts`), one chat at a time; the window's own save and
 * the disk copy follow. Says so once when any came. Returns how many
 * exchanges were added.
 */
export function foldAwayAsides(chats: readonly string[], say = true): Promise<number> {
  const run = async (): Promise<number> => {
    if (migration) await migration;
    let n = 0;
    for (const chat of new Set(chats)) n += await foldOne(chat);
    if (n > 0 && say) addToast(n === 1 ? "An aside asked on the away server came down — it is with this Mac's asides now." : `${n} aside answers asked on the away server came down — they are with this Mac's asides now.`);
    return n;
  };
  const next = folding.then(run, run);
  folding = next.catch(() => 0);
  return next;
}
