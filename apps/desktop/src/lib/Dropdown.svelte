<script module lang="ts">
  export interface DropdownOption<T = string> {
    value: T;
    label: string;
    /** A second, dimmer line under the label. */
    detail?: string;
    disabled?: boolean;
  }
  let seq = 0;
</script>

<script lang="ts" generics="T">
  /**
   * Item 1342 (his "needs a custom drop down", beside the email card's From
   * picker opening the grey macOS menu over the Jarvis card): the app's own
   * select. Every native `<select>` on the Mac app became this.
   *
   * The trigger is a well button (the hand-off card's HudSelect look, item
   * 705) with a hover and a press; the list is the app's one shared menu
   * (`hudMenu.ts`, his pick for every menu, blocker 1855) — its corner
   * brackets open from the button, lock round the picked row, fall back on
   * a dismiss. `floatMenu` moves the list to `document.body` and fixes it
   * to the window, so no scrolling column clips it; it opens below the
   * button and goes above when the room below is short.
   *
   * Keyboard, as a native select: ↓ ↑ Enter Space open it; in the list
   * ↓ ↑ Home End move the lit row (disabled rows skipped), Enter or Space
   * picks it, Escape and Tab close it, letters jump to the row whose label
   * starts with them (type-ahead, also on the closed button). A press
   * outside closes it. `onchange` runs only when the value changes.
   */
  import type { HTMLButtonAttributes } from "svelte/elements";
  import { hudIn, hudOut } from "./hudMenu";
  import { floatMenu } from "./floatMenu";
  import { tip as tipAction, type TipArg } from "./tip";
  import { endRow, stepRow, typeAheadRow, TYPE_AHEAD_MS } from "./dropdownKeys";

  let {
    options,
    value = $bindable(),
    onchange,
    disabled = false,
    label,
    tip = undefined,
    placeholder = "",
    head = "",
    class: cls = "",
    style = undefined,
    align = "left",
    ...rest
  }: {
    options: DropdownOption<T>[];
    value?: T;
    onchange?: (value: T) => void;
    disabled?: boolean;
    /** The button's accessible name (the select's old aria-label). */
    label?: string;
    tip?: TipArg;
    /** Shown when the value matches no option. */
    placeholder?: string;
    /** A mono title over the rows (optional). */
    head?: string;
    class?: string;
    style?: string;
    align?: "left" | "right";
  } & Omit<HTMLButtonAttributes, "value" | "onchange" | "class" | "style" | "disabled"> = $props();

  const uid = `dd${++seq}`;
  let open = $state(false);
  let lit = $state(-1);
  let btn = $state<HTMLButtonElement | null>(null);
  let list = $state<HTMLElement | null>(null);
  let typed = "";
  let typedAt = 0;
  /**
   * Item 1342 review: a click on the button that only echoes the gesture that just closed the list is ignored — the
   * click a <label> round the button forwards after a press on its text closed the list, and the click a Space pick's
   * keyup can raise on the button the focus went back to. Without it both reopened the list at once.
   */
  let echoUntil = 0;
  const ECHO_MS = 400;
  const now = () => (typeof performance !== "undefined" ? performance.now() : Date.now());

  function onButtonClick(): void {
    if (now() < echoUntil) {
      echoUntil = 0;
      return;
    }
    if (open) close(true);
    else openList();
  }

  const chosen = $derived(options.findIndex((o) => o.value === value));
  const shown = $derived(chosen >= 0 ? options[chosen]!.label : placeholder);

  function openList(at?: number): void {
    if (disabled || open) return;
    lit = at ?? (chosen >= 0 && !options[chosen]?.disabled ? chosen : endRow(options, 1));
    open = true;
    queueMicrotask(() => {
      list?.focus({ preventScroll: true });
      reveal();
    });
  }

  function close(refocus: boolean): void {
    if (!open) return;
    open = false;
    if (refocus) btn?.focus({ preventScroll: true });
  }

  function choose(i: number): void {
    const o = options[i];
    if (!o || o.disabled) return;
    const changed = o.value !== value;
    close(true);
    if (!changed) return;
    value = o.value;
    onchange?.(o.value);
  }

  function reveal(): void {
    const row = list?.querySelector<HTMLElement>(`#${uid}-${lit}`);
    row?.scrollIntoView?.({ block: "nearest" });
  }

  function move(i: number): void {
    if (i < 0) return;
    lit = i;
    queueMicrotask(reveal);
  }

  /** A printable key: the type-ahead word grows; a pause starts a new one. */
  function typeAhead(e: KeyboardEvent): number {
    if (e.key.length !== 1 || e.metaKey || e.ctrlKey || e.altKey) return -2;
    const t = e.timeStamp || Date.now();
    typed = t - typedAt > TYPE_AHEAD_MS ? e.key : typed + e.key;
    typedAt = t;
    // A space mid-word is part of it; a space first is a pick (Space).
    if (typed === " ") {
      typed = "";
      return -2;
    }
    return typeAheadRow(options, open ? lit : chosen, typed);
  }

  function onButtonKey(e: KeyboardEvent): void {
    if (disabled) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      openList();
      return;
    }
    const at = typeAhead(e);
    if (at >= 0) {
      e.preventDefault();
      openList(at);
    }
  }

  function onListKey(e: KeyboardEvent): void {
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        move(stepRow(options, lit, 1));
        return;
      case "ArrowUp":
        e.preventDefault();
        move(stepRow(options, lit, -1));
        return;
      case "Home":
        e.preventDefault();
        move(endRow(options, 1));
        return;
      case "End":
        e.preventDefault();
        move(endRow(options, -1));
        return;
      case "Enter":
        e.preventDefault();
        e.stopPropagation();
        choose(lit);
        return;
      case "Escape":
        e.preventDefault();
        e.stopPropagation();
        close(true);
        return;
      case "Tab":
        close(false);
        return;
    }
    if (e.key === " " && !(typed && (e.timeStamp || Date.now()) - typedAt <= TYPE_AHEAD_MS)) {
      e.preventDefault();
      echoUntil = now() + ECHO_MS;
      choose(lit);
      return;
    }
    const at = typeAhead(e);
    if (at >= -1) e.preventDefault();
    if (at >= 0) move(at);
  }

  // A press anywhere but the button and the list closes it.
  $effect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      const t = e.target as Node;
      if (list?.contains(t) || btn?.contains(t)) return;
      // A press on the text of the <label> round the button: the label forwards its click to the button next.
      if (btn?.closest("label")?.contains(t)) echoUntil = now() + ECHO_MS;
      close(false);
    };
    window.addEventListener("pointerdown", away, true);
    return () => window.removeEventListener("pointerdown", away, true);
  });

  $effect(() => {
    if (disabled) open = false;
  });
</script>

<button
  {...rest}
  type="button"
  class="dd {cls}"
  class:open
  {style}
  bind:this={btn}
  {disabled}
  aria-haspopup="listbox"
  aria-expanded={open}
  aria-controls={open ? `${uid}-list` : undefined}
  aria-label={label}
  use:tipAction={tip}
  onclick={onButtonClick}
  onkeydown={onButtonKey}
>
  <span class="dd-v" class:dd-ph={chosen < 0}>{shown}</span>
  <svg class="dd-chev" viewBox="0 0 10 6" width="9" height="6" aria-hidden="true"><path d="M1 1l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" /></svg>
</button>
{#if open}
  <div
    id="{uid}-list"
    class="dd-menu hud-m"
    role="listbox"
    tabindex="-1"
    aria-label={label}
    aria-activedescendant={lit >= 0 ? `${uid}-${lit}` : undefined}
    bind:this={list}
    style:min-width="{Math.max(btn?.offsetWidth ?? 0, 140)}px"
    use:floatMenu={{ anchor: btn, align, prefer: "below", gap: 6 }}
    in:hudIn|global={{ anchor: btn }}
    out:hudOut|global
    onkeydown={onListKey}
  >
    {#if head}<div class="hud-head dd-head">{head}</div>{/if}
    {#each options as o, i (i)}
      <div
        id="{uid}-{i}"
        class="dd-row"
        class:hud-cur={i === chosen}
        role="option"
        aria-selected={i === lit}
        aria-checked={i === chosen}
        aria-disabled={o.disabled ? "true" : undefined}
        tabindex="-1"
        onpointermove={() => {
          if (!o.disabled && lit !== i) lit = i;
        }}
        onclick={() => choose(i)}
        onkeydown={() => {}}
      >
        <span class="dd-mark" aria-hidden="true">{i === chosen ? "✓" : ""}</span>
        <span class="dd-label">{o.label}</span>
        {#if o.detail}<span class="dd-detail">{o.detail}</span>{/if}
      </div>
    {/each}
  </div>
{/if}

<style>
  .dd {
    display: inline-flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
    max-width: 100%;
    height: 28px;
    padding: 0 8px 0 10px;
    border: 1px solid var(--line2);
    color: var(--ink);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background-color 120ms,
      border-color 120ms,
      box-shadow 120ms,
      transform 80ms ease-out;
  }
  .dd:disabled {
    cursor: default;
    opacity: 0.55;
  }
  .dd-v {
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  .dd-ph {
    color: var(--dim);
  }
  .dd-chev {
    flex: none;
    color: var(--dim);
    transition: transform 160ms ease;
  }
  .dd.open .dd-chev {
    transform: rotate(180deg);
    color: var(--accent-ink, var(--accent));
  }
  .dd-menu {
    max-width: min(440px, calc(100vw - 16px));
    overflow-y: auto;
    padding: 5px;
    display: flex;
    flex-direction: column;
    gap: 1px;
    border: 1px solid var(--line2);
    font-family: var(--sans);
    outline: none;
  }
  .dd-head {
    padding: 4px 6px 6px;
  }
  .dd-row {
    display: grid;
    grid-template-columns: 14px 1fr;
    gap: 1px 8px;
    align-items: center;
    padding: 6px 10px 6px 6px;
    color: var(--ink);
    font-size: 13px;
    text-align: left;
    white-space: nowrap;
    cursor: pointer;
    user-select: none;
  }
  .dd-row[aria-disabled="true"] {
    opacity: 0.45;
    cursor: default;
  }
  .dd-mark {
    color: var(--accent-ink, var(--accent));
    font-size: 11px;
    text-align: center;
  }
  .dd-label {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dd-detail {
    grid-column: 2;
    font-size: 11.5px;
    color: var(--dim);
    white-space: normal;
  }
  /* Jarvis: the well button, a lit edge on hover, a press that gives (item 927's), the accent ring while open. */
  :global(:where(:root:not([data-layout="classic"]))) .dd {
    border-radius: var(--r1);
    background: var(--well);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
  }
  :global(:where(:root:not([data-layout="classic"]))) .dd:hover:not(:disabled) {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--line2));
    background: color-mix(in srgb, var(--accent) 6%, var(--well));
  }
  :global(:where(:root:not([data-layout="classic"]))) .dd:active:not(:disabled) {
    transform: translateY(0.5px) scale(0.97);
    transition-duration: 40ms;
  }
  :global(:where(:root:not([data-layout="classic"]))) .dd:focus-visible {
    outline: none;
    border-color: color-mix(in srgb, var(--accent) 70%, var(--line2));
  }
  :global(:where(:root:not([data-layout="classic"]))) .dd.open {
    border-color: color-mix(in srgb, var(--accent) 70%, var(--line2));
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 14%, transparent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .dd-menu {
    border-radius: var(--r2);
    background: color-mix(in srgb, var(--raised) 97%, var(--term));
  }
  /* Classic (a backup): plain, the sheet and its 6 px corners, as HudSelect. */
  :global(:where([data-layout="classic"])) .dd {
    border-radius: 6px;
    background: var(--paper);
  }
  :global(:where([data-layout="classic"])) .dd-menu {
    border-radius: 8px;
    background: var(--sheet);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
  }
  :global(:where([data-layout="classic"])) .dd-row:hover,
  :global(:where([data-layout="classic"])) .dd-row[aria-selected="true"] {
    background: var(--paper);
  }
  @media (prefers-reduced-motion: reduce) {
    .dd,
    .dd-chev {
      transition: none;
    }
    :global(:where(:root:not([data-layout="classic"]))) .dd:active:not(:disabled) {
      transform: none;
    }
  }
</style>
