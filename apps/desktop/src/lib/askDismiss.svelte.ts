/**
 * Item 1032: the dismissed turn-end questions, by chat — `askDismiss.ts` has the design and the pure part.
 * Kept in localStorage, so a dismissed card stays gone across a reload; a private (incognito or ephemeral)
 * chat's are kept for the window only, as its aside notes are (blocker 217).
 */
import { dismissNoteText, hides, loadDismissed, saveDismissed, type DismissedAsk } from "./askDismiss";

function store(): Storage | null {
  return typeof localStorage === "undefined" ? null : localStorage;
}

/** By chat id; reactive, so the card and its "dismissed" line follow. */
export const dismissedAsks: Record<string, DismissedAsk> = $state(loadDismissed(store() ?? { getItem: () => null }));

let skipChat: (chat: string) => boolean = () => false;
/** Which chats are private (set by the asides module, which knows the sessions). */
export function setDismissSkip(fn: (chat: string) => boolean): void {
  skipChat = fn;
}

function save(): void {
  const s = store();
  if (s) saveDismissed($state.snapshot(dismissedAsks) as Record<string, DismissedAsk>, s, skipChat);
}

/** He pressed the card's X: `chat`'s question is hidden until he reopens it or writes next. */
export function dismissAsk(chat: string, ask: { question: string; options: readonly string[] }, index: number, at = Date.now()): void {
  if (!chat || !ask.question) return;
  dismissedAsks[chat] = { question: ask.question, options: [...ask.options], index, at };
  save();
}

/** Undo, or the chat's "Show": the card is back, and his next message carries no note. */
export function reopenAsk(chat: string | null): void {
  if (!chat || !(chat in dismissedAsks)) return;
  delete dismissedAsks[chat];
  save();
}

/** Whether `chat`'s question `ask` is dismissed. */
export function isDismissed(chat: string | null, ask: { question: string } | null | undefined): boolean {
  return !!chat && hides(dismissedAsks[chat], ask);
}

/** The block for `chat`'s message now going out, and the dismissal it carries (taken off; `restoreDismiss`
 *  puts it back when nothing was sent). Null when no question of the chat is dismissed. */
export function takeDismissNote(chat: string | null): { text: string; rec: DismissedAsk } | null {
  if (!chat) return null;
  const rec = dismissedAsks[chat];
  if (!rec) return null;
  const taken = $state.snapshot(rec) as DismissedAsk;
  delete dismissedAsks[chat];
  save();
  return { text: dismissNoteText(taken), rec: taken };
}

/** A send refused before anything went: the dismissal waits again (unless a newer one took its place). */
export function restoreDismiss(chat: string, rec: DismissedAsk): void {
  if (!chat || dismissedAsks[chat]) return;
  dismissedAsks[chat] = rec;
  save();
}
