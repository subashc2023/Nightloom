/**
 * Item 1272 (his report, 8:40 PM Dec 14): an aside exchange stopped before its answer showed any text (Send now on a
 * queued message, or Stop) left the thread the model reads — question and all — because the thread was carried as
 * its exchanges with answer text only. Stored, shown, never sent: the next reply had not seen his message.
 *
 * Here: which exchanges an aside carries (every one that is over, a stopped or failed one with no text included,
 * its question kept and its answer said to be missing), and which questions a pinned thread's own session may not
 * hold (stopped or failed with no text — the CLI may have been stopped before it wrote the message), for the
 * backend's presence check (`aside_pin::unheard_in`). Pure.
 */

/** The fields of an exchange these read. */
export interface StoppedTurnView {
  question: string;
  partial: string;
  answer: string | null;
  error: string | null;
  cancelled: boolean;
  /** Item 1273: its reply's segments — a delivered notice is his message that joined the answer mid-reply. */
  segments?: readonly { kind: string; delivered?: { text: string } }[];
}

/** Item 1273: the messages he sent that joined this exchange's answer mid-reply, in order. */
export function joinedOf(t: Pick<StoppedTurnView, "segments">): string[] {
  return (t.segments ?? []).filter((s) => s.kind === "notice" && s.delivered).map((s) => s.delivered!.text);
}

/** Item 1273: his question with what joined the answer after it, as one question of the carried thread. */
export function withJoined(question: string, joined: readonly string[]): string {
  return joined.reduce((q, j) => `${q}\n\n(While you were answering, the user added:)\n${j}`, question);
}

/** What a stopped exchange with no text carries as its answer. */
export const STOPPED_NO_REPLY = "(No answer: the user stopped this before any reply text arrived.)";
/** What a failed exchange with no text carries as its answer. */
export const FAILED_NO_REPLY = "(No answer: this request failed before any reply text arrived.)";

/** Over with no answer text: stopped or failed before any arrived. */
export function endedEmpty(t: StoppedTurnView): boolean {
  return !t.partial.trim() && (t.cancelled || t.error !== null);
}

/**
 * The exchanges a carried thread holds, in order: each one with answer text, and each one stopped or failed with
 * none (its question kept; the answer says it is missing). A live exchange (still asking) is not carried.
 * `empty` is what an exchange with no question words carries (attachments only).
 */
export function carriedExchanges(turns: readonly StoppedTurnView[], empty: string): { question: string; answer: string }[] {
  return turns
    .filter((t) => t.partial.trim() || endedEmpty(t))
    .map((t) => ({
      // Item 1273: what joined the answer mid-reply rides with its question.
      question: withJoined(t.question || empty, joinedOf(t)),
      answer: t.partial.trim() ? t.partial : t.cancelled ? STOPPED_NO_REPLY : FAILED_NO_REPLY,
    }));
}

/**
 * The questions a pinned thread's own session may not hold: each exchange stopped or failed with no answer text,
 * with words. The backend checks each against the session file and puts any it lacks before the new message.
 */
export function possiblyUnheard(turns: readonly StoppedTurnView[]): string[] {
  return turns.filter((t) => endedEmpty(t) && t.question.trim()).map((t) => t.question.trim());
}
