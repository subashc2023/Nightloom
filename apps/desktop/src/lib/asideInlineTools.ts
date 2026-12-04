/**
 * Item 1124 (his words: "the three dots could definitely have some of the tools available at this size on that bar
 * but for some reason shows nothing except if u make it slightly bigger n then it shows a bunch"). A small aside's
 * box (`fit` 0 or 1, item 1055) put every control in the ⋯ menu at any width. Now the row's left tools — Attach,
 * the model, the effort, the drafts — sit in the box's line beside ⋯ as many as fit, in that order; the rest stay
 * in the ⋯ menu. "Fit" keeps the text at least `MIN_TEXT` px wide.
 */

/** The tools the line may hold, in the full row's order. */
export const INLINE_TOOLS = ["attach", "model", "effort", "drafts"] as const;
export type InlineTool = (typeof INLINE_TOOLS)[number];

/** The narrowest the text may get beside the line's controls. */
export const MIN_TEXT = 220;
/** The gap between the line's controls (`.fit-inline .row { gap }`). */
export const TOOL_GAP = 6;
/** A first guess at each tool's width before it has been drawn (compact forms: Attach's icon, short values). */
export const TOOL_GUESS: Record<InlineTool, number> = { attach: 30, model: 110, effort: 80, drafts: 70 };

/**
 * How many of `tools` (in order) fit in `room` px. Each tool costs its width plus one gap. A prefix only: a later
 * tool never shows while an earlier one is in the menu, so the order never shuffles as the card resizes.
 */
export function inlineToolCount(widths: readonly number[], room: number, gap: number = TOOL_GAP): number {
  if (!(room > 0)) return 0;
  let used = 0;
  let n = 0;
  for (const w of widths) {
    used += Math.max(0, w) + gap;
    if (used > room) break;
    n++;
  }
  return n;
}

/**
 * The room the tools may take: the box's width less the ⋯ and Send ▾ group (`base`, measured with no tools), the
 * text's minimum and the line's padding.
 */
export function inlineToolRoom(boxWidth: number, base: number, pad = 12): number {
  return Math.max(0, Math.floor(boxWidth - base - MIN_TEXT - pad));
}

/**
 * Review of 1124: a picker's compact value. The key words ("model", "effort") are folded in the line, so two
 * pickers at their defaults both read "default ⌄"; a bare "default" says which.
 */
export function pickShort(kind: "model" | "effort", value: string): string {
  return value === "default" ? `default ${kind}` : value;
}
