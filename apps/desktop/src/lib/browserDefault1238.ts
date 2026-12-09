/**
 * Nightshift item 1238 (blocker 2605, his words: "either way im gonna ahve
 * to approve it using claude in chrome even if it's turned on right? so
 * that's fine no?"): the Browser switch (Claude in Chrome) is on by default,
 * and each browser call asks first in every position.
 *
 * Every rail draft saved before tonight carries `agentChrome: false` — the
 * old default was written out with the rest — so a draft cannot say whether
 * he chose off or never touched it. Once, at the app's start, the switch is
 * turned on; the marker is written first, so a switch he turns off after
 * this stays off. (Blocker 2611 records this default.)
 */
import type { ConnectionDraft } from "./catalog";

export const BROWSER_ON_1238_KEY = "nightloom.browser-on-1238";

/** Turn the Browser on if this has never run. `true` when it ran now. */
export function browserOnOnce(
  draft: Pick<ConnectionDraft, "agentChrome">,
  storage: Pick<Storage, "getItem" | "setItem">,
  save: () => void,
): boolean {
  try {
    if (storage.getItem(BROWSER_ON_1238_KEY)) return false;
    storage.setItem(BROWSER_ON_1238_KEY, new Date().toISOString());
  } catch {
    // No storage: no marker could be kept, so it is not run at all.
    return false;
  }
  if (!draft.agentChrome) {
    draft.agentChrome = true;
    save();
  }
  return true;
}
