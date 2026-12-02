/**
 * ⌘A outside a text box selects the pane he is in, not the whole app
 * (item 646). The Edit menu's Select All is native: it selected the whole
 * document — sidebar, tabs, the new-chat dial — which `app.css`'s "what can
 * be selected" section now keeps from painting, but a chat beside another
 * would still select both. So ⌘A is taken here first (WebKit hands a
 * page its key equivalents before the menu, as `fieldUndo.ts` relies on):
 *
 * - in a field or an editor (input, textarea, contenteditable): left to the
 *   field, which selects its own text;
 * - in a chat or an aside's thread: that thread's text;
 * - in any other tab's content, a dialog or an overlay: that;
 * - anywhere else (the sidebar, the tab strip, the top bar): nothing — it
 *   is chrome, and there is nothing in it to select.
 *
 * "Where he is" is the last place he pressed the pointer, else the focused
 * element, else the current selection's anchor.
 *
 * Item 1082 (his "command A doesn't do anything", a comment chip over the
 * box and a quoted reply in it): a message box counts as where he is. ⌘A
 * with the focus off every field, where he last pressed in a box's
 * surroundings (its comment chips, the held passage, a banner over it, its
 * row) or last typed in a box, selects that box's text and puts the focus
 * back in it — never the chat's whole pane (which lit the transcript and
 * left the box as it was) and never nothing (a press on something since
 * removed — a closed dialog, a re-drawn reply — had cleared the selection
 * and done nothing at all).
 */

/** A thread: the tightest scope, so ⌘A in a chat never takes its composer's row or another pane. */
const THREAD = ".transcript, .aside-thread";
/** A tab's content, or something drawn over the app. */
const PANE = '.content, .settings-overlay, [role="dialog"], [role="alertdialog"]';

/** Duck-typed (tag names, not `instanceof`), so the node-run suite can drive it with plain objects. */
export function isField(el: Element | null): boolean {
  if (!el) return false;
  const tag = el.tagName?.toUpperCase();
  if (tag === "TEXTAREA" || tag === "INPUT") return true;
  const ce = el.closest("[contenteditable]");
  return !!ce && ce.getAttribute("contenteditable") !== "false";
}

/** The outermost `.content` (a tab's), not one a component nested inside it. */
function outermost(el: Element, sel: string): Element | null {
  let hit = el.closest(sel);
  while (hit?.parentElement) {
    const up = hit.parentElement.closest(sel);
    if (!up) break;
    hit = up;
  }
  return hit;
}

/** The element ⌘A should select inside, or null for "nothing" (chrome). */
export function selectScope(from: Element | null): Element | null {
  if (!from) return null;
  return from.closest(THREAD) ?? outermost(from, PANE);
}

/** A message box's root (`Composer.svelte`; the chat's and every aside's), not the look previews that borrow its class. */
const COMPOSER = ".composer[data-drop-box]";
/** The box itself: the textarea, or the formatted box's editor (CodeMirror's content). */
const BOX = '.ta-wrap textarea, .ta-wrap [contenteditable="true"]';

/** Item 1082: the message box `from` sits in or around (its chips, banners, row), or null. */
export function composerBox(from: Element | null): HTMLElement | null {
  const root = from?.closest?.(COMPOSER);
  return root ? (root.querySelector(BOX) as HTMLElement | null) : null;
}

/**
 * Select all of a box's text, the focus in it. A textarea selects itself;
 * the formatted box is handed the ⌘A it would have had, so CodeMirror's own
 * select-all runs (the whole draft, drawn over every row — item 386 — not
 * the rows the page holds, which the page's own select-all would take).
 */
function selectBox(box: HTMLElement, e: KeyboardEvent): void {
  box.focus();
  if (box.tagName?.toUpperCase() === "TEXTAREA") {
    (box as HTMLTextAreaElement).select();
    return;
  }
  box.dispatchEvent(
    new KeyboardEvent("keydown", { key: e.key, code: "KeyA", metaKey: e.metaKey, ctrlKey: e.ctrlKey, bubbles: true, cancelable: true }),
  );
}

function asElement(n: Node | null | undefined): Element | null {
  if (!n) return null;
  return n.nodeType === 1 ? (n as Element) : n.parentElement;
}

/** Listen on the whole page, in the capture phase (main.ts, once). */
export function installSelectScope(target: Window = window): () => void {
  let pressed: Element | null = null;
  /** Item 1082: the box he last typed in (its root), for when nothing else says where he is. */
  let typedIn: Element | null = null;
  const onDown = (e: Event) => {
    pressed = asElement(e.target as Node | null);
  };
  // Item 1082: typing in a box puts him there, as a press would — kept as
  // the box's root, which outlives a box re-drawn under it.
  const onInput = (e: Event) => {
    const el = asElement(e.target as Node | null);
    const root = el && isField(el) ? el.closest?.(COMPOSER) : null;
    if (root) pressed = typedIn = root;
  };
  const onKey = (e: KeyboardEvent) => {
    if (!e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    if (e.key !== "a" && e.key !== "A") return;
    const doc = target.document;
    const focused = doc.activeElement;
    if (isField(asElement(e.target as Node | null)) || isField(focused)) return;
    const sel = doc.getSelection();
    const from =
      (pressed?.isConnected ? pressed : null) ??
      (focused && focused !== doc.body ? focused : null) ??
      asElement(sel?.anchorNode) ??
      (typedIn?.isConnected ? typedIn : null);
    e.preventDefault();
    const box = composerBox(from);
    if (box) return selectBox(box, e);
    const scope = selectScope(from);
    if (!sel) return;
    if (scope) sel.selectAllChildren(scope);
    else sel.removeAllRanges();
  };
  const opts = { capture: true };
  target.addEventListener("pointerdown", onDown, opts);
  target.addEventListener("keydown", onKey, opts);
  target.addEventListener("input", onInput, opts);
  return () => {
    target.removeEventListener("input", onInput, opts);
    target.removeEventListener("pointerdown", onDown, opts);
    target.removeEventListener("keydown", onKey, opts);
  };
}
