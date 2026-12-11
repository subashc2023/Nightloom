/**
 * Item 1250: typed maths (item 456) in any plain text box — the phone's composer first (`use:typedMathBox`, as
 * `use:promptBox`). The offer's state is `TypedMathOffer`, the Mac composer's own; this draws it for a touch screen:
 *
 * - after a typing pause, a strip just above the box: each formula as typed → drawn, with ✓ (wrap it) and × (keep
 *   it as typed); with several, "Use all". A hardware keyboard's Tab takes them all and Esc declines them all;
 * - a tap never takes the focus (the keyboard stays up);
 * - wrapping is one edit of the box, through the browser's own typing (`insertText`), so the box's own undo takes it
 *   back in one step; the strip also shows **Undo** for a while after, which puts back exactly what was there;
 * - nothing is ever removed: the only edit is the wrap, and Undo restores it. Declining changes no text;
 * - while a sum's answer shows in this box (`sumGhostField.ts`) the strip waits, as the Mac's bar does.
 */
import { renderMathHtml } from "./markdown";
import { applyTypedMath, groupTypedMath, type TypedMathSpan } from "./typedMath";
import { TypedMathOffer, MATH_PAUSE_MS } from "./typedMathOffer.svelte";
import { typedMathPrefs } from "./typedMathPrefs.svelte";
import { sumShown } from "./sumPrefs.svelte";

export interface TypedMathBoxOptions {
  /** The draft the declined formulas belong to (a chat id). */
  key?: string;
  /** Tests: the typing pause. */
  pauseMs?: number;
}

/** How long Undo stays on the strip after a wrap. */
export const UNDO_MS = 8000;

const STYLE = `
.nl-tm{position:fixed;z-index:61;display:flex;align-items:center;gap:6px;overflow-x:auto;padding:6px;border-radius:12px;
background:var(--sheet,#1c1c1e);border:1px solid var(--line,rgba(127,127,127,.3));box-shadow:0 6px 24px rgba(0,0,0,.25);
-webkit-overflow-scrolling:touch;scrollbar-width:none;color:var(--ink,inherit)}
.nl-tm .lbl{flex:none;font-size:12px;color:var(--dim,#888);padding:0 4px}
.nl-tm .chip{flex:none;display:flex;align-items:center;gap:6px;padding:3px 4px 3px 10px;border-radius:9px;
border:1px solid var(--line2,rgba(127,127,127,.25));background:var(--well,transparent);white-space:nowrap}
.nl-tm .src{font-family:var(--mono,ui-monospace,monospace);font-size:12px;color:var(--dim,#888)}
.nl-tm .tex{font-size:15px}
.nl-tm button{flex:none;font:inherit;font-size:14px;min-width:34px;min-height:32px;padding:5px 10px;border-radius:8px;
border:1px solid var(--line2,rgba(127,127,127,.25));background:transparent;color:var(--ink,inherit);
transition:background-color 120ms ease,transform 120ms ease,border-color 120ms ease}
.nl-tm button:hover{background:var(--hover,rgba(127,127,127,.14))}
.nl-tm button:active{transform:scale(.94);background:var(--press,rgba(127,127,127,.24))}
.nl-tm button.yes,.nl-tm button.go{background:var(--accent,#0a84ff);color:var(--accent-ink,#fff);border-color:transparent}
.nl-tm button.yes:hover,.nl-tm button.go:hover{filter:brightness(1.08)}
.sum-ghost-tap{padding:4px 2px;margin:-4px -2px;border-radius:6px;transition:background-color 120ms ease}
.sum-ghost-tap:active{background:var(--press,rgba(127,127,127,.24));opacity:1!important}
@media (prefers-reduced-motion:no-preference){.nl-tm{animation:nl-tm-in 160ms cubic-bezier(.2,.9,.3,1.1)}}
@keyframes nl-tm-in{from{opacity:0;transform:translateY(6px) scale(.98)}to{opacity:1;transform:none}}
`;

function ensureStyle(): void {
  if (document.getElementById("nl-tm-style")) return;
  const s = document.createElement("style");
  s.id = "nl-tm-style";
  s.textContent = STYLE;
  document.head.appendChild(s);
}

/** Replace `[a, b)` of the box with `text` as typing would: one step of the box's own undo. */
function typeOver(node: HTMLTextAreaElement, a: number, b: number, text: string): void {
  const before = node.value;
  node.focus();
  node.setSelectionRange(a, b);
  let done = false;
  try {
    done = typeof document.execCommand === "function" && document.execCommand("insertText", false, text);
  } catch {
    done = false;
  }
  const want = before.slice(0, a) + text + before.slice(b);
  if (!done || node.value !== want) {
    node.value = want;
    node.setSelectionRange(a + text.length, a + text.length);
    node.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertReplacementText", data: text }));
  }
}

export function typedMathBox(node: HTMLTextAreaElement, opts: TypedMathBoxOptions = {}) {
  ensureStyle();
  let key = opts.key ?? "box";
  let composing = false;
  let focused = node === document.activeElement;
  let bar: HTMLDivElement | null = null;
  /** The last wrap, while it can still be undone: the range it wrote, and what stood there. */
  let undo: { from: number; to: number; was: string; after: string; timer: ReturnType<typeof setTimeout> } | null = null;
  const offer = new TypedMathOffer({ text: () => node.value, key: () => key, composing: () => composing }, opts.pauseMs ?? MATH_PAUSE_MS);

  function close(): void {
    bar?.remove();
    bar = null;
    if (watch) clearInterval(watch);
    watch = null;
  }
  /**
   * While the strip shows, the page may change the text without an input event (a send empties the box): look
   * every 250 ms, and read a changed text as an edit, so a stale offer never stays on screen.
   */
  let watch: ReturnType<typeof setInterval> | null = null;
  let seen = node.value;
  function watchText(): void {
    seen = node.value;
    watch ??= setInterval(() => {
      if (node.value === seen) return;
      seen = node.value;
      onInput(new Event("input"));
    }, 250);
  }
  function dropUndo(): void {
    if (undo) clearTimeout(undo.timer);
    undo = null;
  }

  /** Just above the box — above the saved-prompts strip when that shows too. */
  function place(el: HTMLDivElement): void {
    const r = node.getBoundingClientRect();
    const pb = document.querySelector<HTMLElement>(".nl-pb");
    const top = pb ? pb.getBoundingClientRect().top : r.top;
    el.style.left = `${Math.max(6, r.left)}px`;
    el.style.width = `${Math.max(160, r.width)}px`;
    el.style.maxWidth = `calc(100vw - 12px)`;
    el.style.top = `${Math.max(6, top - el.offsetHeight - 6)}px`;
  }

  function button(label: string, aria: string, cls: string, act: () => void): HTMLButtonElement {
    const b = document.createElement("button");
    b.type = "button";
    if (cls) b.className = cls;
    b.textContent = label;
    b.setAttribute("aria-label", aria);
    // Keep the box focused (and its keyboard up) through the tap.
    b.addEventListener("pointerdown", (e) => e.preventDefault());
    b.addEventListener("mousedown", (e) => e.preventDefault());
    b.addEventListener("click", (e) => {
      e.preventDefault();
      act();
    });
    return b;
  }

  function render(all: TypedMathSpan[], waiting: boolean): void {
    // The page can set the text without an input event (a send empties the box, a chat switch brings its draft):
    // an offer no longer standing in the text is not shown.
    const spans = all.filter((s) => node.value.slice(s.from, s.to) === s.src);
    const offering = typedMathPrefs.on && spans.length > 0 && !waiting;
    const undoing = undo !== null && node.value === undo.after;
    if (!focused || (!offering && !undoing)) {
      close();
      return;
    }
    if (!bar) {
      bar = document.createElement("div");
      bar.className = "nl-tm";
      bar.setAttribute("role", "toolbar");
      bar.setAttribute("aria-label", "Typed maths can be shown as formulas");
      document.body.appendChild(bar);
    }
    bar.replaceChildren();
    if (offering) {
      const groups = groupTypedMath(spans);
      const lbl = document.createElement("span");
      lbl.className = "lbl";
      lbl.textContent = spans.every((s) => s.bare) ? "Wrap as maths" : "Show as maths";
      bar.appendChild(lbl);
      for (const g of groups) {
        const s = g.span;
        const chip = document.createElement("span");
        chip.className = "chip";
        const src = document.createElement("span");
        src.className = "src";
        src.textContent = s.src.replace(/\n/g, "⏎").replace(/\t/g, "⇥");
        const tex = document.createElement("span");
        tex.className = "tex";
        tex.innerHTML = renderMathHtml(s.tex, false);
        chip.append(src, tex);
        chip.appendChild(button("✓", `Use maths for ${s.src}`, "yes", () => accept(s)));
        chip.appendChild(button("×", `Keep ${s.src} as typed`, "", () => deny(s)));
        bar.appendChild(chip);
      }
      if (groups.length > 1) bar.appendChild(button("Use all", "Use maths for all", "go", () => accept(null)));
    }
    if (undoing) bar.appendChild(button("Undo", "Undo the maths", "", undoWrap));
    place(bar);
    watchText();
  }

  function accept(one: TypedMathSpan | null): void {
    const t = node.value;
    const chosen = offer.chosen(t, one);
    if (chosen.length === 0) return;
    const from = chosen[0].from;
    const to = chosen[chosen.length - 1].to;
    const r = applyTypedMath(t, chosen, node.selectionEnd);
    const middle = r.text.slice(from, r.text.length - (t.length - to));
    dropUndo();
    typeOver(node, from, to, middle);
    node.setSelectionRange(r.caret, r.caret);
    undo = { from, to: from + middle.length, was: t.slice(from, to), after: node.value, timer: setTimeout(() => (dropUndo(), refresh()), UNDO_MS) };
    offer.accepted(node.value);
    refresh();
  }

  function undoWrap(): void {
    const u = undo;
    if (!u || node.value !== u.after) return;
    dropUndo();
    typeOver(node, u.from, u.to, u.was);
    // His typed text is back; it is not offered again straight away (he just said no to the wrap).
    offer.accepted(node.value);
    offer.deny(null);
    refresh();
  }

  function deny(one: TypedMathSpan | null): void {
    offer.deny(one);
    refresh();
  }

  // The strip follows the offer, the switch and the sum's answer.
  let last: { spans: TypedMathSpan[]; waiting: boolean } = { spans: [], waiting: false };
  const refresh = () => render(last.spans, last.waiting);
  const stopFx = $effect.root(() => {
    $effect(() => {
      last = { spans: offer.spans, waiting: sumShown.box === node };
      void typedMathPrefs.on;
      render(last.spans, last.waiting);
    });
  });

  const onInput = (e: Event) => {
    if ((e as InputEvent).isComposing) return;
    if (undo && node.value !== undo.after) dropUndo();
    offer.schedule(node.value, key, typedMathPrefs.on);
    refresh();
  };
  const onKey = (e: KeyboardEvent) => {
    if (!bar || e.metaKey || e.ctrlKey || e.altKey || e.isComposing) return;
    // The saved-prompts strip owns Tab while it shows.
    if (e.key === "Tab" && !e.shiftKey && offer.spans.length > 0 && !document.querySelector(".nl-pb")) {
      e.preventDefault();
      accept(null);
    } else if (e.key === "Escape" && offer.spans.length > 0) {
      e.preventDefault();
      e.stopPropagation();
      deny(null);
    }
  };
  const onFocus = () => {
    focused = true;
    refresh();
  };
  const onBlur = () =>
    setTimeout(() => {
      focused = node === document.activeElement;
      refresh();
    }, 150);
  const onCompStart = () => (composing = true);
  const onCompEnd = () => {
    composing = false;
    offer.schedule(node.value, key, typedMathPrefs.on);
  };
  node.addEventListener("input", onInput);
  node.addEventListener("keydown", onKey);
  node.addEventListener("focus", onFocus);
  node.addEventListener("blur", onBlur);
  node.addEventListener("compositionstart", onCompStart);
  node.addEventListener("compositionend", onCompEnd);
  // A draft already in the box (kept from last time) is read as if just typed.
  if (node.value) offer.schedule(node.value, key, typedMathPrefs.on);

  return {
    update(next: TypedMathBoxOptions = {}) {
      const k = next.key ?? "box";
      if (k !== key) {
        key = k;
        dropUndo();
        offer.schedule(node.value, key, typedMathPrefs.on);
      }
    },
    destroy() {
      node.removeEventListener("input", onInput);
      node.removeEventListener("keydown", onKey);
      node.removeEventListener("focus", onFocus);
      node.removeEventListener("blur", onBlur);
      node.removeEventListener("compositionstart", onCompStart);
      node.removeEventListener("compositionend", onCompEnd);
      offer.stop();
      dropUndo();
      stopFx();
      close();
    },
  };
}
