/**
 * Item 1173: a compacted chat seen two ways — the model's view (the Summary the model started from and the turns
 * since) or the whole chat (every turn, as the transcript draws it today; all of it is kept in the chat's log,
 * `~/.nightloom/projects/<project>/sessions/<chat>.jsonl`). The view, and the Summary's folds, are kept per chat
 * (`keptFolds`, practices §7). His pick (blocker 2476): B3, the Summary on Home's Steps rail, called "Summary".
 */
import { handOffsOf, type HandOff } from "./home";
import { liveCompaction } from "./autoCompact";
import { keptGet, keptSet } from "./keptFolds.svelte";
import type { SessionEvent } from "./types";

export type ChatView = "model" | "whole";

/** The chat's view; Whole chat until he picks Model's view. */
export function viewOf(chat: string | null | undefined): ChatView {
  if (!chat) return "whole";
  return keptGet(`${chat}|fullHistory:view`, "whole") === "model" ? "model" : "whole";
}
export function setView(chat: string | null | undefined, v: ChatView): void {
  if (chat) keptSet(`${chat}|fullHistory:view`, v, "whole");
}

/** Whether the Summary's section `i` is open (the first is open until folded). */
export function sectionOpen(chat: string | null | undefined, at: string, i: number): boolean {
  return keptGet(`${chat ?? ""}|summary:${at}:${i}`, i === 0);
}
export function toggleSection(chat: string | null | undefined, at: string, i: number): void {
  keptSet(`${chat ?? ""}|summary:${at}:${i}`, !sectionOpen(chat, at, i), i === 0);
}

export interface SummarySection {
  title: string;
  body: string;
  /** Its bullet count (1 for prose, 0 when empty). */
  items: number;
  /** His own words, copied by code: drawn as his rows. */
  his: boolean;
}

/** The summary's sections: each `## N. Title` and the text under it. What comes before the first one (the rules
 *  the model is given and where the record is) is its own first section; a lone `# …` title line is dropped. */
export function summarySections(brief: string): SummarySection[] {
  const out: SummarySection[] = [];
  const count = (b: string) => (b.match(/^\s*[-*] /gm) ?? []).length || (b.trim() ? 1 : 0);
  const chunks = brief.split(/^## /m);
  const lead = chunks
    .shift()!
    .replace(/^# .*\n?/, "")
    .trim();
  if (lead) out.push({ title: chunks.length ? "How it starts" : "Summary", body: lead, items: count(lead), his: false });
  for (const chunk of chunks) {
    const t = chunk.trim();
    if (!t) continue;
    const nl = t.indexOf("\n");
    const title = (nl < 0 ? t : t.slice(0, nl)).replace(/^\d+\.\s*/, "").trim();
    const body = nl < 0 ? "" : t.slice(nl + 1).trim();
    out.push({ title, body, items: count(body), his: /^his messages/i.test(title) });
  }
  return out;
}

export interface Part {
  /** The compaction that ended this part (null: the live part). */
  end: HandOff | null;
  /** Tokens this part added to the chat (about: the summary it started from taken off, chars ÷ 4). */
  tokens: number;
  live: boolean;
}

/** The chat's parts, oldest first: one per compaction that stands, then the live part. Empty with no compaction. */
export function partsOf(evs: readonly SessionEvent[], used: number | null): Part[] {
  const cs = handOffsOf(evs).filter((h) => h.reason === "compact" && !h.undone);
  if (cs.length === 0 || !liveCompaction(evs)) return [];
  const seed = (h: HandOff | undefined) => (h ? Math.round(h.brief.length / 4) : 0);
  const parts: Part[] = cs.map((h, k) => ({ end: h, tokens: Math.max(0, h.context - seed(cs[k - 1])), live: false }));
  parts.push({ end: null, tokens: used ?? 0, live: true });
  return parts;
}

export function wholeOf(parts: readonly Part[]): number {
  return parts.reduce((s, p) => s + p.tokens, 0);
}

/** The first drawn item in Model's view: the first item logged after the live compaction (`items.length` when
 *  none is), or 0 in Whole chat or with no live compaction. */
export function modelFloor(items: readonly { index: number }[], liveIndex: number | null, view: ChatView): number {
  if (view !== "model" || liveIndex == null) return 0;
  const at = items.findIndex((it) => it.index > liveIndex);
  return at < 0 ? items.length : at;
}
