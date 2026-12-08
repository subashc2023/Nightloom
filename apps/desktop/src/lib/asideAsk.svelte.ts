/**
 * An aside's approval cards (nightshift item 919, his bug 2026-11-23): a
 * call an aside makes that the chat would ask about waits in the aside's
 * hook, and the app says so with `aside-ask` (`{seq, call, reason}`, the
 * call `null` once it is answered or gone). The card is the chat's own
 * (`ApprovalPrompt`, `PlaywrightCard`), drawn in the aside's transcript;
 * its answer goes to the aside alone (`answer_aside_ask`), so approving in
 * the aside approves nothing in the chat.
 */
import { emit, listen } from "@tauri-apps/api/event";
import * as api from "./api";
import type { ApprovalDecision, ApprovalRequest } from "./types";

interface AsideAskEvent {
  seq: number;
  call: { id: string; name: string; input?: unknown } | null;
  reason?: string | null;
}

/** The card each asking aside waits on, by its `seq`. */
export const asideAsks = $state({ bySeq: {} as Record<number, ApprovalRequest> });

const NONE: ApprovalRequest[] = [];

/** The cards for the aside exchange `seq` (none, or one). */
export function asideApprovals(seq: number | undefined): ApprovalRequest[] {
  if (seq === undefined) return NONE;
  const r = asideAsks.bySeq[seq];
  return r ? [r] : NONE;
}

/**
 * Item 1217: what the phone is told of an aside's card, on the relayed
 * `aside-event` stream — `{kind: "ask", seq, call}`, the call `null` once
 * answered or gone — so an aside asked from the phone shows its card there
 * too (asides mirror the chat). The phone answers through `/approve`, which
 * lands in `resolveApproval` here and falls through to the aside's answer.
 */
export function phoneAsideAsk(e: AsideAskEvent): { kind: "ask"; seq: number; call: AsideAskEvent["call"]; reason?: string } {
  // Item 1228: the model's reason too (a Playwright card shows it), as the Mac's card has it.
  return {
    kind: "ask",
    seq: e.seq,
    call: e.call ? { id: e.call.id, name: e.call.name, input: e.call.input ?? {} } : null,
    ...(e.call && e.reason ? { reason: e.reason } : {}),
  };
}

/** An `aside-ask` taken in. */
export function applyAsideAsk(e: AsideAskEvent): void {
  void Promise.resolve()
    .then(() => emit("aside-event", phoneAsideAsk(e)))
    .catch(() => {
      // Outside the app (the suite): no relay.
    });
  const next = { ...asideAsks.bySeq };
  if (e.call) {
    next[e.seq] = {
      id: e.call.id,
      name: e.call.name,
      input: e.call.input ?? {},
      effect: "mutating",
      aside: e.seq,
      ...(e.reason ? { reason: e.reason } : {}),
    };
  } else delete next[e.seq];
  asideAsks.bySeq = next;
}

/**
 * His answer on an aside's card; `false` when `id` is no aside's card (the
 * chat's own then answers it). "Allow for this chat" and "Not now" are not
 * offered on an aside's card; were one sent, it is an Allow once / a Deny.
 */
export async function resolveAsideApproval(
  id: string,
  decision: ApprovalDecision,
  reason?: string,
  /** Item 982: a question card's answers (the allow's `updatedInput`), as the chat's card sends them. */
  answer?: unknown,
): Promise<boolean> {
  const req = Object.values(asideAsks.bySeq).find((r) => r.id === id);
  if (!req || req.aside === undefined) return false;
  const seq = req.aside;
  const next = { ...asideAsks.bySeq };
  delete next[seq];
  asideAsks.bySeq = next;
  const word = decision === "allow" || decision === "always" ? "allow" : "deny";
  try {
    if (word === "allow" && answer !== undefined) await api.answerAsideAsk(seq, id, word, undefined, answer);
    else await api.answerAsideAsk(seq, id, word, word === "deny" ? reason : undefined);
  } catch {
    // The aside ended under the card: its hook was answered with a refusal.
  }
  return true;
}

let started = false;

/** Listen to `aside-ask`; every caller after the first is a no-op. */
export async function startAsideAsks(): Promise<void> {
  if (started) return;
  started = true;
  try {
    await listen<AsideAskEvent>("aside-ask", (e) => applyAsideAsk(e.payload));
  } catch {
    // Outside the app (the suite): no events.
  }
}
