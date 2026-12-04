/**
 * Item 1136 (his add, 8:21 PM): "the resizing should be animation not jus suddenly its a diff size". After a run
 * of closes the strip holds every tab at one width (`tabFreeze.ts`, item 603); when the hold lets go the tabs ease
 * from that width to the width the strip gives them, instead of jumping. The strip measures both widths and hands
 * them in; this file is the tween, pure of the DOM (the frame clock is injected), so the tests drive it.
 */

/** The release: Jarvis motion, short and decelerating. */
export const TAB_RELEASE_MS = 200;

const easeOut = (t: number): number => 1 - Math.pow(1 - t, 3);

/** The held width `elapsed` ms into a release from `from` to `to` px. */
export function releaseWidth(from: number, to: number, elapsed: number, ms: number = TAB_RELEASE_MS): number {
  if (ms <= 0 || elapsed >= ms) return to;
  if (elapsed <= 0) return from;
  return from + (to - from) * easeOut(elapsed / ms);
}

type Frame = (cb: (now: number) => void) => number;

export class TabRelease {
  private handle: number | null = null;

  constructor(
    /** Each frame's width; null at the end, when the strip fits itself again. */
    private readonly onWidth: (width: number | null) => void,
    private readonly frame: Frame = (cb) => requestAnimationFrame(cb),
    private readonly cancelFrame: (h: number) => void = (h) => cancelAnimationFrame(h),
    private readonly ms: number = TAB_RELEASE_MS,
  ) {}

  get running(): boolean {
    return this.handle !== null;
  }

  /** Ease from `from` to `to`, then hand the strip back (null). */
  run(from: number, to: number): void {
    this.cancel();
    if (this.ms <= 0 || Math.abs(to - from) < 0.5) {
      this.onWidth(null);
      return;
    }
    let start: number | null = null;
    const step = (now: number): void => {
      if (start === null) start = now;
      const t = now - start;
      if (t >= this.ms) {
        this.handle = null;
        this.onWidth(null);
        return;
      }
      this.onWidth(releaseWidth(from, to, t, this.ms));
      this.handle = this.frame(step);
    };
    this.onWidth(from);
    this.handle = this.frame(step);
  }

  /** Stop where it is (a new close takes over the width, or the strip goes). */
  cancel(): void {
    if (this.handle !== null) this.cancelFrame(this.handle);
    this.handle = null;
  }
}
