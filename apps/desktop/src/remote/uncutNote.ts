/**
 * Item 1264: the host's word when a rewind, fork or edit-and-send could not cut Claude Code's history at that
 * message (`chat_ops::uncut_notice`, carried as the action's `note`) — the model may still see the rewound reply.
 * The phone's toast then says it after the action's own label, and stays long enough to read; other actions'
 * notes (a resume's "scheduled for …") keep their own handling.
 */

/** The ops whose `note` is the uncut notice. */
const CUTS = new Set(["rewind", "fork", "edit"]);

/** How long a toast carrying the notice stays (the phone's plain toast is 4 s). */
export const UNCUT_MS = 12_000;

/** The toast for `label` after `ops`, given the reply's `note`. */
export function actToast(
  label: string,
  ops: readonly { op: string }[],
  note: string | null | undefined,
): { text: string; ms: number | null } {
  if (!note || !ops.some((a) => CUTS.has(a.op))) return { text: label, ms: null };
  return { text: `${label}. ${note}`, ms: UNCUT_MS };
}
