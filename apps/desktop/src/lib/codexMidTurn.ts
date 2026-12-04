/**
 * Which of a ChatGPT chat's messages were sent into a running reply (Send
 * now) — the 1121 review's finding 1. Codex's history can only be cut where
 * a turn starts, so Rewind, Edit and Redo at such a message are greyed with
 * `CODEX_MID_TURN` and Rust refuses them too
 * (`codex::thread_sync::sent_mid_turn`, which this mirrors). Pure, for the
 * suite.
 *
 * Read off the log: a turn's opening message is followed at once by its
 * Codex mark (or a fork's), or by Nightloom's stand-in when the turn never
 * started; a steer is followed by the rest of the reply. Only where a mark
 * with a turn (`<thread>#<turn>`) is in force — item 1120's chats never
 * steered.
 */
import { isStandIn } from "./replyFooter";
import type { SessionEvent } from "./types";

const AGENT = "codex";

/** The turn a Codex mark names, or null (`<thread>`, `<thread>!fork`, none). */
function markTurn(id: string): string | null {
  const rest = id.endsWith("!fork") ? id.slice(0, -"!fork".length) : id;
  const hash = rest.indexOf("#");
  if (hash <= 0) return null;
  const turn = rest.slice(hash + 1);
  return turn.length > 0 ? turn : null;
}

/** Whether an assistant line is Nightloom's stand-in (`is_unanswered_stand_in`). */
function standIn(e: Extract<SessionEvent, { event: "assistant_message" }>): boolean {
  const texts = e.blocks.flatMap((b) => (b.type === "text" ? [b.text] : []));
  if (texts.length !== e.blocks.length) return false;
  return isStandIn(texts, e.stop_reason) && !e.usage?.input_tokens && !e.usage?.output_tokens;
}

/** The log indexes of the live user messages sent into a running reply. `live` is `liveFlags(events)`. */
export function codexMidTurn(events: readonly SessionEvent[], live: readonly boolean[]): Set<number> {
  const out = new Set<number>();
  // The turn of the newest live Codex mark so far; null when none or it names no turn.
  let turn: string | null = null;
  // A user message waiting for its first telling event.
  let pending: number | null = null;
  const settle = (mid: boolean) => {
    if (pending !== null && mid) out.add(pending);
    pending = null;
  };
  events.forEach((e, i) => {
    if (!live[i]) return;
    switch (e.event) {
      case "agent_session":
        settle(false);
        turn = e.agent === AGENT ? markTurn(e.id) : null;
        break;
      case "hand_off":
        settle(false);
        turn = null;
        break;
      case "auto_hand_off":
      case "compaction":
        settle(false);
        break;
      case "user_message":
        settle(false);
        pending = turn !== null ? i : null;
        break;
      case "assistant_message":
        settle(!standIn(e));
        break;
      case "tool_result":
        settle(true);
        break;
      default:
        break;
    }
  });
  return out;
}
