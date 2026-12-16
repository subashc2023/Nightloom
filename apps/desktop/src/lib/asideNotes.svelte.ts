/**
 * The aside changes waiting for each chat's next message (nightshift item
 * 775) — `asideNotes.ts` has the design and the pure part. Kept in
 * localStorage, so a relaunch between the aside and his next message
 * loses nothing; a private (incognito or ephemeral) chat's are kept for
 * the window only, as its asides are (blocker 217).
 */
import { loadNotes, noteText, questionHead, saveNotes, type AsideChange, type PendingAsideNote } from "./asideNotes";
import {
  addShared,
  dropShared,
  loadPrefs,
  loadShared,
  markTold,
  asideRecipient,
  pendingFor,
  pendingForAside,
  prune,
  savePrefs,
  saveShared,
  setSharing,
  sourceWords,
  type PendingShared,
  type SharedNote,
  type SharePrefs,
} from "./sharedChanges";

function store(): Storage | null {
  return typeof localStorage === "undefined" ? null : localStorage;
}

/** By chat id; reactive, so the aside's line follows a send. */
export const pendingNotes: Record<string, PendingAsideNote[]> = $state(loadNotes(store() ?? { getItem: () => null }));

let skipChat: (chat: string) => boolean = () => false;
/** Which chats are private (set by the state module, which knows the sessions). */
export function setNoteSkip(fn: (chat: string) => boolean): void {
  skipChat = fn;
}

let memoryProject: (folder: string) => string | null = () => null;
/** Item 1292b: which project a Claude Code memory folder is (set by the
 *  state module, which knows the projects); none → its changes are not shared. */
export function setMemoryProject(fn: (folder: string) => string | null): void {
  memoryProject = fn;
}

function save(): void {
  const s = store();
  if (s) saveNotes($state.snapshot(pendingNotes), s, skipChat);
}

/** An aside's answer came back having changed files: they wait for `chat`'s next message. */
export function addAsideNote(chat: string, id: string, question: string, changes: AsideChange[], at = Date.now()): void {
  if (!chat || changes.length === 0) return;
  // A new list goes in whole: `??=` would hand back the raw array, not the
  // state's proxy, and a push onto it is never seen.
  const list = pendingNotes[chat] ?? [];
  const note = { id, question, changes: changes.map((c) => ({ ...c })), at };
  pendingNotes[chat] = [...list.filter((n) => n.id !== id), note];
  save();
}

/** Item 1292: other chats' changes, by project (`sharedChanges.ts`). */
export const shared: { notes: SharedNote[]; prefs: SharePrefs } = $state({
  notes: prune(loadShared(store() ?? { getItem: () => null }), Date.now()),
  prefs: loadPrefs(store() ?? { getItem: () => null }),
});

function saveSharedNow(): void {
  const s = store();
  if (!s) return;
  saveShared($state.snapshot(shared.notes) as SharedNote[], s);
  savePrefs($state.snapshot(shared.prefs) as SharePrefs, s);
}

/** A chat's turn or aside changed files: kept for its project's other chats
 *  (item 1292b: its global files for every chat, project or none; a
 *  project's memory files for that project's chats only).
 *  A private chat's are never shared (its own asides' notes stay its own). */
export function addSharedChange(
  project: string | null,
  source: string,
  sourceName: string,
  aside: boolean,
  changes: AsideChange[],
  id = `${source}:${aside ? "aside" : "turn"}:${Date.now()}`,
  at = Date.now(),
): void {
  if (!source || changes.length === 0 || skipChat(source)) return;
  shared.notes = addShared(prune(shared.notes, at), { id, project, source, sourceName, aside, changes, at }, memoryProject);
  saveSharedNow();
}

/** What `chat` would hear with its next message: its asides' notes, then other chats'. */
export function pendingForChat(chat: string | null, project: string | null): { own: PendingAsideNote[]; others: PendingShared[] } {
  return {
    own: chat ? (pendingNotes[chat] ?? []) : [],
    others: pendingFor(shared.notes, shared.prefs, chat, project, Date.now()),
  };
}

/** His × on one pending change: never carried by `chat`'s next message. */
export function dropPendingChange(chat: string, kind: "own" | "shared", id: string, path: string): void {
  if (kind === "shared") {
    shared.notes = dropShared(shared.notes, chat, id, path);
    saveSharedNow();
    return;
  }
  const list = pendingNotes[chat];
  if (!list) return;
  const next = list
    .map((n) => (n.id === id ? { ...n, changes: n.changes.filter((c) => c.path !== path) } : n))
    .filter((n) => n.changes.length > 0);
  if (next.length > 0) pendingNotes[chat] = next;
  else delete pendingNotes[chat];
  save();
}

/** Item 1292: what an aside thread (`uid`; null for a new thread's first
 *  question) of `chat` would hear with its next question. */
export function pendingForAsideThread(chat: string | null, project: string | null, uid: string | null, since: number): PendingShared[] {
  return pendingForAside(shared.notes, shared.prefs, chat, project, uid ? asideRecipient(uid) : null, since, Date.now());
}

/** The block an aside's question ends with (on the wire only) and the
 *  changes it carries; `giveBack` when nothing was asked. */
export function takeAsideShared(
  chat: string | null,
  project: string | null,
  uid: string | null,
  since: number,
): { text: string; ids: string[] } | null {
  const others = pendingForAsideThread(chat, project, uid, since);
  if (others.length === 0) return null;
  const ids = others.map((o) => o.note.id);
  if (uid) {
    shared.notes = markTold(shared.notes, asideRecipient(uid), ids);
    saveSharedNow();
  }
  return { text: noteText([], others.map((o) => ({ from: sourceWords(o.note), changes: o.changes }))), ids };
}

/** A new thread's first question carried `ids`: its own key heard them. */
export function markAsideTold(uid: string, ids: readonly string[], told = true): void {
  if (ids.length === 0) return;
  shared.notes = markTold(shared.notes, asideRecipient(uid), ids, told);
  saveSharedNow();
}

/** One pending change as the strips list it (Mac and phone): its source,
 *  its file, and what its × drops. */
export interface PendingRow {
  kind: "own" | "shared";
  /** Whose next message it rides: the chat, or `aside:<uid>`. */
  recipient: string;
  id: string;
  from: string;
  path: string;
}

/** Every pending change for `chat`'s next message, or (with `aside`) for
 *  that thread's next question. */
export function pendingRows(chat: string, project: string | null, aside: { uid: string; since: number } | null = null): PendingRow[] {
  const out: PendingRow[] = [];
  if (aside) {
    const recipient = asideRecipient(aside.uid);
    for (const o of pendingForAsideThread(chat, project, aside.uid, aside.since))
      for (const c of o.changes) out.push({ kind: "shared", recipient, id: o.note.id, from: sourceWords(o.note), path: c.path });
    return out;
  }
  const p = pendingForChat(chat, project);
  for (const n of p.own) for (const c of n.changes) out.push({ kind: "own", recipient: chat, id: n.id, from: `aside "${questionHead(n.question)}"`, path: c.path });
  for (const o of p.others) for (const c of o.changes) out.push({ kind: "shared", recipient: chat, id: o.note.id, from: sourceWords(o.note), path: c.path });
  return out;
}

/** The per-chat switch: whether `chat` hears other chats' changes (on by default). */
export function hearsOthers(chat: string | null): boolean {
  return !chat || !shared.prefs.off.includes(chat);
}

export function setHearsOthers(chat: string, on: boolean): void {
  shared.prefs = setSharing(shared.prefs, chat, on, Date.now());
  saveSharedNow();
}

/** The block for `chat`'s message now going out, and the notes it carries
 *  (taken off the pending list; `restoreAsideNotes` puts them back when
 *  nothing was sent). Null when no aside of it changed anything and (item
 *  1292) no other chat of `project` did. */
export function takeAsideNote(
  chat: string | null,
  project: string | null = null,
): { text: string; notes: PendingAsideNote[]; shared: string[] } | null {
  if (!chat) return null;
  const notes = pendingNotes[chat] ?? [];
  const others = pendingFor(shared.notes, shared.prefs, chat, project, Date.now());
  if (notes.length === 0 && others.length === 0) return null;
  const text = noteText(
    notes,
    others.map((o) => ({ from: sourceWords(o.note), changes: o.changes })),
  );
  const taken = $state.snapshot(notes) as PendingAsideNote[];
  const ids = others.map((o) => o.note.id);
  if (notes.length > 0) {
    delete pendingNotes[chat];
    save();
  }
  if (ids.length > 0) {
    shared.notes = markTold(shared.notes, chat, ids);
    saveSharedNow();
  }
  return text ? { text, notes: taken, shared: ids } : null;
}

/** A send refused before anything went: its notes wait again, ahead of any newer. */
export function restoreAsideNotes(chat: string, notes: PendingAsideNote[], sharedIds: readonly string[] = []): void {
  if (sharedIds.length > 0) {
    shared.notes = markTold(shared.notes, chat, sharedIds, false);
    saveSharedNow();
  }
  if (notes.length === 0) return;
  const newer = (pendingNotes[chat] ?? []).filter((n) => !notes.some((m) => m.id === n.id));
  pendingNotes[chat] = [...notes, ...newer];
  save();
}

/** Whether an exchange's changes still wait for the main chat's next
 *  message (else they went out in one). Any chat: a tab may show a thread
 *  of a chat not open. */
export function noteWaiting(id: string): boolean {
  return Object.values(pendingNotes).some((list) => list.some((n) => n.id === id));
}
