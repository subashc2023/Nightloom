/**
 * A write helper's withdrawn card (nightshift item 1216d, 2026-12-15): a
 * helper on another engine asks for each edit or command on the chat's
 * approval card; when it stops waiting (it ended, timed out, was stopped)
 * the backend sends `approval-nudge` with stage `withdrawn`, and its card
 * comes down in the window and on the phone — never one left up for a
 * click that does nothing. No phone push: nothing needs him any more.
 */

export const WITHDRAWN = "withdrawn";

/** The note shown when a helper's card is withdrawn. */
export function withdrawnWords(name: string): string {
  const what = name === "Bash" ? "command" : "edit";
  return `A helper stopped waiting for its ${what}, so it did not run.`;
}

/** `list` without the card `id`. */
export function withoutCard<T extends { id: string }>(list: T[], id: string): T[] {
  return list.filter((r) => r.id !== id);
}
