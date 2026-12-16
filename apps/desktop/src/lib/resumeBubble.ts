/**
 * Item 1294b (his words, blocker 2722: "in the msg that i send instead of it jus being the plaintext … it can follow
 * suit w the other examples of like speical text being sent as my msg"): the message the limit card's Continue sends
 * is drawn on his side as a card — like the hand-off's (item 706) — never as a wall of plain text. Two messages can
 * go: the limit resume (`limit.ts` `resumeMessage`, the same words as Rust's `serve::resume_message`) and a
 * continue-later's (`chatResume.ts` `continueMessage`). The text stays as sent; only the drawing changes.
 */

/** The first sentence of `resumeMessage` — its words are fixed (tested against it). */
export const RESUME_HEAD = "The last turn was paused by the plan's usage limit and the window has now reset.";
/** The start of `continueMessage`. */
export const CONTINUE_HEAD = "[Nightloom, not from Swaraag: you asked to be continued at this time";

export interface ResumeMessage {
  /** `limit`: the plan's usage limit stopped it; `asked`: the chat asked to be continued at a time. */
  kind: "limit" | "asked";
  /** Subagents named to be picked up (limit only). */
  agents: number;
  /** What the chat said to do next (asked only), or "". */
  next: string;
  /** The whole message, as sent. */
  text: string;
}

export function parseResumeMessage(text: string): ResumeMessage | null {
  const body = (text ?? "").trim();
  if (body.startsWith(RESUME_HEAD)) {
    const m = body.match(/(One subagent|(\d+) subagents) stopped on the limit/);
    return { kind: "limit", agents: m ? (m[2] ? Number(m[2]) : 1) : 0, next: "", text: body };
  }
  if (body.startsWith(CONTINUE_HEAD)) {
    const m = body.match(/You said what to do next: ([\s\S]*?) Continue the work from where you stopped/);
    return { kind: "asked", agents: 0, next: m ? m[1].trim() : "", text: body };
  }
  return null;
}
