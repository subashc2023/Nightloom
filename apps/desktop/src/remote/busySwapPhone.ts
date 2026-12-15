/**
 * Item 1271: the phone's half of the busy-stretch card — read and answered through the chat's `act` route (op
 * `busy_swap`, handled by the Mac's `remoteHandlers.ts`; the Mac makes the summary and does the swap). Its own file
 * so the phone page changes by a few lines only. The words are the Mac's (`lib/busySwap.ts`).
 */
import type { ChatAction, ActReply } from "./client";
import type { BusyOffer } from "../lib/busySwap";

export interface Acts {
  act(chat: string, action: ChatAction, project?: string | null): Promise<ActReply>;
}

/** The reply's note → the card: JSON from the Mac, "none" (or an older Mac's anything else) is no card. */
export function offerOf(reply: { note?: string } | null | undefined): BusyOffer | null {
  const n = reply?.note;
  if (!n || n === "none" || !n.startsWith("{")) return null;
  try {
    const o = JSON.parse(n) as BusyOffer;
    return o && typeof o.chat === "string" && o.figures ? o : null;
  } catch {
    return null;
  }
}

/** Read the chat's card; null when there is none or the host cannot say (an older Mac, offline). */
export async function readSwap(via: Acts | null | undefined, chat: string, project: string | null): Promise<BusyOffer | null> {
  if (!via) return null;
  try {
    return offerOf(await via.act(chat, { op: "busy_swap" }, project));
  } catch {
    return null;
  }
}

/** His answer; the Mac's sentence for an accept, or throws its reason. */
export async function answerSwap(via: Acts, chat: string, project: string | null, answer: "accept" | "dismiss"): Promise<string | null> {
  const r = await via.act(chat, { op: "busy_swap", answer }, project);
  return answer === "accept" ? (r.note ?? null) : null;
}
