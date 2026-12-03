/**
 * Item 1117: which of a message's in-place versions (`inPlaceEdit.ts`) its
 * bubble shows — kept per chat and message for the app's life, so leaving
 * the chat and coming back finds the version he was reading (his rule,
 * 2026-11-02). Absent, or no longer one of the versions: the newest.
 */
export const inPlaceShown = $state<Record<string, number>>({});

export function inPlaceKey(chat: string, index: number): string {
  return `${chat}:${index}`;
}

/** The log index the bubble shows: the stored one while it is still one of
 *  `versions`, else the newest (the last). */
export function shownVersion(versions: number[], chat: string, index: number): number {
  const at = inPlaceShown[inPlaceKey(chat, index)];
  return at !== undefined && versions.includes(at) ? at : versions[versions.length - 1];
}

export function showVersion(chat: string, index: number, at: number): void {
  inPlaceShown[inPlaceKey(chat, index)] = at;
}
