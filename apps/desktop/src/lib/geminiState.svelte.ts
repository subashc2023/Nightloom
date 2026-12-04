// The Antigravity CLI as the window knows it (item 1125): installed or not,
// the model list the last Gemini session offered, and the line a plan limit
// left on a chat. Read from the backend (`gemini_status`, `gemini_models`);
// no account detail. The shape is `codexState.svelte.ts`'s.

import * as api from "./api";
import type { GeminiModel, GeminiStatus } from "./types";

export const gemini = $state({
  status: null as GeminiStatus | null,
  models: [] as GeminiModel[],
  loading: false,
  /** A turn the plan's quota stopped, per chat: the one line shown under it
   *  until the next message in that chat. */
  limit: {} as Record<string, string>,
});

let lastRead = 0;
/** How long a reading stands before a menu's open asks again. */
export const GEMINI_FRESH_MS = 30_000;

/** Read the status and the cached model list (both local and cheap). */
export async function refreshGemini(force = false, now = Date.now()): Promise<void> {
  if (gemini.loading) return;
  if (!force && lastRead > 0 && now - lastRead < GEMINI_FRESH_MS) return;
  gemini.loading = true;
  try {
    gemini.status = await api.geminiStatus().catch(() => null);
    gemini.models = gemini.status?.installed ? await api.geminiModels().catch(() => []) : [];
    lastRead = now;
  } finally {
    gemini.loading = false;
  }
}

const NEW_CHAT = "(new)";
export function setGeminiLimit(chat: string | null, line: string | null): void {
  const k = chat ?? NEW_CHAT;
  if (line) gemini.limit[k] = line;
  else delete gemini.limit[k];
}
export function geminiLimitOf(chat: string | null): string | null {
  return gemini.limit[chat ?? NEW_CHAT] ?? null;
}

/** The name he reads for a model id: the list's display name, "Antigravity's default" for none, the raw id
 *  when the list does not hold it. */
export function geminiModelLabel(models: readonly GeminiModel[], id: string): string {
  const t = id.trim();
  if (!t) return "Antigravity's default";
  return models.find((m) => m.id === t)?.display_name ?? prettyGeminiId(t);
}

/** An id no cached list names, as he reads it: `gemini-3-pro` → "Gemini 3 Pro" (1125w2 shots, finding 1:
 *  before the first turn caches the list, the raw id showed). Anything else is returned as is. */
export function prettyGeminiId(id: string): string {
  if (!/^gemini-/i.test(id)) return id;
  return id
    .split("-")
    .map((w) => (w ? w.charAt(0).toUpperCase() + w.slice(1) : w))
    .join(" ");
}
