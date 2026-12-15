/**
 * Item 1265 (his decision, 2026-12-14): a Claude Code aside is its own thread, pinned where it branched off the main
 * chat. The main chat's replies since then go in ONLY when he ticks "add main chat updates" on the message he sends —
 * per message, off by default — inserted at that moment as text before his words, labelled, in order, so the
 * thread's chronology stays true. This module builds that block from the main chat's log and prices it.
 *
 * Pure: the aside composer, the send path and the suite read it. The phone's server builds the same label format
 * (`Meanwhile in the main chat — replies 11–15:`), from the chat's log there.
 */
import { liveFlags } from "./liveFlags";
import { estimateTokens } from "./tokens";
import { nextSendCost, chipNextLine, nextTitle, usd, type ChipRates } from "./cachePrice";
import type { SessionEvent } from "./types";

/** One finished reply of the main chat: its number (1-based, in the live log's order), his message and the reply's
 *  final text — no thinking, no tool calls. */
export interface MainReply {
  n: number;
  user: string;
  reply: string;
}

/** His message's words, or what it carried when it has none. */
function userWords(e: Extract<SessionEvent, { event: "user_message" }>): string {
  const t = e.text.trim();
  if (t) return t;
  const n = (e.images?.length ?? 0) + (e.documents?.length ?? 0);
  return n > 0 ? `(sent ${n} attachment${n === 1 ? "" : "s"}, no text)` : "(empty message)";
}

/**
 * The main chat's finished replies, oldest first: each live message of his with at least one reply after it; the
 * reply's text is its turn's last answer that has text. `busy`: the chat's newest turn is still running — it is not
 * finished, so it is left out (a pinned aside branches at the last finished reply).
 */
export function mainReplies(events: readonly SessionEvent[], busy: boolean): MainReply[] {
  const live = liveFlags(events as SessionEvent[]);
  const turns: { user: string; reply: string | null; answered: boolean }[] = [];
  for (let i = 0; i < events.length; i++) {
    if (!live[i]) continue;
    const e = events[i]!;
    if (e.event === "user_message") turns.push({ user: userWords(e), reply: null, answered: false });
    else if (e.event === "assistant_message") {
      const cur = turns[turns.length - 1];
      if (!cur) continue;
      cur.answered = true;
      const text = e.blocks
        .flatMap((b) => (b.type === "text" ? [b.text] : []))
        .join("")
        .trim();
      if (text) cur.reply = text;
    }
  }
  if (busy && turns.length > 0) turns.pop();
  return turns.filter((t) => t.answered).map((t, i) => ({ n: i + 1, user: t.user, reply: t.reply ?? "(no text — tool calls only)" }));
}

/** How many finished replies the main chat has (`mainReplies`' length). */
export function mainReplyCount(events: readonly SessionEvent[], busy: boolean): number {
  return mainReplies(events, busy).length;
}

/** The replies after `sync` (the count the thread has seen). A main chat rewound below `sync` has nothing new: the
 *  thread's mark is clamped to what is there (`clampSync`). */
export function updatesSince(replies: readonly MainReply[], sync: number | null | undefined): MainReply[] {
  return replies.slice(clampSync(sync, replies.length));
}

/** `sync` within 0…`count`: a main chat rewound past the thread's mark reads as nothing new. */
export function clampSync(sync: number | null | undefined, count: number): number {
  const s = typeof sync === "number" && Number.isFinite(sync) ? Math.max(0, Math.floor(sync)) : count;
  return Math.min(s, count);
}

/** "reply 12" or "replies 11–15". */
export function repliesLabel(list: readonly MainReply[]): string {
  if (list.length === 0) return "no replies";
  const a = list[0]!.n;
  const b = list[list.length - 1]!.n;
  return a === b ? `reply ${a}` : `replies ${a}–${b}`;
}

/**
 * The labelled block put before his words: `Meanwhile in the main chat — replies 11–15:`, then each turn in order
 * (his message, the reply's final text). Empty string with nothing to add.
 */
export function updatesBlock(list: readonly MainReply[]): string {
  if (list.length === 0) return "";
  const turns = list.map((r) => `[Main chat, reply ${r.n}]\nThe user wrote:\n${r.user}\n\nThe reply:\n${r.reply}`).join("\n\n");
  return `Meanwhile in the main chat — ${repliesLabel(list)}:\n\n${turns}\n\n(End of the main chat's updates. The user's message in this aside follows.)`;
}

/** His words with the block in front (none: his words alone). */
export function withUpdates(block: string, words: string): string {
  return block ? `${block}\n\n${words}` : words;
}

/** The control's label: `+ main chat updates · 5 replies · ≈ $0.12` (no price without rates). */
export function updatesLabel(count: number, tokens: number, rates: ChipRates | null | undefined): string {
  const price = rates ? ` · ≈ ${usd((tokens * rates.write) / 1e6)}` : "";
  return `+ main chat updates · ${count} ${count === 1 ? "reply" : "replies"}${price}`;
}

/** What the block adds to the send, in tokens (an estimate: characters over four). */
export function updatesTokens(block: string): number {
  return block ? estimateTokens(block) : 0;
}

/**
 * A pinned thread's next-send estimate (its own session, not the chat's): the newest answer's context (prompt plus
 * output, `AsideTurn.context`) read back warm or written cold, plus `draft` tokens of new input. Null with no
 * context known or no rates.
 */
export function pinnedEstimate(
  turns: readonly { context?: number }[],
  rates: ChipRates | null | undefined,
  warm: boolean,
  draft = 0,
): { line: string; title: string; usd: number; warm: number; cold: number } | null {
  if (!rates) return null;
  let ctx: number | null = null;
  for (let i = turns.length - 1; i >= 0; i--) {
    const c = turns[i]!.context;
    if (typeof c === "number" && c > 0) {
      ctx = c;
      break;
    }
  }
  if (ctx === null) return null;
  const usage = { input_tokens: ctx, output_tokens: 0 };
  const c = nextSendCost(usage, rates, draft);
  return { line: chipNextLine(c, warm), title: nextTitle(usage, rates, warm, draft), usd: warm ? c.warm : c.cold, warm: c.warm, cold: c.cold };
}

/** Item 1265: said when a pinned aside was opened while a main turn ran (`pin.mid_turn`). */
export const MID_TURN_NOTE = "Branched at the main chat's last finished reply — the turn running then is not in this aside.";

/** The header tip's extra line for a mid-turn branch (`Aside.cli.midTurn`), else nothing. */
export function asideMidTurnTip(a: { cli?: { midTurn?: boolean } | null } | null | undefined): string {
  return a?.cli?.midTurn ? `\n${MID_TURN_NOTE}` : "";
}
