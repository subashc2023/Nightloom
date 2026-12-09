/**
 * Item 1236: the measured compaction figures (`compactPrice.ts`), read from
 * the backend once and again after ten minutes, or at once after a compaction
 * here finishes (`force`), so the price moves as compactions log. A failed
 * read is no figure, never a guess.
 */
import * as api from "./api";
import type { PriceFacts } from "./compactPrice";

const held = $state<{ facts: PriceFacts | null }>({ facts: null });
let readAt = 0;
const AGAIN_MS = 10 * 60_000;

export function compactFacts(): PriceFacts | null {
  return held.facts;
}

export async function loadCompactFacts(force = false): Promise<void> {
  const now = Date.now();
  if (!force && readAt && now - readAt < AGAIN_MS) return;
  readAt = now;
  try {
    held.facts = await api.compactPrice();
  } catch {
    // Not in the app (a harness), or the read failed: no figure.
  }
}
