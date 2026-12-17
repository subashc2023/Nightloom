/**
 * Item 1330 (his words, 2026-12-16: "If Im in a chat and then go to notes and then click on a note i want that to open
 * in a new tab it's annoying how it replaces what im currently looking at"): a note picked from a list opens in a NEW
 * tab beside the one in front, which keeps its chat, scroll and draft. A tab already showing that note, in either
 * pane, is brought forward instead of a second one made. The same for the link graph (one tab, found anywhere by
 * `land`). Item 1018's `/note` used the same rule first (`newNoteOrOpen.ts`).
 */
import type { NoteScope } from "./types";
import * as tabs from "./tabs";
import { activateTab, app, showGraph, showNote } from "./state.svelte";

export async function openNoteTab(scope: NoteScope, name: string): Promise<void> {
  const held = tabs.findAnywhere(app.tabs, { kind: "note", scope, name });
  if (held) {
    await activateTab(held.id);
    return;
  }
  app.openNext = "new";
  showNote(scope, name);
  // Showing the note already in front changes nothing the reflection sees; the modifier must not stay armed.
  app.openNext = "replace";
}

/** The link graph from the Notes panel's ◈: its own tab, the one in front kept. */
export function openGraphTab(): void {
  app.openNext = "new";
  showGraph();
  app.openNext = "replace";
}
