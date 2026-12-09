/**
 * Item 1239 (the Mac's backlog 247: "Rewind should drop the message and
 * everything after it, and put that message's text back in the composer"):
 * a Rewind on the phone that drops one of his messages puts its text (as it
 * now reads, its latest edit) back in the box, ready to change and send
 * again. A draft already in the box is never lost: his text stays first and
 * the message follows it (blocker 2612's default — the Mac keeps his box and
 * offers the message in its drafts list, which the phone does not have).
 * Text only: photos sent with it stay in the log's history, not the box.
 */
import type { SessionEvent } from "../lib/types";
import { markers, type ChatAction } from "./client";
import { joinDraft } from "./place";

/** His message a lone rewind to `to` drops, as it now reads; null for any other action. */
export function rewoundText(events: SessionEvent[], actions: ChatAction[]): string | null {
  if (actions.length !== 1) return null;
  const a = actions[0]!;
  if (a.op !== "rewind") return null;
  const e = events[a.to];
  if (!e || e.event !== "user_message") return null;
  const text = markers(events).userText.get(a.to) ?? e.text;
  return text.trim() ? text : null;
}

/** The box after the rewind: the message, after whatever he had typed. */
export function boxAfterRewind(box: string, text: string): string {
  return joinDraft(box, text);
}
