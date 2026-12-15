/**
 * Item 1292 (2026-12-15): chats hear other chats' file changes — the pure
 * part. His words: "maybe the solution is to have sharing as a default and
 * u can choose ont to share w a chat the updates if theyre not relevan",
 * and "sh be easy to jus like not share one specific change tho".
 *
 * When a chat's turn or one of its asides changes files (`chat-changes`,
 * an aside's `changes`), the change is kept under its project (blocker
 * 2717: the same project only). Every other chat of that project hears it
 * in the end-of-next-message note item 775 built (`asideNotes.ts`), each
 * row naming the chat it came from — past the cached prefix, as 775's.
 * Per chat: a switch turns it off ("Don't share other chats' changes with
 * this chat"), and any one pending change can be dropped (its ×) before
 * the next message carries it. A chat never hears its own changes here:
 * its own asides' reach it through 775's notes, its own turns it made.
 */
import { cleanChanges, type AsideChange } from "./asideNotes";

/** One chat's (or one of its asides') changes, kept under its project. */
export interface SharedNote {
  id: string;
  project: string;
  /** The chat that made them (an aside's: its chat). */
  source: string;
  /** That chat's name when they were made. */
  sourceName: string;
  /** Made by an aside of `source`, not its own turn. */
  aside: boolean;
  changes: AsideChange[];
  /** When (ms epoch). */
  at: number;
  /** Chats whose message already carried it. */
  told: string[];
  /** Per chat, the paths he dropped from its next message. */
  dropped: Record<string, string[]>;
}

/** Per-chat choices: chats that hear nothing, and when each was turned back on. */
export interface SharePrefs {
  off: string[];
  since: Record<string, number>;
}

/** One pending row for a chat: a note and the changes still going. */
export interface PendingShared {
  note: SharedNote;
  changes: AsideChange[];
}

export const SHARED_KEY = "nightloom.sharedChanges";
export const PREFS_KEY = "nightloom.sharedChangesPrefs";
/** A change older than this is never carried (and is let go from the store). */
export const KEEP_MS = 7 * 24 * 3600 * 1000;

/** A change kept for `project`'s other chats; none kept with no project or no changes. */
export function addShared(
  notes: readonly SharedNote[],
  n: { id: string; project: string | null; source: string; sourceName: string; aside: boolean; changes: AsideChange[]; at: number },
): SharedNote[] {
  if (!n.project || !n.source || n.changes.length === 0) return [...notes];
  const note: SharedNote = {
    id: n.id,
    project: n.project,
    source: n.source,
    sourceName: n.sourceName,
    aside: n.aside,
    changes: n.changes.map((c) => ({ ...c })),
    at: n.at,
    told: [],
    dropped: {},
  };
  return [...notes.filter((x) => x.id !== n.id), note];
}

/** Whether the switch for `chat` is on (sharing is on by default). */
export function sharingOn(prefs: SharePrefs, chat: string): boolean {
  return !prefs.off.includes(chat);
}

/** Flip `chat`'s switch; turning it back on hears only what comes after. */
export function setSharing(prefs: SharePrefs, chat: string, on: boolean, now: number): SharePrefs {
  const off = prefs.off.filter((c) => c !== chat);
  const since = { ...prefs.since };
  if (on) {
    if (prefs.off.includes(chat)) since[chat] = now;
  } else off.push(chat);
  return { off, since };
}

/** What `chat` (in `project`) would hear with its next message, oldest first. */
export function pendingFor(
  notes: readonly SharedNote[],
  prefs: SharePrefs,
  chat: string | null,
  project: string | null,
  now: number,
): PendingShared[] {
  if (!chat || !project || !sharingOn(prefs, chat)) return [];
  const since = prefs.since[chat] ?? 0;
  const out: PendingShared[] = [];
  for (const note of notes) {
    if (note.project !== project || note.source === chat || note.told.includes(chat)) continue;
    if (note.at < since || now - note.at > KEEP_MS) continue;
    const dropped = note.dropped[chat] ?? [];
    const changes = note.changes.filter((c) => !dropped.includes(c.path));
    if (changes.length > 0) out.push({ note, changes });
  }
  return out.sort((a, b) => a.note.at - b.note.at);
}

/** An aside thread's own key as a recipient (item 1292). */
export function asideRecipient(uid: string): string {
  return `aside:${uid}`;
}

/** What an aside of `chat` would hear with its next question: changes made
 *  since the thread began (`since`) that it has not heard, and older ones
 *  its chat had not heard either when it branched (so the fork never knew).
 *  `key` null: a new thread's first question (only the chat's unheard ones).
 *  The chat's switch covers its asides. */
export function pendingForAside(
  notes: readonly SharedNote[],
  prefs: SharePrefs,
  chat: string | null,
  project: string | null,
  key: string | null,
  since: number,
  now: number,
): PendingShared[] {
  if (!chat || !project || !sharingOn(prefs, chat)) return [];
  const out: PendingShared[] = [];
  for (const note of notes) {
    if (note.project !== project || note.source === chat || now - note.at > KEEP_MS) continue;
    if (key && note.told.includes(key)) continue;
    if (!(key && note.at >= since) && note.told.includes(chat)) continue;
    if (note.at < (prefs.since[chat] ?? 0)) continue;
    const dropped = [...(key ? (note.dropped[key] ?? []) : []), ...(note.dropped[chat] ?? [])];
    const changes = note.changes.filter((c) => !dropped.includes(c.path));
    if (changes.length > 0) out.push({ note, changes });
  }
  return out.sort((a, b) => a.note.at - b.note.at);
}

/** Mark `ids` as carried by `chat`'s message (or, `told` false, give them back). */
export function markTold(notes: readonly SharedNote[], chat: string, ids: readonly string[], told = true): SharedNote[] {
  return notes.map((n) => {
    if (!ids.includes(n.id)) return n;
    const rest = n.told.filter((c) => c !== chat);
    return { ...n, told: told ? [...rest, chat] : rest };
  });
}

/** Drop one change (by path) from `chat`'s next message; other chats still hear it. */
export function dropShared(notes: readonly SharedNote[], chat: string, id: string, path: string): SharedNote[] {
  return notes.map((n) => {
    if (n.id !== id) return n;
    const had = n.dropped[chat] ?? [];
    return had.includes(path) ? n : { ...n, dropped: { ...n.dropped, [chat]: [...had, path] } };
  });
}

/** Who made a change, as the note and the strip word it. */
export function sourceWords(note: Pick<SharedNote, "sourceName" | "aside">): string {
  const name = note.sourceName.trim() || "another chat";
  return note.aside ? `an aside of chat "${name}"` : `chat "${name}"`;
}

/** Let go of changes past `KEEP_MS`. */
export function prune(notes: readonly SharedNote[], now: number): SharedNote[] {
  return notes.filter((n) => now - n.at <= KEEP_MS);
}

export function loadShared(storage: Pick<Storage, "getItem">): SharedNote[] {
  try {
    const raw = storage.getItem(SHARED_KEY);
    const v = raw ? (JSON.parse(raw) as unknown) : null;
    if (!Array.isArray(v)) return [];
    const out: SharedNote[] = [];
    for (const x of v as Record<string, unknown>[]) {
      if (x === null || typeof x !== "object") continue;
      const changes = cleanChanges(x.changes);
      if (typeof x.id !== "string" || typeof x.project !== "string" || typeof x.source !== "string" || changes.length === 0) continue;
      const strs = (y: unknown) => (Array.isArray(y) ? y.filter((s): s is string => typeof s === "string") : []);
      const dropped: Record<string, string[]> = {};
      if (x.dropped && typeof x.dropped === "object")
        for (const [k, d] of Object.entries(x.dropped as Record<string, unknown>)) dropped[k] = strs(d);
      out.push({
        id: x.id,
        project: x.project,
        source: x.source,
        sourceName: typeof x.sourceName === "string" ? x.sourceName : "",
        aside: x.aside === true,
        changes,
        at: typeof x.at === "number" ? x.at : 0,
        told: strs(x.told),
        dropped,
      });
    }
    return out;
  } catch {
    return [];
  }
}

export function saveShared(notes: readonly SharedNote[], storage: Pick<Storage, "setItem" | "removeItem">): void {
  try {
    if (notes.length === 0) storage.removeItem(SHARED_KEY);
    else storage.setItem(SHARED_KEY, JSON.stringify(notes));
  } catch {
    // Full or refused: kept in memory for the window.
  }
}

export function loadPrefs(storage: Pick<Storage, "getItem">): SharePrefs {
  try {
    const v = JSON.parse(storage.getItem(PREFS_KEY) ?? "null") as Partial<SharePrefs> | null;
    const off = Array.isArray(v?.off) ? v.off.filter((s): s is string => typeof s === "string") : [];
    const since: Record<string, number> = {};
    if (v?.since && typeof v.since === "object")
      for (const [k, t] of Object.entries(v.since)) if (typeof t === "number") since[k] = t;
    return { off, since };
  } catch {
    return { off: [], since: {} };
  }
}

export function savePrefs(prefs: SharePrefs, storage: Pick<Storage, "setItem">): void {
  try {
    storage.setItem(PREFS_KEY, JSON.stringify(prefs));
  } catch {
    // Kept for the window.
  }
}
