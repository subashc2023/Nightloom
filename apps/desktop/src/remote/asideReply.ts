/**
 * Item 1297c (his rule: every main-chat surface exists in asides too, phone included): the phone aside's pieces that
 * the phone's main chat draws under and around a reply, read from what the host told of the answer.
 */
import { shortModel, type AsideFigures } from "./client";
import { helperSum, withHelpers } from "../lib/helperSpend";
import { kTokens } from "./look";

/**
 * The line under an aside's answer, as `replyLine` says it under a chat's reply: "opus 5.5 · 1,240 out · $0.04 ·
 * 2 helpers". The figure is the answer's output (a chat's own line falls back to it too: an aside's share of the
 * context is not in the chat's log); the cost is what the answer itself added (`added`, item 675), never the fork's
 * whole-chat figure. "" when the host told nothing.
 */
export function asideReplyLine(f: AsideFigures | null | undefined): string {
  if (!f) return "";
  const parts = [shortModel(f.model)];
  const out = f.usage?.output_tokens ?? 0;
  if (out > 0) parts.push(`${out.toLocaleString("en-US")} out`);
  const all = withHelpers(f.added ?? null, f.helpers ?? null);
  if (all != null) parts.push(all > 0 && all < 0.01 ? `$${all.toFixed(4)}` : `$${all.toFixed(2)}`);
  const n = helperSum(f.helpers ?? null)?.runs ?? 0;
  if (n > 0) parts.push(`${n} helper${n === 1 ? "" : "s"}`);
  return parts.filter(Boolean).join(" · ");
}

/** The aside thread's context dial: the newest answer's context out of the chat's window, or null when either is
 *  unknown. `value` is the dial's percent, as the header dial's. */
export function asideContext(f: AsideFigures | null | undefined, limit: number | null | undefined): { used: number; share: number; value: string; words: string } | null {
  const used = f?.context ?? null;
  if (!used || !limit || limit <= 0) return null;
  const share = Math.min(1, used / limit);
  return { used, share, value: String(Math.round(share * 100)), words: `Aside context: ${kTokens(used)} of ${kTokens(limit)}` };
}
