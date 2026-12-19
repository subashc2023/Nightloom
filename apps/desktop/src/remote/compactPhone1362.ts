/**
 * Item 1362, the phone's half: Compact while a Claude Code reply runs arms "compact when it ends" on the Mac; a second
 * tap cancels it. The Mac's reply carries what it did (`note`: "armed" / "cancelled"), so the phone's words follow
 * the Mac's state, never a guess. Words match the Mac's (compactCc.svelte.ts `compactLabel`, `compactClick`).
 */

/** What the Mac did with the phone's Compact, from its reply's note; null for a plain compaction. */
export type PhoneCompactOutcome = "armed" | "cancelled" | null;

export function compactOutcome(note: string | null | undefined): PhoneCompactOutcome {
  return note === "armed" || note === "cancelled" ? note : null;
}

/** The chat menu's Compact row: its face and its small line. */
export function compactRow(
  compacting: boolean,
  waits: boolean,
  armed: boolean,
  engine: string | null | undefined,
): { label: string; sub: string } {
  if (compacting) return { label: "Compacting…", sub: subOf(engine) };
  if (waits && armed) return { label: "Compacts when it ends", sub: "Tap to cancel" };
  if (waits) return { label: "Compact when it ends", sub: "A reply or its background step runs; it compacts the moment it ends" };
  return { label: "Compact", sub: subOf(engine) };
}

function subOf(engine: string | null | undefined): string {
  return engine === "claude-code" ? "Sonnet writes a ledger; the next message starts from it" : "Summarise earlier turns to free up room";
}

/** The toast after the Mac answered. */
export function compactToast(outcome: PhoneCompactOutcome, host: string): string {
  if (outcome === "armed") return `Compacts on ${host} when this reply ends — tap again to cancel`;
  if (outcome === "cancelled") return `Compact cancelled on ${host} — the chat stays as it is`;
  return `Compacted on ${host}`;
}
