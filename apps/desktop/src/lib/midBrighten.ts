/**
 * Item 1084 (his "whenever it actually finally goes through … it just becomes
 * brighter immediately. Something small for that would be kinda nice"): a
 * message sent mid-reply waits dimmed (`MidTurnBubble`, pending); when the
 * running turn takes it, the delivered bubble that replaces it eases up to
 * full brightness instead of snapping. The waiting bubble notes its words as
 * it leaves; the delivered one, drawn within a few seconds with the same
 * words, takes the note and plays the brighten. A cancel or an edit leaves a
 * note no delivered bubble ever takes (it expires).
 */

/** How long a waiting bubble's leaving counts as "it just went through". */
export const LEFT_FOR_MS = 4000;
/** The brighten: the question card's accepted arrival length (`askMotion.ts` ARRIVE.brackets), its ease-out. */
export const BRIGHTEN_MS = 450;
export const BRIGHTEN_EASE = "cubic-bezier(0.2, 0.7, 0.2, 1)";

const left = new Map<string, number>();

const norm = (t: string) => t.replace(/\s+/g, " ").trim();

/** A waiting bubble with these words left the page. */
export function noteLeft(text: string, now = Date.now()): void {
  if (!norm(text)) return;
  left.set(norm(text), now);
}

/** Whether a waiting bubble with these words left just now (kept for `takeLeft`). */
export function peekLeft(text: string, now = Date.now()): boolean {
  const at = left.get(norm(text));
  return at !== undefined && now - at <= LEFT_FOR_MS;
}

/** Whether a waiting bubble with these words left just now — once. */
export function takeLeft(text: string, now = Date.now()): boolean {
  const k = norm(text);
  const at = left.get(k);
  for (const [key, t] of left) if (now - t > LEFT_FOR_MS) left.delete(key);
  if (at === undefined || now - at > LEFT_FOR_MS) return false;
  left.delete(k);
  return true;
}

/** The dimmed look (`.fil.pending .user-bubble`: opacity 0.55, saturate 0.5) to full, with a 2 px settle. */
export function brighten(bubble: HTMLElement): Animation | null {
  if (typeof bubble.animate !== "function") return null;
  return bubble.animate(
    [
      { opacity: 0.55, filter: "saturate(0.5)", transform: "translateY(2px)" },
      { opacity: 1, filter: "saturate(1)", transform: "translateY(0)" },
    ],
    { duration: BRIGHTEN_MS, easing: BRIGHTEN_EASE },
  );
}
