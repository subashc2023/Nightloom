/**
 * Item 1057: whether the open chat's prompt changed since its newest reply
 * (`prompt_changed_since_reply`), asked again when the chat, its
 * connection or its reply count changes. `promptStale.ts` holds the words.
 */
import * as api from "./api";

export const promptStale = $state({ chat: null as string | null, parts: [] as string[] });

let asked = 0;
/** Ask for `chat` now; a late answer for an older ask is dropped. */
export function refreshPromptStale(chat: string | null): void {
  const n = ++asked;
  if (!chat) {
    promptStale.chat = null;
    promptStale.parts = [];
    return;
  }
  api
    .promptChangedSinceReply(chat)
    .then((parts) => {
      if (n !== asked) return;
      promptStale.chat = chat;
      promptStale.parts = Array.isArray(parts) ? parts.filter((p) => typeof p === "string") : [];
    })
    .catch(() => {
      if (n !== asked) return;
      promptStale.chat = chat;
      promptStale.parts = [];
    });
}

/** The changed parts for `chat`; none when the answer is for another chat. */
export function staleParts(chat: string | null): string[] {
  return chat !== null && promptStale.chat === chat ? promptStale.parts : [];
}
