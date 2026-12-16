/**
 * Item 1300 (2026-12-15, his "doesn't just like general intro prompt and stuff already get you like forty K? This has
 * to be a fucking lie"): a context figure with no measured reply behind it — a chat right after its compaction, an
 * aside that kept no token counts — read the thread's text alone (characters ÷ 4, or the seed ÷ 3) and left out the
 * fixed part every request carries: the system prompt, the tools, CLAUDE.md, memory (tens of k).
 *
 * The fixed part is measured, not guessed: a chat's first reply that reported usage carried that prefix plus a short
 * thread, so `prefix = that reply's context − its thread's text` (characters ÷ 4). The estimate is then
 * `prefix + the thread now`. Each chat's reading is kept (and the newest of any chat, for one with none yet); with
 * no reading anywhere the figure is not drawn — "measured on the next reply" instead of a small number.
 *
 * Pure but for the small kept table (`rememberPrefix` / `knownPrefix`), which is in memory and localStorage when
 * there is one (the phone's page keeps its own).
 */
import type { SessionEvent } from "./types";
import { estimateTokens } from "./tokens";
import { liveCompaction } from "./autoCompact";
import { liveFlags } from "./liveFlags";

/** A measured fixed prefix and where it came from (the tooltip says so). */
export interface Prefix {
  tokens: number;
  /** Plain words: "this chat's first reply" / "another chat's first reply". */
  from: string;
}

/** The text one event adds to a request (what characters ÷ 4 is taken over). */
function eventText(e: SessionEvent): string {
  const x = e as SessionEvent & { text?: string; content?: unknown; blocks?: { type: string; text?: string; input?: unknown }[] };
  if (e.event === "user_message") return typeof x.text === "string" ? x.text : "";
  if (e.event === "tool_result") return typeof x.content === "string" ? x.content : JSON.stringify(x.content ?? "");
  if (e.event === "assistant_message") {
    let s = "";
    for (const b of x.blocks ?? []) {
      if (typeof b.text === "string") s += b.text;
      else if (b.type === "tool_use") s += JSON.stringify(b.input ?? {});
    }
    return s;
  }
  return "";
}

/**
 * The fixed prefix a chat's requests carry, from its log: the first reply that reported usage after a fresh start
 * (the log's start, or a hand-off / compaction, whose brief is the new session's first message), less the thread it
 * answered (the brief, his messages, its replies, its tools' results up to and including it). The newest such
 * reading wins (the system prompt and tools as they are now); null when no reply measured one. A first reply is
 * used because its thread is shortest, so the characters ÷ 4 part is smallest.
 */
export function fixedPrefixOf(events: readonly SessionEvent[]): number | null {
  let thread = 0;
  let awaiting = true;
  let found: number | null = null;
  // Item 1324: live events only — a compaction a rewind took back (a redo of the message before it) is no fresh
  // start, and the replies after that rewind ran on the full chat; read as a fresh start they made a ~285k
  // "fixed prefix", so the dial read ~293k right after a later compaction. ~~every event, live or not~~
  const live = liveFlags(events as SessionEvent[]);
  for (const [i, e] of events.entries()) {
    if (!live[i]) continue;
    if (e.event === "hand_off") {
      const brief = (e as SessionEvent & { brief?: string }).brief;
      thread = estimateTokens(typeof brief === "string" ? brief : "");
      awaiting = true;
      continue;
    }
    if (!awaiting) continue;
    thread += estimateTokens(eventText(e));
    if (e.event !== "assistant_message") continue;
    const u = (e as SessionEvent & { usage?: { input_tokens: number; output_tokens: number } | null }).usage;
    if (!u || (u.input_tokens <= 0 && u.output_tokens <= 0)) continue;
    found = Math.max(0, u.input_tokens + u.output_tokens - thread);
    awaiting = false;
  }
  return found;
}

const KEY = "nightloom.fixedPrefix.v1";
type Table = { byChat: Record<string, number>; newest: { chat: string; tokens: number } | null };
let table: Table | null = null;

function store(): Storage | null {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}
function load(): Table {
  if (table) return table;
  table = { byChat: {}, newest: null };
  try {
    const raw = store()?.getItem(KEY);
    if (raw) {
      const t = JSON.parse(raw) as Partial<Table>;
      table = { byChat: t.byChat ?? {}, newest: t.newest ?? null };
    }
  } catch {
    // An unreadable table starts empty.
  }
  return table;
}

/** Keep `chat`'s measured prefix (no-op for null or unchanged). */
export function rememberPrefix(chat: string | null | undefined, tokens: number | null): void {
  if (!chat || tokens == null || tokens <= 0) return;
  const t = load();
  if (t.byChat[chat] === tokens && t.newest?.chat === chat) return;
  t.byChat[chat] = tokens;
  t.newest = { chat, tokens };
  try {
    store()?.setItem(KEY, JSON.stringify(t));
  } catch {
    // Kept in memory only.
  }
}

/** The prefix for `chat`: its own reading (from `events` when given, else kept), else the newest of any chat. */
export function knownPrefix(chat: string | null | undefined, events?: readonly SessionEvent[] | null): Prefix | null {
  const own = events ? fixedPrefixOf(events) : null;
  if (own != null) {
    rememberPrefix(chat, own);
    return { tokens: own, from: "this chat's first reply" };
  }
  const t = load();
  if (chat && t.byChat[chat] != null) return { tokens: t.byChat[chat]!, from: "this chat's first reply" };
  if (t.newest) return { tokens: t.newest.tokens, from: "another chat's first reply (no reading of this one yet)" };
  return null;
}

/** For the suite: forget the kept table. */
export function resetPrefixes(): void {
  table = { byChat: {}, newest: null };
  try {
    store()?.removeItem(KEY);
  } catch {
    // nothing kept
  }
}

/**
 * A chat sitting on its live compaction with no measured reply since: what its next request carries — the fixed
 * prefix plus the seed (characters ÷ 4) — or `pending` when no prefix reading exists anywhere. Null: not seeded
 * (a reply measured it, or there is no live compaction).
 */
export function seededContext(
  events: readonly SessionEvent[],
  prefix: Prefix | null,
): { used: number; prefix: Prefix; seed: number } | { pending: true } | null {
  const h = liveCompaction(events);
  if (!h) return null;
  for (let i = h.index + 1; i < events.length; i++) {
    const e = events[i] as SessionEvent & { usage?: { input_tokens: number; output_tokens: number } | null };
    if (e.event === "assistant_message" && e.usage && (e.usage.input_tokens > 0 || e.usage.output_tokens > 0)) return null;
  }
  if (!prefix) return { pending: true };
  const seed = estimateTokens(h.brief);
  return { used: prefix.tokens + seed, prefix, seed };
}

/** The legend's tooltip for a figure estimated as prefix + thread. */
export function prefixTip(p: Prefix, what: "the summary" | "the thread"): string {
  return `Estimated: the fixed prefix (system prompt, tools, CLAUDE.md, memory — ~${Math.round(p.tokens / 1000)}k, measured from ${p.from}) plus ${what}'s text (characters ÷ 4). The next reply measures it.`;
}

/** What the dial says when there is nothing to estimate from. */
export const MEASURED_NEXT = "measured on the next reply";
