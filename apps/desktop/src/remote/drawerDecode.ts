/** Item 1065 (his 1:15 PM pick, Lock-on): as the drawer opens, its title decodes out of glyphs the way the Mac's
 *  question card's header does (`decodeAt`, lib/askMotion.ts). Only under the "lockon" drawer motion with motion on;
 *  the text is always put back whole when the run ends, the drawer closes or the node goes. */
import { decodeAt } from "../lib/askMotion";

/** When the decode starts after the drawer opens (ms), and how long it runs (decodeAt settles by 720 ms). */
export const DECODE_DELAY_MS = 280;
export const DECODE_RUN_MS = 720;
const TICK_MS = 40;

function motionOn(): boolean {
  if (typeof document === "undefined") return false;
  if (document.documentElement.dataset.drawerMotion !== "lockon") return false;
  try {
    return !matchMedia("(prefers-reduced-motion: reduce)").matches;
  } catch {
    return true;
  }
}

/** Svelte action: `use:drawerDecode={open}` on a node whose text is static. */
export function drawerDecode(node: HTMLElement, open: boolean) {
  const text = node.textContent ?? "";
  let timer: ReturnType<typeof setTimeout> | undefined;
  const stop = () => {
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
    if (node.textContent !== text) node.textContent = text;
  };
  const run = () => {
    stop();
    if (!motionOn() || !text) return;
    node.textContent = decodeAt(text, 0);
    const t0 = Date.now() + DECODE_DELAY_MS;
    const tick = () => {
      const ms = Date.now() - t0;
      if (ms >= DECODE_RUN_MS) return stop();
      node.textContent = decodeAt(text, Math.max(0, ms));
      timer = setTimeout(tick, TICK_MS);
    };
    timer = setTimeout(tick, DECODE_DELAY_MS);
  };
  if (open) run();
  return {
    update(next: boolean) {
      if (next && !open) run();
      else if (!next) stop();
      open = next;
    },
    destroy: stop,
  };
}
