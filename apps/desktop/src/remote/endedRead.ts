/**
 * Item 1283 (Nightloom under load), fix 4: the phone's turn's-end read, asked again until it holds the turn — as the
 * Mac's (item 1282's `rereadLater`). ~~A short or failed read kept the ended reply drawn and never asked again~~: on
 * a loaded Mac the read came back short or not at all, and the reply stood in for the record until his next send
 * dropped it. The waits are the Mac's: quick first (a log not flushed yet), then every 30 s, for up to 15 min.
 */
export const ENDED_WAITS = [500, 1_000, 2_000, 4_000, 8_000, 15_000, 30_000];
export const ENDED_FOR_MS = 15 * 60_000;

/**
 * Call `tryRead` after each wait until it says the record landed (`true`), `wanted` says the loop is no longer
 * wanted (another chat on screen, a newer loop took over), or `forMs` has passed. Resolves with whether it landed.
 */
export async function rereadUntilHeld(
  tryRead: () => Promise<boolean>,
  wanted: () => boolean,
  waits: readonly number[] = ENDED_WAITS,
  forMs: number = ENDED_FOR_MS,
): Promise<boolean> {
  let waited = 0;
  for (let n = 0; waited < forMs; n++) {
    const wait = waits[Math.min(n, waits.length - 1)];
    await new Promise((r) => setTimeout(r, wait));
    waited += wait;
    if (!wanted()) return false;
    try {
      if (await tryRead()) return true;
    } catch {
      // the next try may read it
    }
    if (!wanted()) return false;
  }
  return false;
}
