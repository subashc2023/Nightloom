/**
 * Item 1316 (2, 3): the phone's waiting bubbles (item 1311's `MidSent`) at a turn's end and at the next turn's start.
 *
 * The Mac runs one turn at a time, and every waiting bubble is a message the host put into its queue behind that
 * turn (`remoteSend`'s `queued`). So a turn's end settles all of them, whichever chat is on screen:
 * - taken by the turn (joined) or already in the log → gone (drawn there);
 * - else the Mac still holds it in its queue: after a plain end it goes as the next message, after a Stop it waits on
 *   the Mac (`queueHold`) — the bubble stays, saying so (~~dropped at the end: the Stop's hold showed nothing on the
 *   phone while the Mac kept it queued~~), and leaves when the log holds it.
 * ~~At the end only the chat on screen and the Mac's active chat were cleared~~: a bubble sent in X, with the Mac's
 * active chat changed and the page on Y at the end, came back stale ("Claude reads it at its next step") in X.
 */
import { joinedCount, type MidSent } from "./phoneJoinFlight";

/** The Mac's words for a message the Stop holds (`pendingHead`'s `stopped`). */
export const HELD_STOPPED = "queued · held — you stopped the turn";
/** Its turn ended without it: the Mac sends it next, or holds it. */
export const WAITING_MAC = "queued · waiting on the Mac";
/** Still waiting a while after the end with no new turn: the Mac is holding it (a Stop there, a hand-off). */
export const HELD_MAC = "queued · held on the Mac — send it from there";
export const HELD_AFTER_MS = 20_000;

/** At a turn's end: what each waiting message became. `logged(m)`: the log on screen holds it (only for the chat on
 *  screen; another chat's is checked when it is shown). `stoppedAt`: when Stop was last pressed here, if ever. */
export function endedMid(
  list: readonly MidSent[],
  o: { joined: readonly { text: string }[] | undefined; logged: (m: MidSent) => boolean; stoppedAt: number | null; now: number },
): MidSent[] {
  const out: MidSent[] = [];
  for (const m of list) {
    if (m.ended !== undefined) {
      if (!o.logged(m)) out.push(m);
      continue;
    }
    if (joinedCount(o.joined, m.text) > m.joinedBefore || o.logged(m)) continue;
    const stopped = o.stoppedAt !== null && o.stoppedAt >= (m.at ?? 0);
    out.push({ ...m, ended: o.now, stopped });
  }
  return out;
}

/** A new turn's first event: a message sent before any of its turn reached the phone is this turn's; one sent into
 *  the turn before (whose end the phone missed) is settled as at an end; every count restarts with the new fold. */
export function restartMid(list: readonly MidSent[], now = Date.now()): MidSent[] {
  return list.map((m) => {
    if (m.ended !== undefined) return { ...m, joinedBefore: 0 };
    if (!m.liveSeen) return { ...m, liveSeen: true, joinedBefore: 0 };
    return { ...m, joinedBefore: 0, ended: now, stopped: false };
  });
}

/** The bubble's line now. */
export function midShownLine(m: MidSent, now: number): string {
  if (m.ended === undefined) return m.line;
  if (m.stopped) return HELD_STOPPED;
  return now - m.ended >= HELD_AFTER_MS ? HELD_MAC : WAITING_MAC;
}
