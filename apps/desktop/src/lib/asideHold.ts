/**
 * Item 1279 (his "What the fuck happened to my side, bro?"): a running aside tab went blank but for its header
 * until he switched tabs and back. At 10:33 PM the window logged `null is not an object (evaluating 's().model')`
 * (ProviderRail's `aside` prop, read in a stale `{#if aside}` branch) and `(evaluating 'n(b).session')` (App's
 * `railAsideTab`, read in a stale `{#if railAsideTab}` branch): the store an aside view reads was null for a tick,
 * an effect threw, and the failed flush left the view undrawn.
 *
 * The class rule: an aside view never goes blank because its store reads null for a tick. It keeps drawing the
 * last thread it showed (same chat, same thread) until the null has lasted a frame; only then is the thread
 * taken as gone (item 704's refill, the hint). Pure.
 */
export type Held<T> = { key: string; value: T } | null;

/** The key an aside view holds its last thread under. */
export function holdKey(session: string, thread: number | null | undefined): string {
  return `${session}:${thread ?? "front"}`;
}

/**
 * What the view shows: the live thread when there is one; else the last one it showed under the same key,
 * unless the null has outlasted a frame (`gone`).
 */
export function shownAside<T>(live: T | null, held: Held<T>, key: string, gone: boolean): T | null {
  if (live) return live;
  if (gone || !held || held.key !== key) return null;
  return held.value;
}
