// The Codex CLI as the window knows it (item 1120): installed and signed in
// or not, its model list, and the line a plan limit left on a chat. Read
// from the backend (`codex_status`, `codex_models`); no account detail.

import * as api from "./api";
import type { CodexModel, CodexStatus } from "./types";

export const codex = $state({
  status: null as CodexStatus | null,
  models: [] as CodexModel[],
  /** Why the list could not be read, in the backend's sentence. */
  modelsError: null as string | null,
  loading: false,
  /** A turn the ChatGPT plan's limit stopped, per chat: the one line shown
   *  under it until the next message in that chat. */
  limit: {} as Record<string, string>,
});

let lastRead = 0;
/** How long a reading stands before a menu's open asks again. */
export const CODEX_FRESH_MS = 30_000;

/**
 * Read the status and the model list. Cheap and local (a version check and
 * a cached list), so a picker's open may call it; `force` skips both the
 * window's and the backend's cache (after a sign-in).
 */
export async function refreshCodex(force = false, now = Date.now()): Promise<void> {
  if (codex.loading) return;
  if (!force && lastRead > 0 && now - lastRead < CODEX_FRESH_MS) return;
  codex.loading = true;
  try {
    codex.status = await api.codexStatus().catch(() => null);
    if (codex.status && (!codex.status.installed || codex.status.signed_in === false)) {
      codex.models = [];
      codex.modelsError = null;
    } else {
      try {
        codex.models = await api.codexModels(force || undefined);
        codex.modelsError = null;
      } catch (e) {
        codex.models = [];
        codex.modelsError = String(e);
      }
    }
    lastRead = now;
  } finally {
    codex.loading = false;
  }
}

const NEW_CHAT = "(new)";
export function setCodexLimit(chat: string | null, line: string | null): void {
  const k = chat ?? NEW_CHAT;
  if (line) codex.limit[k] = line;
  else delete codex.limit[k];
}
export function codexLimitOf(chat: string | null): string | null {
  return codex.limit[chat ?? NEW_CHAT] ?? null;
}
