/**
 * Item 1044 (2026-12-01): each chat's aside threads, written beside the
 * chat on disk (the service's `aside_store`, `<log dir>/ask/<chat>/
 * asides.json`), so the away server — which mirrors that folder with the
 * chat — lists them to the phone. Until 1044 they lived only in this
 * window's localStorage (`nightloom.asides`, `nightloom.asides.past`).
 *
 * One writer: this window. The doc is the window's own stored form — the
 * open threads as `asides.ts` keeps them, the closed ones as
 * `asideHistory.ts` does — so nothing is translated and nothing lost.
 *
 * The migration runs once per chat and loses nothing: localStorage is
 * never cleared by it (the window keeps reading its own store); a chat is
 * marked migrated only when the copy on disk reads back equal to the one
 * built from localStorage. Pure, but for the `AsideIo` it is handed.
 */
import type { Aside } from "./state.svelte";
import { loadStoredAside, storedOpenAside, type StoredAsideForm } from "./asides";
import type { PastAside, PastMap } from "./asideHistory";

export const ASIDES_DOC_VERSION = 1;
/** The chats whose threads have read back equal from disk (localStorage). */
export const MIGRATED_KEY = "nightloom.asides.disk";

export interface ChatAsidesDoc {
  v: number;
  open: StoredAsideForm[];
  past: PastAside[];
  /** Item 1044, phase 2: the away server's exchange ids this window has taken into its threads
   *  (`asideAway.ts`), whatever became of them since — so the server stops listing its own copy, and
   *  a thread he deleted does not come back. Absent when none. */
  awaySeen?: string[];
}

/** A chat's doc from its open threads and its closed ones (and the away
 *  server's exchange ids already taken, when there are any). */
export function chatAsidesDoc(open: readonly Aside[], past: readonly PastAside[], awaySeen: readonly string[] = []): ChatAsidesDoc {
  const doc: ChatAsidesDoc = {
    v: ASIDES_DOC_VERSION,
    open: open.map(storedOpenAside).filter((a): a is StoredAsideForm => a !== null),
    past: past.map((p) => JSON.parse(JSON.stringify(p)) as PastAside),
  };
  if (awaySeen.length > 0) doc.awaySeen = [...awaySeen].sort();
  return doc;
}

/** Whether a doc holds anything. */
export function docHolds(doc: ChatAsidesDoc): boolean {
  return doc.open.length > 0 || doc.past.length > 0;
}

/** JSON with every object's keys sorted: the service's map may hand keys
 *  back in another order, which is the same doc. */
export function canonical(v: unknown): string {
  return JSON.stringify(v, (_k, x: unknown) =>
    x && typeof x === "object" && !Array.isArray(x)
      ? Object.fromEntries(Object.entries(x as Record<string, unknown>).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
      : x,
  );
}

export function sameDoc(a: unknown, b: unknown): boolean {
  return canonical(a) === canonical(b);
}

/** A doc read from disk, checked; null when it is not one. */
export function parseDoc(v: unknown): ChatAsidesDoc | null {
  if (v === null || typeof v !== "object") return null;
  const d = v as Record<string, unknown>;
  if (!Array.isArray(d.open) || !Array.isArray(d.past)) return null;
  const doc: ChatAsidesDoc = { v: typeof d.v === "number" ? d.v : ASIDES_DOC_VERSION, open: d.open as StoredAsideForm[], past: d.past as PastAside[] };
  const seen = Array.isArray(d.awaySeen) ? d.awaySeen.filter((x): x is string => typeof x === "string") : [];
  if (seen.length > 0) doc.awaySeen = seen;
  return doc;
}

/** A doc's open threads as live ones, and its closed ones as kept. */
export function threadsOf(doc: ChatAsidesDoc): { open: Aside[]; past: PastAside[] } {
  const open = doc.open.map(loadStoredAside).filter((a): a is Aside => a !== null);
  const past = doc.past.filter(
    (p): p is PastAside =>
      !!p && typeof p === "object" && typeof p.key === "string" && typeof p.closedAt === "number" && !!p.thread,
  );
  return { open, past };
}

/** The two calls the migration makes (the service's, or the suite's). */
export interface AsideIo {
  read(chat: string): Promise<unknown>;
  write(chat: string, doc: ChatAsidesDoc): Promise<void>;
}

export interface MigrationReport {
  /** Read back equal from disk. */
  migrated: string[];
  /** Written but not read back equal, or the write failed: tried again next launch. */
  failed: string[];
}

/**
 * Write every chat's threads from the window's store to disk, once: each
 * chat not yet in `done` (and not private) is written, read back, and
 * compared. Returns which read back equal; the caller records them in
 * `MIGRATED_KEY`. localStorage is left as it is.
 */
export async function migrateAsides(
  open: ReadonlyMap<string, readonly Aside[]>,
  past: PastMap,
  io: AsideIo,
  done: ReadonlySet<string> = new Set(),
  skip: (chat: string) => boolean = () => false,
): Promise<MigrationReport> {
  const report: MigrationReport = { migrated: [], failed: [] };
  const chats = new Set<string>([...open.keys(), ...Object.keys(past)]);
  for (const chat of chats) {
    if (done.has(chat) || skip(chat)) continue;
    const doc = chatAsidesDoc(open.get(chat) ?? [], past[chat] ?? []);
    if (!docHolds(doc)) continue;
    try {
      await io.write(chat, doc);
      const back = await io.read(chat);
      if (sameDoc(back, doc)) report.migrated.push(chat);
      else report.failed.push(chat);
    } catch {
      report.failed.push(chat);
    }
  }
  return report;
}

/** The migrated set as stored. */
export function loadMigrated(storage: Pick<Storage, "getItem">): Set<string> {
  try {
    const v = JSON.parse(storage.getItem(MIGRATED_KEY) ?? "[]") as unknown;
    return new Set(Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);
  } catch {
    return new Set();
  }
}

export function saveMigrated(set: ReadonlySet<string>, storage: Pick<Storage, "setItem">): void {
  try {
    storage.setItem(MIGRATED_KEY, JSON.stringify([...set]));
  } catch {
    // best-effort: the migration runs again next launch, which is harmless
  }
}
