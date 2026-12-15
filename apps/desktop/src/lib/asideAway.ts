/**
 * Item 1044, phase 2 (2026-12-01): asides asked on the away server, folded
 * into this window's threads.
 *
 * The phone on the away server asks an aside; the server keeps the
 * exchange in its own thread file, and the Mac's sync brings it down into
 * `away-asides.json` beside the chat (written only by the pull, merged by
 * exchange id — `aside_store::merge_away`). This file is the last step and
 * the pure part of it: fold that doc into the chat's threads, which this
 * window alone writes.
 *
 * By exchange id, add-only: an exchange whose id the window has taken
 * (`seen`) or holds in any thread, open or closed, is left alone — so a
 * second fold adds nothing, and a thread he deleted does not come back. A
 * new exchange goes to the open thread the server's thread belongs to: the
 * one already carrying its key, else the Mac thread it continued (by
 * `uid`), else a new thread, minimized with its new-reply dot (item 735) so
 * it does not open over what he is reading. Nothing of his is rewritten:
 * an exchange still answering here stays the thread's last.
 */
import type { Aside, AsideTurn } from "./state.svelte";
import { loadStoredAside } from "./asides";
import type { PastAside } from "./asideHistory";

/** localStorage: chat id → the away exchange ids taken. */
export const AWAY_SEEN_KEY = "nightloom.asides.away";

/** One exchange as the server kept it: the window's stored turn's own
 *  field names (`aside_store::AwayTurn`), plus its id. */
export interface AwayTurn {
  id: string;
  question: string;
  answer: string;
  [more: string]: unknown;
}

export interface AwayThread {
  key: string;
  /** The Mac thread's `uid` it continued, if any. */
  continues?: string | null;
  quote?: unknown;
  name?: string | null;
  turns: AwayTurn[];
}

export interface AwayDoc {
  threads: AwayThread[];
}

const ID = /^[A-Za-z0-9_-]{4,64}$/;

/** The pulled doc, checked; null when it is not one. A malformed thread or
 *  exchange costs that one. */
export function parseAwayDoc(v: unknown): AwayDoc | null {
  if (v === null || typeof v !== "object") return null;
  const list = (v as Record<string, unknown>).threads;
  if (!Array.isArray(list)) return null;
  const threads: AwayThread[] = [];
  for (const raw of list) {
    if (raw === null || typeof raw !== "object") continue;
    const t = raw as Record<string, unknown>;
    if (typeof t.key !== "string" || !ID.test(t.key) || !Array.isArray(t.turns)) continue;
    const turns = t.turns.filter(
      (x): x is AwayTurn =>
        x !== null &&
        typeof x === "object" &&
        typeof (x as AwayTurn).id === "string" &&
        ID.test((x as AwayTurn).id) &&
        typeof (x as AwayTurn).question === "string" &&
        typeof (x as AwayTurn).answer === "string",
    );
    if (turns.length === 0) continue;
    threads.push({
      key: t.key,
      continues: typeof t.continues === "string" ? t.continues : null,
      quote: t.quote ?? null,
      name: typeof t.name === "string" ? t.name : null,
      turns,
    });
  }
  return { threads };
}

/** The away exchange ids these threads hold. */
export function awayIdsIn(open: readonly Aside[], past: readonly PastAside[]): Set<string> {
  const out = new Set<string>();
  for (const a of open) for (const t of a.turns) if (t.awayId) out.add(t.awayId);
  for (const p of past) for (const t of p.thread.turns) if (t.awayId) out.add(t.awayId);
  return out;
}

const stillAsking = (t: AsideTurn | undefined): boolean => !!t && t.answer === null && t.error === null && !t.cancelled;

export interface AwayFolded {
  /** Exchanges added. */
  added: number;
  /** Threads opened for them. */
  opened: number;
}

/**
 * Fold `doc` into `open` (changed in place: exchanges appended, threads
 * pushed) and note every id it now accounts for in `seen`. `past` is read
 * only. Returns what it added — nothing the second time.
 */
export function foldAway(open: Aside[], past: readonly PastAside[], seen: Set<string>, doc: AwayDoc): AwayFolded {
  const held = awayIdsIn(open, past);
  // What the threads already hold counts as taken (a store from another window).
  for (const id of held) seen.add(id);
  const out: AwayFolded = { added: 0, opened: 0 };
  for (const thread of doc.threads) {
    const fresh = thread.turns.filter((t) => !seen.has(t.id));
    if (fresh.length === 0) continue;
    // The server's exchange in the window's stored form, read back as the store reads its own.
    const stored = { quote: thread.quote ?? null, turns: fresh.map(({ id, ...rest }) => ({ ...rest, awayId: id })) };
    const target =
      open.find((a) => !a.draft && a.away === thread.key) ?? (thread.continues ? open.find((a) => !a.draft && a.uid === thread.continues) : undefined);
    if (target) {
      const turns = loadStoredAside({ quote: null, turns: stored.turns })?.turns ?? [];
      if (turns.length === 0) continue;
      // An exchange answering here stays the thread's last.
      const at = stillAsking(target.turns[target.turns.length - 1]) ? target.turns.length - 1 : target.turns.length;
      target.turns.splice(at, 0, ...turns);
      target.away ??= thread.key;
      // Item 1265: the Mac's saved session of this thread lacks the phone's exchanges — let go (the base stays), so
      // its next question here re-forks where it branched and carries the whole thread as text once.
      if (target.cli?.session) delete target.cli.session;
      if (target.minimized) target.newReply = true;
      for (const t of turns) if (t.awayId) seen.add(t.awayId);
      out.added += turns.length;
    } else {
      const made = loadStoredAside({ ...stored, away: thread.key, ...(thread.name ? { name: thread.name } : {}), minimized: true, newReply: true });
      if (!made || made.turns.length === 0) continue;
      open.push(made);
      for (const t of made.turns) if (t.awayId) seen.add(t.awayId);
      out.added += made.turns.length;
      out.opened += 1;
    }
  }
  return out;
}

/** The taken ids as stored: chat → ids. A broken store reads as none. */
export function loadAwaySeen(storage: Pick<Storage, "getItem">): Map<string, Set<string>> {
  const out = new Map<string, Set<string>>();
  try {
    const v = JSON.parse(storage.getItem(AWAY_SEEN_KEY) ?? "{}") as unknown;
    if (v === null || typeof v !== "object") return out;
    for (const [chat, ids] of Object.entries(v as Record<string, unknown>)) {
      if (Array.isArray(ids)) out.set(chat, new Set(ids.filter((x): x is string => typeof x === "string")));
    }
  } catch {
    // none
  }
  return out;
}

export function saveAwaySeen(map: ReadonlyMap<string, ReadonlySet<string>>, storage: Pick<Storage, "setItem">): void {
  try {
    storage.setItem(AWAY_SEEN_KEY, JSON.stringify(Object.fromEntries([...map].filter(([, s]) => s.size > 0).map(([k, s]) => [k, [...s].sort()]))));
  } catch {
    // best-effort; the threads' own `awayId`s still stop a repeat
  }
}
