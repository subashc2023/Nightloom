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
 *
 * Item 1292b (blocker 2717, his words: "def same project. but if it's
 * about like global memory surely it sh be all proejcts right?"): a change
 * to a global file outside any project — `~/.claude/CLAUDE.md`, the
 * practices (the backend marks it `global`) — is kept apart under
 * `GLOBAL_PROJECT`, and every chat hears it, in every project or none,
 * with the same switch and ×. A project's Claude Code memory
 * (`~/.claude/projects/<folder>/memory/**`, marked `memory: <folder>`) is
 * that project's alone: kept under the project whose folder it is (from
 * whichever chat wrote it), and dropped when no project maps to it — a
 * private project's memory never reaches unrelated chats.
 */
import { cleanChanges, type AsideChange } from "./asideNotes";
import { chatLabel, nameLine } from "./chatLabel";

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

/** Item 1292b: the "project" global changes are kept under — every chat's. */
export const GLOBAL_PROJECT = "*global*";
/** A global note's id beside its project note's. */
export const GLOBAL_SUFFIX = ":global";

/** Whether `note` reaches a chat of `project` (its own, or a global one). */
function reaches(note: Pick<SharedNote, "project">, project: string | null): boolean {
  return note.project === GLOBAL_PROJECT || (!!project && note.project === project);
}

/** Item 1292b: the folder Claude Code keeps a project's memory under
 *  (`~/.claude/projects/<folder>/memory`): its path, each character that is
 *  not a letter or digit a `-`. */
export function memoryFolder(root: string): string {
  const r = root.length > 1 ? root.replace(/\/+$/, "") : root;
  return r.replace(/[^A-Za-z0-9]/g, "-");
}

/** The one project whose root is memory folder `folder`; null when none, or
 *  when the lossy encoding makes two or more match (1292b review must-fix:
 *  "/a/b-c" and "/a/b/c" share a folder — guessing could leak one
 *  project's memory into the other's chats). */
export function projectForMemory(projects: readonly { id: string; root: string | null }[], folder: string): string | null {
  const hits = projects.filter((p) => !!p.root && memoryFolder(p.root) === folder);
  return hits.length === 1 ? hits[0].id : null;
}

/** A change kept for `project`'s other chats, and (item 1292b) its global
 *  files for every chat as a note of their own (`id` + `GLOBAL_SUFFIX`),
 *  and its project-memory files for the project `memoryProject` maps their
 *  folder to (the source's own project: in its note; another: a note
 *  `id:mem:<project>` under it; none: not kept). Project files are kept
 *  only with a project, nothing with no changes. */
export function addShared(
  notes: readonly SharedNote[],
  n: { id: string; project: string | null; source: string; sourceName: string; aside: boolean; changes: AsideChange[]; at: number },
  memoryProject: (folder: string) => string | null = () => null,
): SharedNote[] {
  if (!n.source || n.changes.length === 0) return [...notes];
  const make = (id: string, project: string, changes: AsideChange[]): SharedNote => ({
    id,
    project,
    source: n.source,
    sourceName: n.sourceName,
    aside: n.aside,
    changes: changes.map((c) => ({ ...c })),
    at: n.at,
    told: [],
    dropped: {},
  });
  const global = n.changes.filter((c) => c.global);
  const local = n.changes.filter((c) => !c.global && !c.memory);
  const elsewhere = new Map<string, AsideChange[]>();
  for (const c of n.changes) {
    if (c.global || !c.memory) continue;
    const pid = memoryProject(c.memory);
    if (!pid) continue;
    if (pid === n.project) local.push(c);
    else elsewhere.set(pid, [...(elsewhere.get(pid) ?? []), c]);
  }
  const made: SharedNote[] = [];
  if (n.project && local.length > 0) made.push(make(n.id, n.project, local));
  for (const [pid, cs] of elsewhere) made.push(make(`${n.id}:mem:${pid}`, pid, cs));
  if (global.length > 0) made.push(make(n.id + GLOBAL_SUFFIX, GLOBAL_PROJECT, global));
  if (made.length === 0) return [...notes];
  const ids = made.map((m) => m.id);
  return [...notes.filter((x) => !ids.includes(x.id)), ...made];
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

/** What `chat` (in `project`; global changes reach it in any project or
 *  none) would hear with its next message, oldest first. */
export function pendingFor(
  notes: readonly SharedNote[],
  prefs: SharePrefs,
  chat: string | null,
  project: string | null,
  now: number,
): PendingShared[] {
  if (!chat || !sharingOn(prefs, chat)) return [];
  const since = prefs.since[chat] ?? 0;
  const out: PendingShared[] = [];
  for (const note of notes) {
    if (!reaches(note, project) || note.source === chat || note.told.includes(chat)) continue;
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
  if (!chat || !sharingOn(prefs, chat)) return [];
  const out: PendingShared[] = [];
  for (const note of notes) {
    if (!reaches(note, project) || note.source === chat || now - note.at > KEEP_MS) continue;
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

/**
 * Item 1339: the source chat as it is called NOW — `{ name }` its tab's
 * title (a rename since is followed), `"deleted"` when the chat is gone,
 * null when this window cannot tell (another project's chat): then the
 * name it had when the change was made. His words: "neither of these even
 * exists ... There is no chat name that in the project" — the snapshot was
 * a new chat's first-message text, or "" drawn as "another chat".
 */
export type SourceNow = { name: string } | "deleted" | null;

/**
 * Item 1339: what chat `source` (a change of `project`) is called now, from
 * the window's listing: its tab's title; a running chat not yet listed by
 * its run's name; `"deleted"` only when the listing is that project's own
 * (`listed`) and loaded and the chat is in neither; else null (not this
 * window's to judge — a global change from another project's chat).
 */
export function liveSource(
  source: string,
  project: string,
  w: {
    sessions: readonly { id: string; title?: string | null; first_user?: string | null }[];
    running: Readonly<Record<string, { name?: string | null } | undefined>>;
    listed: string | null;
  },
): SourceNow {
  const s = w.sessions.find((x) => x.id === source);
  if (s) return { name: chatLabel(s, "") };
  const run = nameLine(w.running[source]?.name ?? "");
  if (run) return { name: run };
  return w.listed && w.listed === project && w.sessions.length > 0 ? "deleted" : null;
}

/** The name to draw for `note`'s chat: its live one, else the snapshot; null when deleted or nameless. */
function nameNow(note: Pick<SharedNote, "sourceName">, now: SourceNow): string | null {
  if (now === "deleted") return null;
  const name = (now?.name ?? note.sourceName).trim();
  return name || null;
}

/** Who made a change, as the note the model reads words it. */
export function sourceWords(note: Pick<SharedNote, "sourceName" | "aside">, now: SourceNow = null): string {
  const name = nameNow(note, now);
  const chat = name ? `chat "${name}"` : now === "deleted" ? "a deleted chat" : "an untitled chat";
  return note.aside ? `an aside of ${chat}` : chat;
}

/** Item 1339: who made a change, as the strip draws it — the bare name ("BlueDot", "aside of BlueDot"). */
export function sourceLabel(note: Pick<SharedNote, "sourceName" | "aside">, now: SourceNow = null): string {
  const name = nameNow(note, now) ?? (now === "deleted" ? "a deleted chat" : "an untitled chat");
  return note.aside ? `aside of ${name}` : name;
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

/** Item 1343: the key that marks the one-time reset as done. */
export const RESET_1343_KEY = "nightloom.sharedChangesReset1343";

/** Item 1343: before 1335 the strip's "Don't share" flipped the chat-wide
 *  switch off and nothing turned it back on. Once, ever, turn every chat's
 *  switch back on (each hears only what comes after, as `setSharing` does).
 *  Returns the new prefs, or null when the reset already ran. */
export function resetOff1343(
  prefs: SharePrefs,
  storage: Pick<Storage, "getItem" | "setItem">,
  now: number,
): SharePrefs | null {
  try {
    if (storage.getItem(RESET_1343_KEY)) return null;
    storage.setItem(RESET_1343_KEY, "1");
  } catch {
    return null;
  }
  return prefs.off.reduce((p, chat) => setSharing(p, chat, true, now), prefs);
}
