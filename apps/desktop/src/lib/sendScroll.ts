/**
 * Send near the bottom jumps to the bottom (nightshift backlog 313,
 * 2026-10-05). A Send leaves the reader's place alone when they are
 * reading further up — his "I generally like that" — but from close to the
 * foot he means to see the foot, so the view lands there and follows the
 * reply.
 *
 * "Close" is within `SEND_JUMP_SCREENS` viewport heights of the bottom,
 * measured just before the sent turn is drawn: the distance is
 * `scrollHeight - scrollTop - clientHeight` of the transcript's scroll box.
 * At the foot (distance 0) the view is pinned already and the jump changes
 * nothing.
 */

/** How many viewport heights above the foot a Send still jumps from. */
export const SEND_JUMP_SCREENS = 1;

/** Whether a Send from `distance` px above the foot, in a view `viewport`
 *  px tall, lands at the bottom (true) or keeps the place (false). */
export function sendJumps(distance: number, viewport: number): boolean {
  if (!Number.isFinite(distance) || !Number.isFinite(viewport) || viewport <= 0) return false;
  return Math.max(0, distance) <= SEND_JUMP_SCREENS * viewport;
}

/**
 * The distance the view would have had with the message box at rest (313
 * review). A tall paste grows the box and shrinks the transcript's view by
 * the same amount, so read at Send the view is `grown` px shorter and the
 * foot `grown` px further — a paste of ten lines put a Send from half a
 * screen up out of range. The box shrinks back a frame after the Send; with
 * the view's height then (`nowHeight`) and `scrollTop` unchanged, the
 * reader's distance is the Send-time distance less what the view grew by.
 */
export function restDistance(
  preDistance: number,
  preHeight: number,
  nowHeight: number,
): { distance: number; viewport: number } {
  const grown = Math.max(0, nowHeight - preHeight);
  return { distance: Math.max(0, preDistance - grown), viewport: Math.max(preHeight, nowHeight) };
}

/**
 * What the transcript's follow-the-bottom effect does as the log or the
 * live reply grows (backlog 347). `follow`: to the foot, as a pinned
 * reader always was. `release`: he is away (the window is not in front)
 * and the growth has put the foot below the view — the view stays where
 * he left it and is no longer pinned, so the refocus finds his place with
 * the ⌄ showing there is more, and a later delta does not snap it down.
 * `stay`: a reader up the page, or away with nothing new below.
 */
export function followStep(pinned: boolean, away: boolean, atBottom: boolean): "follow" | "release" | "stay" {
  if (!pinned) return "stay";
  if (away) return atBottom ? "stay" : "release";
  return "follow";
}

/**
 * Item 906: whether he holds a selection in `root` (an end of a
 * non-collapsed selection inside it) — a passage he is highlighting or has
 * highlighted, for the pill's Ask aside, Reply and Comment, or to copy.
 * While he does, a pinned view does not follow a streaming reply down: each
 * delta's jump to the foot moved the text under his drag and carried the
 * highlighted passage up out of the view, which takes the pill down
 * (`placePill` offers none over text scrolled off). He stays pinned, so
 * the follow resumes at the next delta once the selection goes.
 */
export function holdsSelection(sel: Selection | null, root: Element | null): boolean {
  if (!sel || !root || sel.isCollapsed || sel.rangeCount === 0) return false;
  return root.contains(sel.anchorNode) || root.contains(sel.focusNode);
}

/**
 * An aside's follow-up Send (item 468): the card's body takes the same
 * rule as the transcript — a follow-up asked from within one body height
 * of the foot lands at the bottom and follows the answer; from further up
 * the place is kept. `before`/`after`: the thread's turn count either side
 * of the change; only one new turn that is still being asked is a Send (a
 * rewind's undo puts several back). `distance`/`viewport`: the body's
 * distance above its foot and its height, read before the turn was drawn.
 */
export function asideSendJumps(
  pinned: boolean,
  before: number,
  after: number,
  asking: boolean,
  distance: number,
  viewport: number,
): boolean {
  if (pinned || after !== before + 1 || !asking) return false;
  return sendJumps(distance, viewport);
}

/**
 * Item 1206 (his words: "if im like scrolled at or near the bottom and there's an ask user question, then like
 * either from clicking one of the ask user question optiosn and clicking send, or even jus like typing my own msg
 * in and clicking send, it doesn't keep me at the bottom"). A Send that lands at the foot (pinned) was followed
 * once, on the tick its bubble was drawn; a frame later the reply's own `<ask>` box, hidden while the card under
 * the transcript stood for it, settles into its answered card (`askSettled`, on a requestAnimationFrame) and
 * grows the transcript ABOVE the foot by its height — the view kept its `scrollTop`, so his bubble went below the
 * view and he was left looking at the question. For `SEND_SETTLE_MS` after a Send that lands at the foot, the
 * transcript's content growing keeps a pinned view at the foot (main chat and asides — one logic); any upward
 * scroll of his unpins as ever, and outside the window a block he opens near the foot still opens in place.
 */
export const SEND_SETTLE_MS = 1500;

/** Whether the content's growth (`settling`: within the window after a Send) moves the view to the foot. */
export function settleFollows(pinned: boolean, away: boolean, atBottom: boolean, settling: boolean): boolean {
  return settling && pinned && !away && !atBottom;
}
