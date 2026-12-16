/**
 * Full review 2026-12-16 (mac-ui #4, item 1303's follow-up): Escape closes the topmost thing by open order. Window
 * key listeners run in the order they were added, which is mount order, not open order — so after 1303 an open find
 * bar took Escape from an aside card or a dialog opened over it, or let it through to one opened under it, by which
 * mounted first. Each Escape-closable layer says when it opens (`openLayer`) and asks before acting whether one
 * opened after it is still open (`layerAbove`). Layers that do not take part behave as before.
 */
let next = 0;
const open: { id: number; kind: string }[] = [];

/** A layer opens now: its id, and the release to call when it closes or unmounts (safe to call twice). */
export function openLayer(kind: string): { id: number; release: () => void } {
  const id = ++next;
  open.push({ id, kind });
  return {
    id,
    release: () => {
      const i = open.findIndex((l) => l.id === id);
      if (i >= 0) open.splice(i, 1);
    },
  };
}

/** Whether a layer opened after `id` is still open (`skip`: kinds that do not count, e.g. a card's sibling cards). */
export function layerAbove(id: number | null | undefined, skip: readonly string[] = []): boolean {
  if (id == null) return false;
  return open.some((l) => l.id > id && !skip.includes(l.kind));
}

/** An Escape that belongs to an input method (a composition being cancelled), never a layer's. */
export function imeEscape(e: KeyboardEvent): boolean {
  return e.isComposing || e.keyCode === 229;
}

/** For tests. */
export function resetLayers(): void {
  open.length = 0;
}
