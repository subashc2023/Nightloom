/**
 * Item 1359 (his words, 2026-12-18: "I closed sorry the tab of an aside, and then it seems like it showed up at the
 * very bottom of the chat that it was created, even though it was created like super high up in that chat"): an
 * aside is drawn at its branch point in every state.
 *
 * A passage aside always was (its `anchor` names the turn). A composer aside — asked from the chat's box, no passage
 * — had no place in the chat at all: its card sat in the column's flow as its last child (item 1035), so whenever it
 * was drawn (its tab closed, a chat switch, a relaunch) it showed at the chat's foot, however far up it branched; one
 * he had dragged kept column px from the content's top (item 734), which the render window (item 482) and every new
 * turn shift. Now the thread carries `branch`: the log index of the turn it branched at (the chat's last finished
 * reply when it was first asked), and the card is drawn under that turn. A thread from before 1359 gets it back from
 * its own data (`recoverBranch`): a pinned thread's main-chat mark (`cli.sync`, as it stood at the branch), else the
 * time its first question was sent against the log's times.
 *
 * Pure; `state/asides.svelte.ts` sets it, `asides.ts` writes it, `AsideLayer.svelte` draws by it.
 */
import { liveFlags } from "./liveFlags";
import type { SessionEvent } from "./types";

/** A turn a branch can name: his message or a reply — always an item of the transcript (`data-turn`). */
function isTurn(e: SessionEvent): boolean {
  return e.event === "user_message" || e.event === "assistant_message";
}

/**
 * Each finished reply's last event, in order — the same count `mainReplies` (asideUpdates.ts) makes: a live message
 * of his with at least one reply after it; `busy` leaves the running (newest) one out.
 */
export function finishedReplyEnds(events: readonly SessionEvent[], busy: boolean): number[] {
  const live = liveFlags(events as SessionEvent[]);
  const turns: { end: number; answered: boolean }[] = [];
  for (let i = 0; i < events.length; i++) {
    if (!live[i]) continue;
    const e = events[i]!;
    if (e.event === "user_message") turns.push({ end: i, answered: false });
    else if (e.event === "assistant_message") {
      const cur = turns[turns.length - 1];
      if (!cur) continue;
      cur.answered = true;
      cur.end = i;
    }
  }
  if (busy && turns.length > 0) turns.pop();
  return turns.filter((t) => t.answered).map((t) => t.end);
}

/** Where a composer aside asked now branches: the chat's last finished reply (a pinned aside's own branch, item
 *  1265), else its newest turn; null for an empty chat. */
export function branchTurn(events: readonly SessionEvent[], busy: boolean): number | null {
  const ends = finishedReplyEnds(events, busy);
  if (ends.length > 0) return ends[ends.length - 1]!;
  for (let i = events.length - 1; i >= 0; i--) if (isTurn(events[i]!)) return i;
  return null;
}

/** "Meanwhile in the main chat — reply 12" / "replies 11–15:": the first reply number an updates block carried. */
function firstUpdate(block: string | undefined): number | null {
  const m = block ? /\brepl(?:y|ies) (\d+)/.exec(block) : null;
  return m ? Number(m[1]) : null;
}

interface BranchThread {
  anchor: unknown;
  quote: unknown;
  branch?: number | null;
  cli?: { sync?: number } | null;
  turns: readonly { at?: string; ms?: number; updates?: string }[];
}

/**
 * A composer thread's branch from its own data, for one written before 1359 (null: a passage thread, which has its
 * anchor, or nothing to go by). In order: the stored `branch`; a pinned thread's mark — `cli.sync` is the reply
 * count at the branch until he adds main-chat updates, and the first added block names the reply after the branch;
 * else the first exchange's send time (its end, `at`, less its length, `ms`) against the log: the newest turn logged
 * by then.
 */
export function recoverBranch(a: BranchThread, events: readonly SessionEvent[]): number | null {
  if (a.anchor || a.quote) return null;
  if (typeof a.branch === "number" && Number.isInteger(a.branch) && a.branch >= 0) return a.branch;
  const updated = a.turns.map((t) => firstUpdate(t.updates)).find((n) => n !== null) ?? null;
  const sync = updated !== null ? updated - 1 : a.turns.some((t) => t.updates) ? null : (a.cli?.sync ?? null);
  if (typeof sync === "number" && Number.isFinite(sync)) {
    const ends = finishedReplyEnds(events, false);
    if (sync >= 1 && sync <= ends.length) return ends[sync - 1]!;
  }
  const first = a.turns[0];
  const end = first?.at ? Date.parse(first.at) : NaN;
  if (!Number.isFinite(end)) return null;
  const sent = end - (typeof first?.ms === "number" && first.ms > 0 ? first.ms : 0);
  const live = liveFlags(events as SessionEvent[]);
  let at: number | null = null;
  for (let i = 0; i < events.length; i++) {
    const e = events[i]!;
    if (!live[i] || !isTurn(e)) continue;
    const t = Date.parse((e as { at?: string }).at ?? "");
    if (!Number.isFinite(t) || t > sent) break;
    at = i;
  }
  return at;
}

/** Whether a live turn of the chat came after the branch — else the card keeps its home above the composer, which is
 *  the same place. */
export function turnsAfter(events: readonly SessionEvent[], branch: number): boolean {
  const live = liveFlags(events as SessionEvent[]);
  for (let i = branch + 1; i < events.length; i++) if (live[i] && isTurn(events[i]!)) return true;
  return false;
}
