/*
 * Item 1184 (2026-12-05): a finished turn vanished from the screen for ~5 min.
 *
 * A turn ends in two steps: the live reply is cleared at once, and the chat's
 * log is re-read over IPC (`settleTurnView`). Between them the transcript draws
 * the last live segments as a "ghost" (backlog 131). ~~The ghost went after a
 * fixed 2 s ("past any IPC wait")~~ — at a machine load of 100–215 the re-read
 * took minutes (that turn's first text painted 257 s after it was emitted), so
 * at 2 s the screen showed the chat up to his message and nothing after it,
 * until the read landed by itself. The phone did the same (`live = null`
 * before its re-read, item 361/1169's "it vanished").
 *
 * The rule now: a turn shown on screen leaves it only when a completed read
 * has replaced it with the same or more. These are the two tests.
 */

/** Entries a log gains without moving the conversation on: none of them is
 *  the turn's record, so a read that only adds these has not landed it. */
const LOG_META = new Set([
  "title",
  "thread",
  "agent_session",
  "todo_state",
  "prompt_layers",
  "folders",
  "kind",
  "chapter_edit",
  "auto_hand_off",
  "unknown",
]);

/**
 * Whether `events` (the chat's log, re-read) holds the turn the ghost stands
 * for: an entry past the `base` entries that were on screen when the ghost was
 * taken which is not mere metadata (a reply, a tool result — or a rewind, edit
 * or compaction: the log moved on, and the ghost is no longer what it shows).
 */
export function ghostLanded(events: readonly { event: string }[], base: number): boolean {
  // Item 1282: ~~his message counted~~ — the message of his next Send is drawn
  // past the base at once (1262's early entry), before any read: it is not the
  // ghost's record, and taking it for one dropped the ghost unread.
  for (let i = Math.max(0, base); i < events.length; i++) {
    const kind = events[i].event;
    if (!LOG_META.has(kind) && kind !== "user_message") return true;
  }
  return false;
}

/**
 * Whether the turn's-end read may replace the log on screen for the same chat:
 * never one that holds fewer recorded entries than are shown (a read taken
 * before the log was flushed, or a partial one) — the shown view stays, and a
 * later read takes over. His own messages are not counted: one drawn at Send
 * that the backend refused ("nothing was sent") must leave with the read, as
 * it always has; an entry the model or a tool wrote never does.
 */
export function adoptsRead(shown: readonly { event: string }[], read: readonly { event: string }[]): boolean {
  return recorded(read) >= recorded(shown);
}

function recorded(events: readonly { event: string }[]): number {
  let n = 0;
  for (const e of events) if (e.event !== "user_message") n++;
  return n;
}

/**
 * Item 1283 (the phone's turn's end): whether `read` holds a turn that ended while `shown` was on screen — more
 * entries that move the conversation on (a reply, a tool result, a rewind or compaction) than the screen had. Counted,
 * not indexed: the phone's screen carries his sent-but-unrecorded messages past the log's end (`withOut`), so a base
 * index into it would point past the record.
 */
export function holdsEnded(shown: readonly { event: string }[], read: readonly { event: string }[]): boolean {
  return moves(read) > moves(shown);
}

function moves(events: readonly { event: string }[]): number {
  let n = 0;
  for (const e of events) if (!LOG_META.has(e.event) && e.event !== "user_message") n++;
  return n;
}

/** Item 1316: whether a log entry of this kind moves the conversation on (a reply, a tool result — not metadata, not
 *  his message): what `holdsEnded` counts, for the phone's mid-turn read (`remote/midTurnRead.ts`). */
export function movesOn(kind: string): boolean {
  return !LOG_META.has(kind) && kind !== "user_message";
}
