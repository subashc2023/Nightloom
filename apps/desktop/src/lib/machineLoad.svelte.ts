/**
 * Item 1283 fix 5: a clock and the Mac's load for the starting line (`startingNote`), ticking only while some view
 * shows a wait: each watcher's `watchLoad()` starts it and its returned stop ends it; the load is read every 5 s.
 */
import * as api from "./api";

export const machine = $state({ now: Date.now(), load: null as number | null });

let watchers = 0;
let timer: ReturnType<typeof setInterval> | null = null;
let ticks = 0;

function tick(): void {
  machine.now = Date.now();
  if (ticks++ % 5 === 0) {
    void api
      .loadAverage()
      .then((l) => (machine.load = l))
      .catch(() => {});
  }
}

/** Start the clock (and load reads) for one watcher; the returned function stops it for that watcher. */
export function watchLoad(): () => void {
  watchers++;
  if (watchers === 1) {
    ticks = 0;
    tick();
    timer = setInterval(tick, 1_000);
  }
  let stopped = false;
  return () => {
    if (stopped) return;
    stopped = true;
    watchers--;
    if (watchers === 0 && timer !== null) {
      clearInterval(timer);
      timer = null;
    }
  };
}
