/*
 * Item 1186 (2026-12-05, his words: "Still pretty decent lag when i clik on
 * another tab"): one line per tab switch in `<config>/logs/tab-timing.log`,
 * the steps from his click to the first paint, so the slow step is measured
 * in his own app rather than guessed in a harness (454 and 482 measured a
 * mock backend that answered at once).
 *
 * Steps, in ms from the click (`activateTab`):
 *   read     — the chat's log came back from the backend (`open_session`)
 *   switched — the globals show the tab (the open chat and its events set)
 *   mounted  — Svelte has flushed that into the DOM
 *   painted  — the first animation frame after it, and the task after that
 *              frame (the frame's paint has been handed to the compositor)
 * The Rust side stamps the wall clock and the machine's 1-minute load.
 */
import { invoke } from "@tauri-apps/api/core";
import { flushSync } from "svelte";

interface Run {
  seq: number;
  kind: string;
  id: string;
  t0: number;
  marks: Array<[string, number]>;
  detail: string[];
}

let seq = 0;
let run: Run | null = null;
const now = () => performance.now();

/** His click on a tab: a new run (one still open is dropped, unfinished). */
export function tabClick(kind: string, id: string | null): number {
  run = { seq: ++seq, kind, id: id ? id.slice(0, 8) : "-", t0: now(), marks: [], detail: [] };
  return run.seq;
}

/** A step of the running switch; nothing with none running. */
export function tabMark(step: string, detail?: string): void {
  if (!run) return;
  run.marks.push([step, now() - run.t0]);
  if (detail) run.detail.push(detail);
}

/**
 * In a bench bundle only (`VITE_TAB_BENCH`): draw what is pending now and
 * mark it, so the line splits Svelte's work by the step that caused it.
 * His app never flushes here — Svelte draws on its own microtask, as ever.
 * Only where a flush draws what the app would draw anyway (after `set`):
 * a flush between `tabs.activate` and `tabOpening` drew a state his app
 * never shows (the view torn down, then built again) — measured +30–40 ms
 * of work that is not his (1186 report, 10:25 PM).
 */
export function tabFlush(step: string): void {
  if (!run || !import.meta.env.VITE_TAB_BENCH) return;
  flushSync();
  tabMark(step);
}

/** The line for a finished run (exported for the tests). */
export function tabLine(r: { kind: string; id: string; marks: Array<[string, number]>; detail: string[] }): string {
  const steps = r.marks.map(([s, ms]) => `${s} +${Math.round(ms)}`).join(", ");
  const extra = r.detail.length ? ` (${r.detail.join(", ")})` : "";
  return `tab ${r.kind} ${r.id}: ${steps} ms${extra}`;
}

/**
 * The switch is in the DOM (`mounted`): wait for the frame that paints it,
 * mark `painted`, and write the line. Only the run `seq` started — a click
 * on another tab in between owns the log line instead.
 */
export function tabMounted(seqOf: number): void {
  if (!run || run.seq !== seqOf) return;
  tabMark("mounted");
  const r = run;
  const done = () => {
    if (run !== r) return;
    tabMark("painted");
    run = null;
    void invoke("tab_timing", { text: tabLine(r) }).catch(() => {});
  };
  if (typeof requestAnimationFrame === "function") requestAnimationFrame(() => setTimeout(done, 0));
  else setTimeout(done, 0);
}
