/**
 * What an aside's next question re-sends of its own (item 1266, step 1).
 *
 * A Claude Code aside is a fresh fork of the chat at its newest message on
 * every question (`asideQuote.ts` `asideFollowUp`): the chat's history is
 * read from the chat's cache, but the aside's own earlier exchanges travel
 * as new text in the question and are written again — at the cache-write
 * rate — every time. Measured on his chats (1265-1266 report, 2026-12-14):
 * the reads stayed flat at the chat's prefix while the writes grew with the
 * thread, ~26k a question by the 25th exchange of one thread. The chip's
 * price counts these tokens; this module counts them, as the words that
 * would go now (`asideCarryText`) plus the earlier attachments a follow-up
 * re-sends (`followUpAside`'s `earlier`).
 *
 * Pure: the Mac's composer, the right rail and the card, and the phone's
 * aside sheet all take it from here.
 */
import { asideCarryText, asideFollowUp, type AsideParent, type AsidePrior, type AsideQuote } from "./asideQuote";
import { draftSendTokens, type DraftFile } from "./draftCost";

/** A chips-only question's stand-in (`ATTACHMENTS_ONLY` in `state/asides.svelte.ts`; its few tokens only). */
const CHIPS_ONLY = "(The user sent only the attachments above.)";

/** The parts of an aside thread the carry is built from. */
export interface CarryThread {
  quote: AsideQuote | null;
  parent?: AsideParent | null;
  /** Item 1265: a pinned thread with its own saved session re-sends none of its own (its session holds it). */
  cli?: { session?: string } | null;
  turns: readonly { question: string; partial: string; attachments?: readonly { data?: string }[] }[];
}

/**
 * Tokens the thread's next question re-sends beyond his new words: its
 * passage, the asides it branched from and its answered exchanges, framed
 * as a follow-up frames them, plus the earlier attachments with data. 0 for
 * a plain first question (it sends his words alone). An estimate (`~`):
 * `estimateTokens` on the text, `fileTokens` on the files.
 */
export function asideCarryTokens(a: CarryThread | null | undefined): number {
  if (!a || a.cli?.session) return 0;
  const prior: AsidePrior[] = a.turns.filter((t) => t.partial.trim()).map((t) => ({ question: t.question || CHIPS_ONLY, answer: t.partial }));
  const chain = a.parent?.chain.length ?? 0;
  if (prior.length === 0 && chain === 0 && !a.quote) return 0;
  const files = a.turns.flatMap((t) => t.attachments ?? []).filter((c) => !!c.data) as unknown as DraftFile[];
  return draftSendTokens(asideCarryText(a, prior, ""), files, "claude-code");
}

/** One thread as the phone's list has it (`remote/client.ts` `AsideThread`). */
export interface ListThread {
  open: boolean;
  quote?: string | null;
  turns: readonly { question: string; answer: string; asking?: boolean }[];
}

/** One row of the flat list an older host serves (`remote/client.ts` `AsideRow`). */
export interface ListRow {
  thread?: number | null;
  open?: boolean;
  question: string;
  answer: string;
  asking?: boolean;
}

/** The list as threads: a flat list's open rows grouped by their thread, in order. */
function asThreads(list: readonly (ListThread | ListRow)[]): ListThread[] {
  const out: ListThread[] = [];
  const byId = new Map<number, ListThread>();
  for (const x of list) {
    if ("turns" in x && Array.isArray(x.turns)) {
      out.push(x);
      continue;
    }
    const r = x as ListRow;
    const open = r.open ?? r.thread != null;
    const turn = { question: r.question, answer: r.answer, asking: r.asking };
    const had = r.thread != null ? byId.get(r.thread) : undefined;
    if (had) {
      (had.turns as { question: string; answer: string; asking?: boolean }[]).push(turn);
      continue;
    }
    const t: ListThread = { open, turns: [turn] };
    if (r.thread != null) byId.set(r.thread, t);
    out.push(t);
  }
  return out;
}

/**
 * The phone's figure: the thread a question from the phone's aside sheet
 * continues — the server's `composer_thread`: open, about no passage, with
 * an answer, not answering; the list's last such (open cards come last,
 * newest last) — and what it re-sends, framed as the server frames it
 * (`aside_store::thread_question_text`). 0 when the next question opens a
 * new thread. A branched aside's parent chain is not in the list: left out.
 */
export function phoneCarryTokens(list: readonly (ListThread | ListRow)[] | null | undefined): number {
  if (!Array.isArray(list)) return 0;
  const on = [...asThreads(list)].reverse().find((t) => t.open && !t.quote && t.turns.some((x) => x.answer.trim()) && !t.turns.some((x) => x.asking));
  if (!on) return 0;
  const prior: AsidePrior[] = on.turns.filter((t) => t.answer.trim()).map((t) => ({ question: t.question || CHIPS_ONLY, answer: t.answer }));
  return draftSendTokens(asideFollowUp(null, prior, ""), [], "claude-code");
}

/** The tooltip's line for it, or "" with none: `Includes this aside's own ~26k, re-sent each question`. */
export function carryNote(tokens: number): string {
  if (tokens <= 0) return "";
  const k = tokens >= 1000 ? `${(tokens / 1000).toFixed(tokens >= 10_000 ? 0 : 1)}k` : `${tokens}`;
  return `Includes this aside's own ~${k}, re-sent each question`;
}
