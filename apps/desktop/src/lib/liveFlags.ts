import type { SessionEvent } from "./types";

/**
 * Which events still count, after every `rewind` marker in the log.
 *
 * Mirrors `Session::live_flags` exactly, and has to: the backend projects the
 * model's view from its copy and the transcript is projected from this one,
 * so the two disagreeing means the user is reading a conversation the model
 * is not having. Returned as flags over the full array rather than a filtered
 * list because the superseded events are still rendered — greyed out, which
 * is the entire reason a rewind supersedes instead of deleting.
 */
export function liveFlags(events: SessionEvent[]): boolean[] {
  // An `unrewind` lifts one rewind for good (nightshift backlog 064): the
  // flags are built with every lifted rewind left out, rather than that
  // rewind's range un-cleared, so what remains is the union of the rewinds
  // still standing — the same rebuild the core does.
  const lifted = events.map(() => false);
  for (const e of events) {
    if (e.event === "unrewind" && e.of < lifted.length) lifted[e.of] = true;
  }
  const live = events.map(() => true);
  events.forEach((e, i) => {
    if (e.event === "unrewind") {
      live[i] = false;
      return;
    }
    if (e.event !== "rewind") return;
    live[i] = false; // the marker is not part of the conversation
    if (lifted[i]) return;
    for (let j = e.to; j < i; j++) live[j] = false;
  });
  return live;
}
