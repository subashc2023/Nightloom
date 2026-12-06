/*
 * Item 1186: a dev-only tab-switch bench. Loaded by `main.ts` only when the
 * bundle was built with `VITE_TAB_BENCH=<rounds>` (a release roll never sets it,
 * so the import is dropped from its bundle):
 * it opens the open project's chats (up to 6), its first note and
 * `VITE_TAB_BENCH_FILE` (a PDF) as tabs, then switches through them through
 * `activateTab` — what a click on a tab calls — `rounds` times, 1.2 s apart,
 * so `tab-timing.log` gets one line per switch. No focus is taken.
 */
import { app, activateTab } from "./state.svelte";
import { openContent } from "./state/tabs.svelte";
import * as api from "./api";
import type { TabContent } from "./tabs";
import { allTabs } from "./tabs";
import { invoke } from "@tauri-apps/api/core";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function runTabBench(rounds: number, file: string | null): Promise<void> {
  // The window settles first: project, listing, connect.
  for (let i = 0; i < 60 && app.sessions.length === 0; i++) await sleep(500);
  await sleep(4000);
  // His size (1440×900); the line records what the window really is.
  try {
    const { getCurrentWindow, LogicalSize } = await import("@tauri-apps/api/window");
    await getCurrentWindow().setSize(new LogicalSize(1440, 900));
    await sleep(500);
  } catch (e) {
    console.log("bench1186: no resize", e);
  }
  await invoke("tab_timing", { text: `bench start ${innerWidth}x${innerHeight}, ${rounds} rounds` }).catch(() => {});
  const contents: TabContent[] = app.sessions.slice(0, 6).map((s) => ({ kind: "chat", session: s.id }) as TabContent);
  for (const scope of ["project", "knowledge"] as const) {
    try {
      const notes = await api.listNotes(scope);
      if (notes[0]) {
        contents.push({ kind: "note", scope, name: notes[0].name } as TabContent);
        break;
      }
    } catch {
      // no note in this scope
    }
  }
  if (file) contents.push({ kind: "file", path: file });
  for (const c of contents) {
    await openContent(c, "new");
    await sleep(1500);
  }
  const ids = allTabs(app.tabs).map((t) => t.id);
  for (let r = 0; r < rounds; r++) {
    for (const id of ids) {
      await activateTab(id);
      await sleep(1200);
    }
  }
  await invoke("tab_timing", { text: `bench done ${rounds} rounds over ${ids.length} tabs` }).catch(() => {});
}
