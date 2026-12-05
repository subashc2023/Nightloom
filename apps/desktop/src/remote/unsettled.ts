/*
 * Item 1170/1169's page half ("not even no response but i dont even see my
 * own msg. its' jus gone"): a message the page sent is "unsettled" until the
 * chat's log, read back from the host, has it. While its turn runs it stays
 * on screen as sent; when the turn ends and the log still lacks it, it is
 * never dropped — it becomes a held message that failed, with the host's
 * words why and a Retry (the queue's own row, item 300 A30). Practices §7:
 * no UI mechanic may lose his work.
 *
 * Landed is by count, not clock: the log has more user messages with this
 * text than it had when he sent it (the phone's clock and the host's differ).
 * Kept in localStorage, so a reload keeps it too.
 */
import type { SessionEvent } from "../lib/types";

export const UNSETTLED_KEY = "nightloom.remote.unsettled";
/** A message whose chat is not running and that is this old without landing has failed. */
export const UNSETTLED_GRACE_MS = 15000;
/** What the failed row says when the host gave no words of its own. */
export const NEVER_STARTED = "The reply never started, so your message did not reach the chat. Retry sends it again.";

export interface Unsettled {
  chat: string;
  text: string;
  host: "mac" | "away" | null;
  project: string | null;
  /** How many of the chat's user messages had this text when he sent it. */
  before: number;
  /** Sent at (the phone's clock, ms). */
  at: number;
}

const same = (a: string, b: string) => a.trim() === b.trim();

/** The user messages in `events` with `text`. */
export function sameCount(events: SessionEvent[], text: string): number {
  let n = 0;
  for (const e of events) if (e.event === "user_message" && typeof e.text === "string" && same(e.text, text)) n++;
  return n;
}

/** The chat's log, read back after a send: which of his messages landed,
 *  which are still out (drawn as sent), which failed (to the held queue). */
export function settle(
  list: Unsettled[],
  chat: string,
  got: SessionEvent[],
  f: { ended: boolean; running: boolean; now: number },
): { keep: Unsettled[]; out: Unsettled[]; failed: Unsettled[] } {
  const keep: Unsettled[] = [];
  const out: Unsettled[] = [];
  const failed: Unsettled[] = [];
  // Two sends of the same words: each needs its own landing.
  const seen = new Map<string, number>();
  for (const u of list) {
    if (u.chat !== chat) {
      keep.push(u);
      continue;
    }
    const k = u.text.trim();
    const used = seen.get(k) ?? 0;
    if (sameCount(got, u.text) - used > u.before) {
      seen.set(k, used + 1);
      continue; // landed
    }
    if (f.ended || (!f.running && f.now - u.at > UNSETTLED_GRACE_MS)) failed.push(u);
    else {
      out.push(u);
      keep.push(u);
    }
  }
  return { keep, out, failed };
}

/** The log as drawn: what the host has, then his messages still on their way. */
export function withOut(got: SessionEvent[], out: Unsettled[]): SessionEvent[] {
  if (out.length === 0) return got;
  return [...got, ...out.map((u) => ({ event: "user_message", text: u.text, at: new Date(u.at).toISOString() }) as SessionEvent)];
}

export function loadUnsettled(): Unsettled[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(UNSETTLED_KEY) ?? "[]");
    if (!Array.isArray(v)) return [];
    return v.filter((u): u is Unsettled => !!u && typeof u.chat === "string" && typeof u.text === "string" && typeof u.before === "number" && typeof u.at === "number");
  } catch {
    return [];
  }
}

export function saveUnsettled(list: Unsettled[]): void {
  try {
    if (list.length === 0) localStorage.removeItem(UNSETTLED_KEY);
    else localStorage.setItem(UNSETTLED_KEY, JSON.stringify(list));
  } catch {
    // No storage: the page still holds them until it closes.
  }
}
