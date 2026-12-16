/**
 * Item 1250: the typed-maths offer (item 456) as one piece every box shares — the Mac composer (`Composer.svelte`,
 * which draws it with `TypedMathBar` and applies it through its own history) and any plain text box through
 * `typedMathBox.ts` (the phone's composer). Moved here from `Composer.svelte` unchanged:
 *
 * - per keystroke the offers move with the edit (item 687) and the pause restarts; after 600 ms of no typing the
 *   text is read again (`findTypedMath`), never under an open input-method composition;
 * - a formula still being typed keeps the offer it grows from (item 1249, `keptWhileTyping`);
 * - a declined formula is not offered again in that draft (`typedMathPrefs.svelte.ts`); an emptied draft starts clean.
 *
 * It never edits the text: `chosen` says what to wrap, the box wraps it, and `accepted` reads the result.
 */
import {
  findTypedMath,
  keptWhileTyping,
  rebaseTypedMath,
  type TypedMathSpan,
} from "./typedMath";
import { clearDenied, deniedFor, denyTypedMath } from "./typedMathPrefs.svelte";

export const MATH_PAUSE_MS = 600;

export interface OfferSource {
  /** The box's text now. */
  text(): string;
  /** The draft key the declined formulas are kept under. */
  key(): string;
  /** An input-method composition is open (its text is not his yet). */
  composing(): boolean;
}

export class TypedMathOffer {
  /** What the bar offers now, offsets into the box's text. */
  spans = $state<TypedMathSpan[]>([]);
  private timer: ReturnType<typeof setTimeout> | null = null;
  private key: string;
  /** Item 687: the text the offers' offsets are into, so an edit moves them. */
  private prev = "";

  constructor(
    private readonly src: OfferSource,
    private readonly pauseMs = MATH_PAUSE_MS,
    /** Item 1327: which found formulas this box offers (the note editor: bare LaTeX only). */
    private readonly keep: (s: TypedMathSpan) => boolean = () => true,
  ) {
    this.key = src.key();
  }

  /** Per keystroke: move the offers with the edit, restart the pause. */
  schedule(t: string, k: string, on: boolean): void {
    this.stop();
    if (k !== this.key) {
      this.key = k;
      this.spans = [];
    }
    if (!on || !t) {
      if (this.spans.length) this.spans = [];
      // A sent or emptied draft is a new draft: what was declined may be offered again.
      if (!t) clearDenied(k);
      return;
    }
    // Item 687: moved with the edit, not dropped — typing above a formula
    // no longer hides the bar until the pause (the page jumped per key).
    if (this.spans.length) {
      const moved = rebaseTypedMath(this.prev, t, this.spans);
      if (moved !== this.spans) this.spans = moved;
    }
    this.prev = t;
    this.timer = setTimeout(() => this.findNow(), this.pauseMs);
  }

  /** Read the text again now (the pause is over). */
  findNow(): void {
    this.timer = null;
    if (this.src.composing()) {
      this.timer = setTimeout(() => this.findNow(), this.pauseMs);
      return;
    }
    const text = this.src.text();
    const d = deniedFor(this.src.key());
    // The spans were moved with each edit (schedule), so they are offsets into `text`.
    const found = findTypedMath(text).filter(
      (s) => this.keep(s) && !d.has(s.src),
    );
    // Item 1249: a formula still being typed keeps the offer it grows from (no bar off-and-on at each pause).
    const kept = keptWhileTyping(text, this.spans, found);
    this.prev = text;
    this.spans = kept.length
      ? [...found, ...kept].sort((a, b) => a.from - b.from)
      : found;
  }

  /**
   * The spans of `t` to wrap for `one` (or every offer), found again on the text as it stands so the offsets are
   * current. Item 490: one chip stands for every occurrence of its formula. Empty: nothing to wrap (the offer goes).
   */
  chosen(t: string, one: TypedMathSpan | null): TypedMathSpan[] {
    const offered = one ? [one] : this.spans;
    const found = findTypedMath(t).filter((s) => this.keep(s));
    const out = found.filter((s) =>
      offered.some((o) => o.src === s.src && o.tex === s.tex),
    );
    // Item 1249: an offer kept while he types on (`H_a` with `H_a > ` after it) is taken where it stands.
    for (const k of keptWhileTyping(t, offered, found))
      if (!out.some((c) => c.src === k.src)) out.push(k);
    out.sort((a, b) => a.from - b.from);
    if (out.length === 0) this.spans = [];
    return out;
  }

  /** The box wrapped them and now reads `next`: what is left to offer. */
  accepted(next: string): void {
    const d = deniedFor(this.src.key());
    this.prev = next;
    this.spans = findTypedMath(next).filter(
      (s) => this.keep(s) && !d.has(s.src),
    );
  }

  /** Keep `one` (or every offered formula) as typed, for this draft. */
  deny(one: TypedMathSpan | null): void {
    const srcs = (one ? [one] : this.spans).map((s) => s.src);
    denyTypedMath(this.src.key(), srcs);
    this.spans = this.spans.filter((s) => !srcs.includes(s.src));
  }

  stop(): void {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
  }
}
