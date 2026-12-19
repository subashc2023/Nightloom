/*
 * Item 1186 (2026-12-05, his words: "Still pretty decent lag when i clik on
 * another tab"): the logs of the last chats opened, as the backend sent
 * them, with the log file's stamp (size and modified time) they were sent
 * under. A switch back to one asks `open_session_since` with that stamp;
 * the chat opens in the backend exactly as before, but an unchanged log is
 * not sent across the bridge and parsed again — most of a switch to a long
 * chat. A changed file, a running chat (no stamp) or a chat not kept here
 * gets its log in full, as ever.
 *
 * The arrays are kept as received and never written: `app.events` is
 * replaced, never edited in place (item 1186, `openLog` in state.svelte.ts),
 * so a kept log is what the stamp says it is.
 */
import * as api from "./api";
import type { SessionEvent } from "./types";

/** How many chats' logs are kept (his tabs: a strip of up to ~8). */
export const KEPT_LOGS = 8;

const kept = new Map<string, { stamp: string; events: SessionEvent[] }>();

/** Open chat `id` in the backend and return its log, from here when the file is unchanged. */
export async function readOpened(id: string): Promise<SessionEvent[]> {
  const had = kept.get(id) ?? null;
  let got: { events: SessionEvent[] | null; stamp: string | null };
  try {
    got = await api.openSessionSince(id, had?.stamp ?? null);
  } catch {
    // The command's own failure (a missing chat) fails the same way here, with its words.
    kept.delete(id);
    return api.openSession(id);
  }
  const events = got.events ?? had?.events ?? null;
  kept.delete(id);
  if (events === null) return api.openSession(id); // "unchanged" for a log not held: never sent so
  if (got.stamp !== null) {
    kept.set(id, { stamp: got.stamp, events });
    if (kept.size > KEPT_LOGS) kept.delete(kept.keys().next().value!);
  }
  return events;
}

/**
 * Item 1360: the chats whose tabs just closed (same project, gone from the strip) — their logs are let go now rather
 * than when eight others push them out: a long chat's parsed log is many MB of the page's ~1 GB.
 */
export function closedChats(before: ReadonlySet<string>, after: ReadonlySet<string>): string[] {
  return [...before].filter((id) => !after.has(id));
}

/** How many logs are kept now (tests, the efficiency check). */
export function keptCount(): number {
  return kept.size;
}

/** Drop what is kept (one chat, or all): for the tests, and a closed tab's chat (1360). */
export function forgetOpened(id?: string): void {
  if (id === undefined) kept.clear();
  else kept.delete(id);
}
