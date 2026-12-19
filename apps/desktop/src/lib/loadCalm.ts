/**
 * Item 1360: calm under load. On 2026-12-18 at 4:48 PM (load ~340) WebKit's own watchdog killed the page's GPU
 * process as "unresponsive" and kept killing its replacements for ~2 min 47 s: the window was black while the app and
 * the page ran on (notes/runner-design/1360-report-2026-12-18.md). Every frame the page draws is work for that GPU
 * process, and a frame it cannot finish in time is what trips the watchdog — so while the Mac is overloaded the page
 * stops drawing what only decorates: endless CSS loops pause and the canvas/WebGL loops (the dial, the new-chat
 * ground) stop, the same way they already stop while the window is hidden. One-shot motion (send flight, popups)
 * is untouched. Calm starts at a 1-minute load of 3x the cores and ends once it has stayed under 2x for 30 s.
 *
 * The same 1 s tick is a breadcrumb: a tick that comes > 2.5 s late (the page's main thread was starved) and each
 * calm start/end are written to logs/frontend-errors.log, so the next freeze names its own load and length.
 */
import { invoke } from "@tauri-apps/api/core";

export const ENTER_PER_CORE = 3;
export const LEAVE_PER_CORE = 2;
export const LEAVE_AFTER_MS = 30_000;
export const STALL_MS = 2_500;
const TICK_MS = 1_000;
const LOAD_EVERY = 5;

export type CalmState = { calm: boolean; quietSince: number | null };

/** Pure: the next calm state from one load reading. */
export function calmStep(s: CalmState, load: number | null, cores: number, now: number): CalmState {
  if (load === null || !Number.isFinite(load)) return s;
  const n = Math.max(1, cores);
  if (!s.calm) return load >= ENTER_PER_CORE * n ? { calm: true, quietSince: null } : s;
  if (load >= LEAVE_PER_CORE * n) return { calm: true, quietSince: null };
  const since = s.quietSince ?? now;
  return now - since >= LEAVE_AFTER_MS ? { calm: false, quietSince: null } : { calm: true, quietSince: since };
}

/** Pure: how late a tick was beyond its period, or null when it was on time enough not to log. */
export function stallOf(prevMs: number, nowMs: number): number | null {
  const late = nowMs - prevMs - TICK_MS;
  return late > STALL_MS ? late : null;
}

let state: CalmState = { calm: false, quietSince: null };
let lastLoad: number | null = null;
/** Animations this module paused, so leaving calm resumes only those. */
let paused: Animation[] = [];

/** True while the page is in calm; the canvas loops read it in their `decide`/`sync`. */
export function calmNow(): boolean {
  return state.calm;
}

function log(text: string): void {
  void invoke("frontend_error_log", { text }).catch(() => {});
}

/** Pause every endless animation now running (new ones are caught on the next reading). */
export function pauseLoops(doc: Document = document): number {
  let n = 0;
  for (const a of doc.getAnimations?.() ?? []) {
    const it = a.effect?.getTiming?.().iterations;
    if (it === Infinity && a.playState === "running") {
      a.pause();
      paused.push(a);
      n++;
    }
  }
  return n;
}

export function resumeLoops(): void {
  for (const a of paused) {
    try {
      if (a.playState === "paused") a.play();
    } catch {
      /* removed from the page meanwhile */
    }
  }
  paused = [];
}

function apply(next: CalmState, now: number): void {
  const was = state.calm;
  state = next;
  if (next.calm && !was) {
    document.documentElement.classList.add("nl-calm");
    const n = pauseLoops();
    log(`calm: on at load ${lastLoad?.toFixed(0)} (${n} loops paused) ${new Date(now).toISOString()}`);
  } else if (!next.calm && was) {
    document.documentElement.classList.remove("nl-calm");
    resumeLoops();
    log(`calm: off at load ${lastLoad?.toFixed(0)}`);
  } else if (next.calm) {
    pauseLoops();
  }
}

let installed = false;

/** Start the 1 s tick (once per window). */
export function installLoadCalm(): void {
  if (installed || typeof window === "undefined") return;
  installed = true;
  const cores = navigator.hardwareConcurrency || 8;
  let prev = Date.now();
  let ticks = 0;
  setInterval(() => {
    const now = Date.now();
    const late = stallOf(prev, now);
    prev = now;
    if (late !== null) {
      log(
        `stall: page tick ${(late / 1000).toFixed(1)} s late, load ${lastLoad?.toFixed(0) ?? "?"}, ${
          document.hidden ? "hidden" : "visible"
        }${state.calm ? ", calm" : ""}`,
      );
    }
    if (ticks++ % LOAD_EVERY !== 0) return;
    void invoke<number | null>("load_average")
      .then((l) => {
        lastLoad = l;
        apply(calmStep(state, l, cores, Date.now()), Date.now());
      })
      .catch(() => {});
  }, TICK_MS);
}
