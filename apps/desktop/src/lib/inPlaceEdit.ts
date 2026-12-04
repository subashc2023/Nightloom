/**
 * Item 1117 (his report 2026-12-03): he sent a message, pressed Stop before
 * any reply showed, edited it and sent again — and got a fork with a
 * "Make main" pill, though there was no output to branch from. Now, when
 * the turn being replaced shows nothing, edit-and-send replaces the message
 * in place: a `rewind` to before it (so the CLI resumes from before it, as
 * every rewind does, and the model never sees the abandoned words), then
 * the edited words sent in the same chat. The earlier words stay readable
 * behind a ‹ 1/2 › on the message. Partial output keeps today's fork
 * (blocker 2446). Pure, so the suite pins every case.
 *
 * "No output" is his rule (blocker 2446, answered 2026-12-03 10:38 AM): no
 * reply text has started. Thinking, tool calls and file edits are not
 * output — "not if it's still in thinking and editing files" — so a turn
 * stopped there is replaced in place too. What its tools did stays on disk:
 * the rewind cuts the log and the CLI's history, never the files (the
 * Rewind dialog's file restore is a separate step this never takes).
 * Also not in place: a later message of his, a compaction or a hand-off
 * after it.
 */
import { isStandIn } from "./replyFooter";
import { liveFlags } from "./state.svelte";
import type { SessionEvent } from "./types";

/** Whether a reply is item 361's stand-in — Nightloom's own "Stopped before
 *  any reply arrived." / "No reply: …", written when a turn ends before the
 *  model said anything — and so no output (item 1150: Stop ~2 s after Send
 *  logged it, and its text block made the edit fork). The same test as
 *  `is_unanswered_stand_in` in nightloom-core: the words, a stopped or
 *  failed end, and no usage — the model's own text with those words is
 *  still output. */
function standIn(e: Extract<SessionEvent, { event: "assistant_message" }>): boolean {
  const blocks = e.blocks ?? [];
  const texts = blocks.flatMap((b) => (b.type === "text" ? [b.text] : []));
  if (texts.length !== blocks.length || !isStandIn(texts, e.stop_reason)) return false;
  return !e.usage || (e.usage.input_tokens === 0 && e.usage.output_tokens === 0);
}

/** Events after his message that are not part of what he reads. */
const SILENT = new Set<SessionEvent["event"]>([
  "assistant_message", // judged by its blocks below
  "tool_result", // a tool's run is not reply text (blocker 2446)
  "agent_session",
  "title",
  "todo_state",
  "prompt_layers",
  "kind",
  "folders",
  "thread",
  "edit",
  "elide",
  "unelide",
  "chapter_edit",
  "rewind",
  "unrewind",
  "unknown",
]);

/** Whether events `from..to` (exclusive) show reply text, or anything
 *  else that is not part of the stopped turn; `live` limits it to the
 *  events still standing, or null for all of them (a rewound range). */
function showsOutput(events: SessionEvent[], from: number, to: number, live: boolean[] | null): boolean {
  for (let i = from; i < to; i++) {
    if (live && !live[i]) continue;
    const e = events[i];
    if (!e) continue;
    if (!SILENT.has(e.event)) return true;
    if (e.event !== "assistant_message" || standIn(e)) continue;
    for (const b of e.blocks ?? []) if (b.type === "text" && b.text.trim()) return true;
  }
  return false;
}

/**
 * Whether editing and sending his message at `index` replaces it in place:
 * it is his last live message and nothing live after it shows output.
 */
export function replacesInPlace(events: SessionEvent[], index: number): boolean {
  const live = liveFlags(events);
  if (events[index]?.event !== "user_message" || !live[index]) return false;
  return !showsOutput(events, index + 1, events.length, live);
}

/** The rewinds still standing: not lifted by an `unrewind`. */
function standing(events: SessionEvent[]): boolean[] {
  const lifted = events.map(() => false);
  for (const e of events) if (e.event === "unrewind" && e.of < lifted.length) lifted[e.of] = true;
  return events.map((e, i) => e.event === "rewind" && !lifted[i]);
}

/** The message `index` replaced in place, or null: the latest standing
 *  rewind before it with no message of his between, cut at a message of
 *  his whose turn up to that rewind showed nothing. */
function replacedBy(events: SessionEvent[], index: number, rewinds: boolean[]): number | null {
  for (let r = index - 1; r >= 0; r--) {
    const e = events[r];
    if (e.event === "user_message") return null;
    if (!rewinds[r] || e.event !== "rewind") continue;
    const to = e.to;
    if (to >= r || events[to]?.event !== "user_message") return null;
    for (let k = to + 1; k < r; k++) if (events[k].event === "user_message") return null;
    return showsOutput(events, to + 1, r, null) ? null : to;
  }
  return null;
}

/** The versions of his live message at `index` made in place, oldest first
 *  and ending with `index`; null when it replaced none. */
export function inPlaceVersions(events: SessionEvent[], index: number): number[] | null {
  if (events[index]?.event !== "user_message") return null;
  const rewinds = standing(events);
  const chain = [index];
  const seen = new Set(chain);
  for (let cur = replacedBy(events, index, rewinds); cur !== null && !seen.has(cur); cur = replacedBy(events, cur, rewinds)) {
    chain.unshift(cur);
    seen.add(cur);
  }
  return chain.length > 1 ? chain : null;
}

/** What version `at` (a log index from `inPlaceVersions`) said. */
export function versionText(events: SessionEvent[], at: number): string {
  const e = events[at];
  return e?.event === "user_message" ? e.text : "";
}

/** What version `at` carried besides its words: its images and documents. */
export function versionAttachments(events: SessionEvent[], at: number): { images: NonNullable<Extract<SessionEvent, { event: "user_message" }>["images"]>; documents: NonNullable<Extract<SessionEvent, { event: "user_message" }>["documents"]> } {
  const e = events[at];
  return e?.event === "user_message" ? { images: e.images ?? [], documents: e.documents ?? [] } : { images: [], documents: [] };
}
