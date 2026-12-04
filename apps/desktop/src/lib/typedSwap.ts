/**
 * Item 1127 (his words: "format -> as jus liek the smooth symbol for -> in nightloom text boxes … or even like
 * putting * at start of sentence should make it bullet points … u can skip on numbers formatting i dont want that").
 * As he types, in every text box:
 * - `->` becomes `→` (not `-->` or `<->`, which are something else);
 * - `* ` at the start of a line becomes `• ` (boxes of more than one line only; never numbered lists: "1. " stays).
 * Never inside code: inline backticks on the line, or a ``` / ~~~ fenced block. Only typed keys: a paste, a drop
 * or an input method's composition is never converted. One ⌘Z right after the swap gives back what he typed (each
 * box records the swap as a history step of its own). What is sent is what the box shows.
 */

export interface Swap {
  from: number;
  to: number;
  insert: string;
}

/** The arrow `->` becomes. */
export const ARROW = "→";
/** The bullet `* ` becomes (with its space). */
export const BULLET = "• ";

const FENCE = /^[ \t]*(```|~~~)/;

/** Whether `pos` in `text` is inside code: a fenced block (an odd count of fence lines above, or a fence line
 *  itself), or an inline span (an odd count of backticks before it on its line). */
export function inCode(text: string, pos: number): boolean {
  const ls = text.lastIndexOf("\n", pos - 1) + 1;
  let le = text.indexOf("\n", pos);
  if (le < 0) le = text.length;
  if (FENCE.test(text.slice(ls, le))) return true;
  const above = text.slice(0, ls);
  if (above.includes("```") || above.includes("~~~")) {
    let fences = 0;
    for (const line of above.split("\n")) if (FENCE.test(line)) fences++;
    if (fences % 2 === 1) return true;
  }
  let ticks = 0;
  for (let i = ls; i < pos; i++) if (text[i] === "`" && text[i - 1] !== "\\") ticks++;
  return ticks % 2 === 1;
}

/**
 * Item 1166 (extends 1127): more pairs, same behaviour — `>=` ≥, `<=` ≤, `!=` ≠, `<-` ←, `<->` ↔, `=>` ⇒, `<=>` ⇔,
 * `~=` ≈, `+-` ±. Longest match wins by chaining: `<-` swaps to ← the moment it completes, and a `>` typed right
 * after ← (or after ≤ from `<=`) widens it to ↔ (⇔); one ⌘Z gives back the step before. `...` is never touched.
 */
const SYMBOL_PAIRS: Record<string, string> = {
  ">=": "≥",
  "<=": "≤",
  "!=": "≠",
  "~=": "≈",
  "<-": "←",
  "+-": "±",
};
/** The characters whose typing can complete a pair. */
export const TRIGGERS = new Set([">", "=", "-"]);
/** The last two characters of a line that a typed key may have just completed (for a cheap first look). */
export const PAIR_TAIL = /(->|>=|<=|!=|~=|<-|\+-|=>|←>|≤>)$/;

/**
 * The swap the character just typed at `caret - 1` makes, in the box's text after it landed; null for none.
 * `bullets` is false in a one-line field.
 */
export function typedSwap(text: string, caret: number, bullets = true): Swap | null {
  const ch = text[caret - 1];
  if (ch === ">" || ch === "=" || ch === "-") {
    const a = text[caret - 2];
    const p = text[caret - 3];
    if (a === undefined) return null;
    let insert: string | undefined;
    if (ch === ">") {
      if (a === "-") {
        if (p === "-" || p === "<") return null;
        insert = ARROW;
      } else if (a === "=") {
        if (p === "=" || p === ">" || p === "<") return null;
        insert = "⇒";
      } else if (a === "←") insert = "↔";
      else if (a === "≤") insert = "⇔";
    } else if (ch === "=") {
      if (p === "=" || p === ">" || p === "<") return null;
      insert = SYMBOL_PAIRS[a + "="];
    } else {
      if (p === "<" || p === "-") return null;
      insert = SYMBOL_PAIRS[a + "-"];
    }
    if (!insert || inCode(text, caret - 2)) return null;
    return { from: caret - 2, to: caret, insert };
  }
  if (ch === " " && bullets) {
    const ls = text.lastIndexOf("\n", caret - 2) + 1;
    const m = /^([ \t]*)\* $/.exec(text.slice(ls, caret));
    if (!m) return null;
    if (inCode(text, ls)) return null;
    return { from: ls + m[1].length, to: caret, insert: BULLET };
  }
  return null;
}

/** The text with the swap made, and where the caret goes (after the inserted text). */
export function applySwap(text: string, s: Swap): { text: string; caret: number } {
  return { text: text.slice(0, s.from) + s.insert + text.slice(s.to), caret: s.from + s.insert.length };
}

/** Whether an `input` / `beforeinput` event is one typed key a swap may follow: never a paste, drop, composition. */
export function typedKey(e: Event): boolean {
  const ie = e as InputEvent;
  if (ie.inputType !== "insertText" || ie.isComposing) return false;
  return ie.data === " " || (ie.data !== null && ie.data !== undefined && TRIGGERS.has(ie.data));
}

/** A text box a swap may act on, and how: `<textarea>` with bullets, a text `<input>` without; null for none. */
export function swapField(el: EventTarget | null): { field: HTMLInputElement | HTMLTextAreaElement; bullets: boolean } | null {
  if (typeof HTMLElement === "undefined" || !(el instanceof HTMLElement)) return null;
  if (el.closest("[data-no-swap]")) return null;
  if (el instanceof HTMLTextAreaElement) return el.readOnly || el.disabled ? null : { field: el, bullets: true };
  // Not search, url, email or password: a filter or an address is matched or sent as typed.
  if (el instanceof HTMLInputElement && (el.type === "text" || el.type === "")) return el.readOnly || el.disabled ? null : { field: el, bullets: false };
  return null;
}

/**
 * After a typed key landed in a plain box, make its swap in place: the value and the caret. Returns the new text
 * and caret for the caller's history (a step of its own) and state, or null when nothing changed.
 */
export function swapInField(e: Event): { text: string; caret: number } | null {
  if (!typedKey(e)) return null;
  const f = swapField(e.target);
  if (!f) return null;
  const el = f.field;
  const caret = el.selectionStart;
  if (caret === null || caret !== el.selectionEnd) return null;
  const s = typedSwap(el.value, caret, f.bullets);
  if (!s) return null;
  const r = applySwap(el.value, s);
  el.value = r.text;
  el.setSelectionRange(r.caret, r.caret);
  return r;
}

/**
 * A box with no history of its own (the Quick Entry panel, which has no `fieldUndo`): the swap goes in through the
 * browser's own editing (`insertText`), so the browser's ⌘Z takes it back as one step. Returns whether it swapped.
 */
export function swapNative(e: Event): boolean {
  if (!typedKey(e)) return false;
  const f = swapField(e.target);
  if (!f) return false;
  const el = f.field;
  const caret = el.selectionStart;
  if (caret === null || caret !== el.selectionEnd) return false;
  const s = typedSwap(el.value, caret, f.bullets);
  if (!s) return false;
  el.setSelectionRange(s.from, s.to);
  if (typeof document.execCommand === "function" && document.execCommand("insertText", false, s.insert)) return true;
  // No editing command (a test DOM): set it directly.
  const r = applySwap(el.value, s);
  el.value = r.text;
  el.setSelectionRange(r.caret, r.caret);
  el.dispatchEvent(new Event("input", { bubbles: true }));
  return true;
}
