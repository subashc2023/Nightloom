/**
 * Item 1135 in the plain text boxes — every box 1127's swap covers (`swapField`: each `<textarea>` and text
 * `<input>`, the message box and edit boxes included; not search/url/email/password or `data-no-swap`), the Quick
 * Entry panel too. A sum ending in `=` at the caret (`sumAnswer.ts`) shows its answer just after the caret, dimmed,
 * drawn over the field (it is never in the field's text). Tab, or → at the end, puts it in as typed (one undo step,
 * the field's own history); any other key, a click, leaving the field or scrolling the field (or what holds it)
 * hides it. Never inserted by itself.
 * Off when the composer's "math" switch is off (`sumPrefs.svelte.ts`).
 */
import { sumGhostAt } from "./sumAnswer";
import { swapField } from "./typedSwap";
import { sumAnswers, sumShown } from "./sumPrefs.svelte";

type Field = HTMLInputElement | HTMLTextAreaElement;

let shown: { field: Field; ghost: string; at: number; back: number; el: HTMLElement } | null = null;
/**
 * Item 1250: on the phone (no Tab, no → on its keyboard) the answer is a button: a tap puts it in, the box keeps
 * its focus and keyboard. Set by `installSumGhost(target, { tap: true })`; the Mac's stays drawn, not touchable.
 */
let tapMode = false;

/** The ghost showing now (for the suite and the composer's own Tab rules). */
export function shownSum(): { field: Field; ghost: string; at: number } | null {
  return shown ? { field: shown.field, ghost: shown.ghost, at: shown.at } : null;
}

export function hideSum(): void {
  if (shown && sumShown.box === shown.field) sumShown.box = null;
  shown?.el.remove();
  shown = null;
}

/** What the field's caret would show, or null: the switch on, no selection, a sum ending in `=` at the caret. */
export function sumFor(field: Field): string | null {
  return sumForAt(field)?.text ?? null;
}

/** Item 1256: the ghost and how far before the caret it goes in (1: inside a formula's closing `$`). */
function sumForAt(field: Field): { text: string; back: number } | null {
  if (!sumAnswers.on) return null;
  const { selectionStart: a, selectionEnd: b } = field;
  if (a === null || a !== b) return null;
  return sumGhostAt(field.value, a);
}

const COPY = [
  "boxSizing", "width", "borderTopWidth", "borderRightWidth", "borderBottomWidth", "borderLeftWidth", "borderStyle",
  "paddingTop", "paddingRight", "paddingBottom", "paddingLeft", "fontStyle", "fontVariant", "fontWeight", "fontStretch",
  "fontSize", "lineHeight", "fontFamily", "textAlign", "textTransform", "textIndent", "letterSpacing", "wordSpacing",
  "tabSize",
] as const;

/** Where the caret at `at` sits on screen (the mirror-div measure): its left, top and line height. */
function caretPoint(field: Field, at: number): { x: number; y: number; h: number } {
  const st = getComputedStyle(field);
  const m = document.createElement("div");
  const ms = m.style as unknown as Record<string, string>;
  for (const k of COPY) ms[k] = (st as unknown as Record<string, string>)[k] ?? "";
  m.style.position = "absolute";
  m.style.visibility = "hidden";
  m.style.top = "0";
  m.style.left = "-9999px";
  m.style.overflow = "hidden";
  const area = field instanceof HTMLTextAreaElement;
  m.style.whiteSpace = area ? "pre-wrap" : "pre";
  m.style.overflowWrap = area ? "break-word" : "normal";
  m.textContent = field.value.slice(0, at);
  const mark = document.createElement("span");
  mark.textContent = "​";
  m.append(mark);
  document.body.append(m);
  const r = field.getBoundingClientRect();
  const lh = parseFloat(st.lineHeight) || parseFloat(st.fontSize) * 1.3 || 16;
  const x = r.left + mark.offsetLeft - field.scrollLeft;
  const y = r.top + mark.offsetTop - field.scrollTop;
  m.remove();
  return { x, y, h: lh };
}

/** Show (or move, or drop) the ghost for this field. */
export function updateSum(field: Field): void {
  const found = sumForAt(field);
  const ghost = found?.text ?? null;
  if (!ghost) {
    if (shown) hideSum();
    return;
  }
  const at = field.selectionStart ?? field.value.length;
  const el = shown?.el ?? document.createElement("span");
  if (!shown) {
    el.className = tapMode ? "sum-ghost sum-ghost-tap" : "sum-ghost";
    if (tapMode) {
      el.setAttribute("role", "button");
      el.setAttribute("aria-label", "Put the answer in");
      const keep = (e: Event) => e.preventDefault();
      el.addEventListener("pointerdown", keep);
      el.addEventListener("mousedown", keep);
      el.addEventListener("click", (e) => {
        e.preventDefault();
        acceptSum();
      });
    } else el.setAttribute("aria-hidden", "true");
    document.body.append(el);
  }
  if (shown && shown.field !== field && sumShown.box === shown.field) sumShown.box = null;
  shown = { field, ghost, at, back: found?.back ?? 0, el };
  if (sumShown.box !== field) sumShown.box = field;
  const st = getComputedStyle(field);
  const p = caretPoint(field, at);
  el.textContent = ghost;
  const key = document.createElement("span");
  key.className = "sum-ghost-key";
  key.textContent = tapMode ? "tap" : "Tab";
  el.append(key);
  Object.assign(el.style, {
    position: "fixed",
    left: `${p.x}px`,
    top: `${p.y}px`,
    lineHeight: `${p.h}px`,
    font: st.font,
    fontSize: st.fontSize,
    fontFamily: st.fontFamily,
    whiteSpace: "pre",
    pointerEvents: tapMode ? "auto" : "none",
    cursor: tapMode ? "pointer" : "",
    zIndex: "2147483000",
    color: "var(--dim, #8a8f98)",
    opacity: "0.75",
  });
  Object.assign(key.style, {
    marginLeft: "6px",
    fontSize: "10px",
    padding: "0 4px",
    border: "1px solid var(--line, rgba(128,128,128,.4))",
    borderRadius: "4px",
    verticalAlign: "middle",
    lineHeight: "14px",
  });
}

/** Put the shown answer in at the caret, as typed: the field's own undo takes it as one step. */
export function acceptSum(): boolean {
  const s = shown;
  if (!s) return false;
  hideSum();
  const { field, ghost, back } = s;
  // Item 1256: inside a formula's closing `$` when the sum was swapped into one.
  const at = s.at - back;
  if (document.activeElement !== field) field.focus();
  field.setSelectionRange(at, at);
  let done = false;
  try {
    done = typeof document.execCommand === "function" && document.execCommand("insertText", false, ghost);
  } catch {
    done = false;
  }
  if (!done || field.value.slice(at, at + ghost.length) !== ghost) {
    field.setRangeText(ghost, at, at, "end");
    field.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertReplacementText", data: ghost }));
  }
  if (back) field.setSelectionRange(s.at + ghost.length, s.at + ghost.length);
  return true;
}

const MODIFIERS = new Set(["Shift", "Meta", "Control", "Alt", "CapsLock", "Fn"]);

/** Tab (no modifier), or → with the caret at the end of the line, takes it. */
export function sumAcceptKey(e: KeyboardEvent, field: Field): boolean {
  if (e.isComposing || e.keyCode === 229) return false;
  if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return false;
  if (e.key === "Tab") return true;
  if (e.key !== "ArrowRight") return false;
  const at = field.selectionStart ?? 0;
  if (at !== field.selectionEnd) return false;
  const nl = field.value.indexOf("\n", at);
  return field.value.slice(at, nl < 0 ? undefined : nl).trim() === "";
}

function onKeyDown(e: KeyboardEvent): void {
  const s = shown;
  if (!s || e.target !== s.field) {
    if (s && !MODIFIERS.has(e.key)) hideSum();
    return;
  }
  if (sumAcceptKey(e, s.field)) {
    e.preventDefault();
    e.stopImmediatePropagation();
    acceptSum();
    return;
  }
  // Escape is the answer's own dismiss, taken (review 2, finding 8): it would otherwise also dismiss the typed-maths
  // bar coming back under it, or close the box's card.
  if (e.key === "Escape" && !e.isComposing) {
    e.preventDefault();
    e.stopImmediatePropagation();
    hideSum();
    return;
  }
  // Any other key leaves it: it goes, and the key does what it does.
  if (!MODIFIERS.has(e.key)) hideSum();
}

/**
 * A scroll hides the ghost only when it moves the box: the box itself, an element holding it, or the page. The
 * transcript's and an aside's own auto-scroll during a reply leave it (review 2, finding 4).
 */
function onScroll(e: Event): void {
  const s = shown;
  if (!s) return;
  const t = e.target;
  if (t === s.field || t === s.field.ownerDocument || (t instanceof Node && t.contains(s.field))) hideSum();
}

function onInput(e: Event): void {
  if ((e as InputEvent).isComposing) return;
  const f = swapField(e.target);
  if (!f) {
    if (shown) hideSum();
    return;
  }
  updateSum(f.field);
}

/** Install on a window (the main window's `main.ts`, Quick Entry's). Returns the uninstall. */
export function installSumGhost(target: Window = window, opts: { tap?: boolean } = {}): () => void {
  tapMode = !!opts.tap;
  // Keydown in the capture phase, before any box's own Tab (the composer's ghost line, the maths offer, focus moves).
  target.addEventListener("keydown", onKeyDown, true);
  // Input after the box's own handlers (the 1127 swap included), so the text read is what he sees.
  target.addEventListener("input", onInput);
  // A press on the answer itself (the phone's tap) is not a click elsewhere.
  const hide = (e?: Event) => {
    if (e && shown && e.target instanceof Node && shown.el.contains(e.target)) return;
    hideSum();
  };
  target.addEventListener("mousedown", hide, true);
  target.addEventListener("focusout", hide, true);
  target.addEventListener("scroll", onScroll, true);
  target.addEventListener("resize", hide);
  return () => {
    target.removeEventListener("keydown", onKeyDown, true);
    target.removeEventListener("input", onInput);
    target.removeEventListener("mousedown", hide, true);
    target.removeEventListener("focusout", hide, true);
    target.removeEventListener("scroll", onScroll, true);
    target.removeEventListener("resize", hide);
    hideSum();
  };
}
