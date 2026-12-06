/**
 * Item 1203 (a bug he reported, 2026-12-06): whether a chat — or one of its
 * asides — waits on him, for Claude's browser chip (`chipShown`'s
 * `waiting`). A reply that opened a sign-in page and ended on a question
 * left no message using the browser, so item 557's rule hid the chip and he
 * had no way to the page. Waiting means: an approval card open in the chat,
 * or its last reply's question card (item 1032) not dismissed; for an
 * aside, its open card or its last answer's question.
 */
import { app } from "./state.svelte";
import { hereAsk } from "./needsBoard.svelte";
import { isDismissed } from "./askDismiss.svelte";
import { asideAskKey } from "./askDismiss";
import { pendingAsk } from "./askTag";
import { asideEvents } from "./asideTranscript";
import { asideApprovals } from "./asideAsk.svelte";
import { asideAsking } from "./state/asides.svelte";
import type { Aside } from "./state.svelte";

/** The chat on screen waits on him: a card open in it, or its question. */
export function chatWaitsOnHim(chat: string | null): boolean {
  if (!chat || chat !== app.activeSessionId) return false;
  if (app.pendingApprovals.some((r) => !r.chat || r.chat === chat)) return true;
  const here = hereAsk();
  return !!here && !isDismissed(chat, here.ask);
}

/** An aside of `chat` waits on him: its card open, or its answer's question. */
export function asideWaitsOnHim(chat: string | null, a: Aside | null): boolean {
  if (!chat || !a) return false;
  const asking = asideAsking(a);
  if (asking) return asideApprovals(asking.seq).length > 0;
  const p = pendingAsk(asideEvents(a).events);
  return !!p && !isDismissed(asideAskKey(chat, a), p.ask);
}
