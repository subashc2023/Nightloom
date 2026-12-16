/**
 * Item 1315 (2026-12-16): the change strip on Away with the Mac closed — the
 * window's half, pure. The window's stores (`sharedChanges.ts`, and 775's
 * own aside notes) go up whole on each save (`away_pending_store`); Away
 * serves the strip from that copy (`sync/pending.rs`) and keeps what
 * happened there as events: his × (`drop`), a phone send that carried the
 * note (`told`), and a Mac chat continued there as a copy (`copy`, with
 * what the parent had heard then). The Mac's sync pass takes the events
 * down; `applyAwayEvents` folds each in once, so the Mac never tells a chat
 * what it heard on the phone, and a copy hears exactly what its parent had
 * not.
 */
import type { AsideChange, PendingAsideNote } from "./asideNotes";
import { dropShared, KEEP_MS, markTold, type SharedNote, type SharePrefs } from "./sharedChanges";

/** One event from Away (`sync::pending::Event`). */
export interface AwayEvent {
  id: string;
  at: number;
  kind: "told" | "drop" | "copy";
  chat?: string;
  shared?: string[];
  own?: string[];
  recipient?: string;
  change?: "own" | "shared";
  note?: string;
  path?: string;
  from?: string;
  to?: string;
  heard?: string[];
  heard_own?: string[];
  dropped?: Record<string, string[]>;
  off?: boolean;
  since?: number | null;
}

export interface PendingStores {
  notes: SharedNote[];
  prefs: SharePrefs;
  own: Record<string, PendingAsideNote[]>;
  /** Item 1315f: the copy events applied here, by id — never let go, so
   *  Away takes this store's switch for the copy over the event's (review
   *  finding 5). */
  copies?: string[];
}

/** Events applied, by id → when they happened (let go past `KEEP_MS`). */
export type Applied = Record<string, number>;

export const APPLIED_KEY = "nightloom.awayPendingApplied";
export const COPIES_KEY = "nightloom.awayCopiesApplied";

/** What the window writes for the push (`sync::pending::Store`). */
export function storeFile(s: PendingStores): { shared: SharedNote[]; prefs: SharePrefs; own: Record<string, PendingAsideNote[]>; applied: string[] } {
  return { shared: s.notes, prefs: s.prefs, own: s.own, applied: s.copies ?? [] };
}

const strs = (v: unknown): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);

function dropOwn(own: Record<string, PendingAsideNote[]>, chat: string, id: string | null, path: string | null): Record<string, PendingAsideNote[]> {
  const list = own[chat];
  if (!list) return own;
  const next = list
    .map((n): PendingAsideNote => (n.id === id ? { ...n, changes: n.changes.filter((c: AsideChange) => c.path !== path) } : n))
    .filter((n) => n.changes.length > 0);
  const out = { ...own };
  if (next.length > 0) out[chat] = next;
  else delete out[chat];
  return out;
}

/** Fold `events` into the stores, each id once; `changed` when any did. */
export function applyAwayEvents(
  s: PendingStores,
  events: readonly AwayEvent[],
  applied: Applied,
  now: number,
): PendingStores & { applied: Applied; changed: boolean; copies: string[] } {
  let { notes, prefs, own } = s;
  const copies = [...(s.copies ?? [])];
  const done: Applied = {};
  for (const [id, at] of Object.entries(applied)) if (now - at <= KEEP_MS) done[id] = at;
  let changed = false;
  for (const e of [...events].sort((a, b) => a.at - b.at)) {
    if (!e || typeof e.id !== "string" || e.id in done) continue;
    // Past the week its id is let go: never applied again (review nit 10).
    if (typeof e.at !== "number" || now - e.at > KEEP_MS) continue;
    done[e.id] = typeof e.at === "number" ? e.at : now;
    changed = true;
    if (e.kind === "told" && typeof e.chat === "string") {
      const chat = e.chat;
      notes = markTold(notes, chat, strs(e.shared));
      const ids = strs(e.own);
      if (ids.length > 0 && own[chat]) {
        const left = own[chat].filter((n) => !ids.includes(n.id));
        own = { ...own };
        if (left.length > 0) own[chat] = left;
        else delete own[chat];
      }
    } else if (e.kind === "drop" && typeof e.recipient === "string" && typeof e.note === "string" && typeof e.path === "string") {
      if (e.change === "own") own = dropOwn(own, e.recipient, e.note, e.path);
      else notes = dropShared(notes, e.recipient, e.note, e.path);
    } else if (e.kind === "copy" && typeof e.to === "string") {
      const to = e.to;
      if (!copies.includes(e.id)) copies.push(e.id);
      notes = markTold(notes, to, strs(e.heard));
      // The parent's own changes are the copy's own history, never
      // "another chat's" to it (review finding 2).
      if (typeof e.from === "string") {
        const from = e.from;
        notes = markTold(
          notes,
          to,
          notes.filter((n) => n.source === from).map((n) => n.id),
        );
      }
      for (const [id, paths] of Object.entries(e.dropped ?? {})) {
        // An own note's drop is its parent's list's; the copy has none here.
        if (id.startsWith("own:")) continue;
        for (const p of strs(paths)) notes = dropShared(notes, to, id, p);
      }
      if (e.off === true && !prefs.off.includes(to)) prefs = { ...prefs, off: [...prefs.off, to] };
      if (typeof e.since === "number" && e.since > 0 && prefs.since[to] === undefined) prefs = { ...prefs, since: { ...prefs.since, [to]: e.since } };
    }
  }
  return { notes, prefs, own, applied: done, changed, copies };
}

export function loadCopies(storage: Pick<Storage, "getItem">): string[] {
  try {
    return strs(JSON.parse(storage.getItem(COPIES_KEY) ?? "null"));
  } catch {
    return [];
  }
}

export function saveCopies(copies: readonly string[], storage: Pick<Storage, "setItem">): void {
  try {
    storage.setItem(COPIES_KEY, JSON.stringify(copies));
  } catch {
    // Kept for the window; Away then takes the copy event's switch.
  }
}

export function loadApplied(storage: Pick<Storage, "getItem">): Applied {
  try {
    const v = JSON.parse(storage.getItem(APPLIED_KEY) ?? "null") as unknown;
    const out: Applied = {};
    if (v && typeof v === "object") for (const [k, t] of Object.entries(v as Record<string, unknown>)) if (typeof t === "number") out[k] = t;
    return out;
  } catch {
    return {};
  }
}

export function saveApplied(applied: Applied, storage: Pick<Storage, "setItem">): void {
  try {
    storage.setItem(APPLIED_KEY, JSON.stringify(applied));
  } catch {
    // Kept for the window; an event applied twice is a no-op but for a copy's inheritance.
  }
}
