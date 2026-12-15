// Item 1286b test helper: a reactive props object for mounting the real reply (runes need a .svelte.ts module).
import type { Segment } from "./state.svelte";

export function liveReplyProps(segs: Segment[]): { segs: Segment[]; streaming: boolean; since: number } {
  const p = $state({ segs, streaming: true, since: Date.now() });
  return p;
}
