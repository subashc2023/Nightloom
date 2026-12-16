<script lang="ts" module>
  /** What an unmounted bar hands the next one (backlog 099): open, and
   *  with what. One bar is mounted at a time — the focused pane's. */
  const carried = { open: false, query: "" };
</script>

<script lang="ts">
  import { tip } from "./tip";
  import { onDestroy, onMount, tick } from "svelte";
  import Icon from "./Icon.svelte";
  import { app, toggleSidebar } from "./state.svelte";
  import { isMac } from "./platform";
  import { keptIsCurrent, registerFindBar } from "./search";
  import { imeEscape, layerAbove, openLayer } from "./escapeLayers";
  import { windowWants } from "./transcriptWindow.svelte";
  import {
    collectSegments,
    countLabel,
    currentMark,
    fieldHit,
    fieldScrollTop,
    findChord,
    findMatches,
    highlightApi,
    hitRange,
    isField,
    keepHit,
    markFallback,
    scrollRangeIntoView,
    SEARCH_CHORD_LABEL,
    stepHit,
    supportsHighlightApi,
    type Hit,
    type Highlighter,
    type Segments,
  } from "./find";

  /**
   * Find in page (nightshift backlog 106, first half): Chrome's bar, at
   * the top right of the transcript area. ⌘F opens it (`App.svelte`'s
   * `onShortcut` calls `show()`), and opens it again with the text
   * selected when it is already up; the page is searched as he types,
   * every hit lit and the current one brighter and scrolled into view;
   * ⏎ / ⇧⏎ in the field and ⌘G / ⌘⇧G anywhere step; ⎋ in the field
   * closes, and so does the ×.
   *
   * The page is whatever this is mounted beside: the bar sits inside
   * `App.svelte`'s `.content`, so its parent is the transcript, the open
   * note's preview, the Welcome page — whichever is showing. It searches
   * that parent's visible text from outside (`find.ts`'s walker) and
   * lights the hits from outside (the Highlight API, or `<mark>`s where
   * the webview lacks it), so the message components are untouched. A
   * page that changes under an open search — a reply streaming in, a chat
   * switch, a note opened — is searched again on the next frame, the
   * current hit kept where it still exists.
   *
   * A note being edited is a textarea, which has no text nodes: find
   * works on the note's preview, not its editor.
   *
   * The search-everywhere panel (backlog 117, board 11b) hands off here:
   * `openWith(query, turn)` opens the bar without taking focus, searches,
   * and makes current the first hit inside the transcript's
   * `[data-turn]` for that message — resolved on the observer's re-search
   * when the chat has not rendered yet. The link at the bar's right goes
   * the other way: "search all chats" opens the panel with this query,
   * and "back to results" while the panel holds an answer.
   */

  /**
   * `scoped` (nightshift backlog 242): a bar inside a modal — the Context
   * page — searching only its own parent. It is not the app's bar: it does
   * not register with the search panel, carries nothing to the next bar,
   * has no "search all chats" link. ~~and scrolls every box between the hit
   * and the page~~ (every bar does since item 901, 2026-11-23).
   * `prepare(query)` runs before each fresh search, so the page can unfold
   * what holds a match; `onclosed(el)` hears the close, with the element
   * holding the current hit.
   */
  interface Props {
    scoped?: boolean;
    prepare?: (query: string) => void;
    onclosed?: (current: Element | null) => void;
  }
  let { scoped = false, prepare, onclosed }: Props = $props();

  let open = $state(false);
  let query = $state("");
  let hits = $state<Hit[]>([]);
  let current = $state<number | null>(null);
  let bar = $state<HTMLDivElement | null>(null);
  let field = $state<HTMLInputElement | null>(null);
  // Full review (mac-ui #4): the bar is an Escape layer while it is open, so what opened after it takes Escape first.
  let layer: number | null = null;
  $effect(() => {
    if (!open) return;
    const l = openLayer("find");
    layer = l.id;
    return () => {
      l.release();
      layer = null;
    };
  });

  const label = $derived(countLabel(current, hits.length));

  let segments: Segments = { nodes: [], texts: [] };
  let painter: Highlighter | null = null;
  let observer: MutationObserver | null = null;
  let frame = 0;
  /** The turn `openWith` asked for and the page has not yet shown. */
  let pendingTurn: number | null = null;

  // Item 482: the transcript draws only its last messages until scrolled
  // up; while the app's bar is open it draws the whole chat, so every
  // message's text is there to search.
  $effect(() => {
    if (scoped) return;
    windowWants.all = open;
    return () => (windowWants.all = false);
  });

  onMount(() => {
    if (scoped) return;
    registerFindBar({ openWith, query: () => (open ? query : "") });
    // An open search follows the focus (backlog 099's leftover): the bar
    // is mounted per focused pane and per kind of page, so a click into
    // the other pane or a tab switch remounted it closed and empty. The
    // new bar reopens with the query and searches its own page, leaving
    // the focus where the click put it.
    if (carried.open) void reopen(carried.query);
  });
  // The bar leaves with its pane's focus (`{#if focused}` in App.svelte):
  // an open one must take its light and its observer with it, or the
  // highlights stay painted on the page and the observer keeps scheduling
  // searches against a bar that is gone (review E, 2026-09-17).
  onDestroy(() => {
    if (!scoped) {
      carried.open = open;
      carried.query = query;
    }
    close();
    if (!scoped) registerFindBar(null);
  });

  async function reopen(q: string) {
    query = q;
    open = true;
    await tick();
    watch();
    if (query) search(true);
  }

  /** The page: the bar's parent. Null before mount and while closed. */
  function page(): HTMLElement | null {
    return bar?.parentElement ?? null;
  }

  /** The bar itself and the toasts are chrome over the page, not the page. */
  function excluded(el: Element): boolean {
    return el === bar || el.classList.contains("toasts");
  }

  /** Whether the bar is up (the Context page's ⎋ closes it first). */
  export function isOpen(): boolean {
    return open;
  }

  /** Search again from the top, after the page under the bar changed
   *  wholesale (the Context page's pane switch); nothing while closed. */
  export async function research() {
    if (open && query) await fresh();
  }

  export async function show() {
    if (!open) {
      open = true;
      await tick();
      watch();
      if (query) await fresh();
    }
    field?.focus();
    field?.select();
  }

  /**
   * The panel's hand-off: open with `q` (the focus stays where it is —
   * in the panel, whose arrows keep previewing), search, and land on the
   * first hit inside turn `turn` when one is on the page. A chat that is
   * still loading has no such turn yet: the request is kept and resolved
   * by the observer's re-search once the transcript renders.
   */
  export async function openWith(q: string, turn?: number) {
    query = q;
    pendingTurn = turn ?? null;
    if (!open) {
      open = true;
      await tick();
      watch();
    }
    search(true);
  }

  export function close() {
    if (!open) return;
    if (onclosed) {
      const node = current === null ? null : segments.nodes[hits[current]?.start.seg];
      onclosed(isField(node) ? node.field : (node?.parentElement ?? null));
    }
    pendingTurn = null;
    unwatch();
    painter?.clear();
    painter = null;
    hits = [];
    current = null;
    segments = { nodes: [], texts: [] };
    open = false;
  }

  /**
   * Search the page for the field's text and light the hits. `fresh` puts
   * the current hit at the first one; otherwise the ordinal is kept across
   * a page change where it can be. The mark fallback edits the DOM, so the
   * observer stands aside while it paints.
   */
  function search(fresh: boolean) {
    const root = page();
    if (!root) return;
    if (!painter) painter = supportsHighlightApi() ? highlightApi() : markFallback(page);
    observer?.disconnect();
    painter.clear();
    segments = collectSegments(root, excluded);
    hits = findMatches(segments.texts, query);
    current = fresh ? (hits.length > 0 ? 0 : null) : keepHit(current, hits.length);
    let landed = false;
    if (pendingTurn !== null) {
      const i = hitInTurn(root, pendingTurn);
      if (i !== null) {
        current = i;
        pendingTurn = null;
        landed = true;
      }
    }
    painter.apply(segments, hits, current);
    if (fresh || landed) reveal();
    watch();
  }

  /**
   * The first hit whose text sits inside `[data-turn="turn"]`, or null.
   * A turn on the page with no hit inside it — the hit was in the chat's
   * name, or in text the transcript folds — gives up the request rather
   * than waiting for a render that will not come, and scrolls the turn
   * itself into view instead.
   */
  function hitInTurn(root: HTMLElement, turn: number): number | null {
    const sel = `[data-turn="${turn}"]`;
    for (let i = 0; i < hits.length; i++) {
      const node = segments.nodes[hits[i].start.seg];
      // A field's hit counts by the field's place (an edit box in the turn).
      const el = isField(node) ? node.field : node?.parentElement;
      if (el?.closest(sel)) return i;
    }
    const el = root.querySelector<HTMLElement>(sel);
    if (el) {
      pendingTurn = null;
      const r = root.ownerDocument.createRange();
      r.selectNodeContents(el);
      scrollRangeIntoView(r, root);
    }
    return null;
  }

  /** Re-light with a new current hit and bring it into view. */
  function step(dir: 1 | -1) {
    const root = page();
    if (!root || !painter) return;
    current = stepHit(current, dir, hits.length);
    observer?.disconnect();
    painter.clear();
    painter.apply(segments, hits, current);
    watch();
    reveal();
  }

  /** The field holding the current hit, marked `find-current-field` so
   *  the box itself shows where the hit is (backlog 162). */
  let litField: Element | null = null;
  function unlightField() {
    litField?.classList.remove("find-current-field");
    litField = null;
  }

  /**
   * A hit in an editable field (backlog 162): the range is selected in a
   * textarea — the selection is the highlight a textarea can show — the
   * field's own scroll brings the line into its box, and the field is
   * scrolled into the page like any hit. The focus stays in the bar, so
   * ⏎ keeps stepping; `preventScroll` on nothing, since nothing is
   * focused.
   */
  function revealField(root: HTMLElement, f: { field: Element; start: number; end: number }) {
    const el = f.field;
    if (el instanceof HTMLTextAreaElement) {
      try {
        el.setSelectionRange(f.start, f.end);
      } catch {
        // A field that cannot take a selection is still scrolled to.
      }
      const lh = parseFloat(getComputedStyle(el).lineHeight) || 20;
      if (el.scrollHeight > el.clientHeight) el.scrollTop = fieldScrollTop(el.value, f.start, lh, el.clientHeight);
    }
    el.classList.add("find-current-field");
    litField = el;
    const r = root.ownerDocument.createRange();
    r.selectNode(el);
    scrollRangeIntoView(r, root);
  }

  /** Scroll the current hit into the middle of its scroller. */
  function reveal() {
    const root = page();
    unlightField();
    if (!root || current === null) return;
    const inField = fieldHit(segments, hits[current]);
    if (inField) {
      revealField(root, inField);
      return;
    }
    let range: Range | null = null;
    if (painter?.mutates) {
      const mark = currentMark(root);
      if (mark) {
        range = root.ownerDocument.createRange();
        range.selectNodeContents(mark);
      }
    } else {
      range = hitRange(segments, hits[current]);
    }
    if (range) scrollRangeIntoView(range, root);
  }

  /** Watch the page for changes and search again on the next frame. */
  function watch() {
    const root = page();
    if (!root) return;
    if (!observer) {
      observer = new MutationObserver(() => {
        if (frame) return;
        frame = requestAnimationFrame(() => {
          frame = 0;
          if (open) search(false);
        });
      });
    }
    observer.observe(root, { childList: true, characterData: true, subtree: true });
    // A textarea's value changes without a mutation (backlog 162): typing
    // into the composer under an open search re-runs it the same way.
    root.addEventListener("input", onFieldInput, true);
  }

  function onFieldInput(e: Event) {
    if (e.target === field) return;
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (open) search(false);
    });
  }

  function unwatch() {
    observer?.disconnect();
    observer = null;
    page()?.removeEventListener("input", onFieldInput, true);
    unlightField();
    if (frame) cancelAnimationFrame(frame);
    frame = 0;
  }

  function onInput() {
    pendingTurn = null;
    void fresh();
  }

  /** A fresh search, after the page has unfolded what holds a match. */
  async function fresh() {
    if (prepare) {
      prepare(query);
      await tick();
    }
    if (open) search(true);
  }

  /** The bar's link: the panel, with this query (board 11c's "from ⌘F"),
   *  or back to the results it already holds. */
  function toPanel() {
    // Item 1004: an answer kept for another project is not "the results".
    if (!keptIsCurrent(app.search, app.project?.id ?? null)) app.search.query = query;
    if (app.layout.sidebarCollapsed) toggleSidebar();
    app.search.open = true;
  }

  function fieldKeys(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      step(e.shiftKey ? -1 : 1);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  }

  /** ⌘G / ⌘⇧G step from anywhere while the bar is open; ⌘F is App.svelte's. */
  function windowKeys(e: KeyboardEvent) {
    if (!open) return;
    // The app's bar stands aside while the Context page is over it: its
    // own bar takes ⌘G there (backlog 242).
    if (!scoped && app.showContext) return;
    // Item 1303: Escape closes the open bar from anywhere, not only from its
    // field — unless something nearer (a popover, the composer) took it first.
    // Full review (mac-ui #4): ~~whoever's listener was added first~~ — the topmost by open order: a card or a
    // dialog opened after the bar takes it; an input method's Escape (a composition cancelled) is never the bar's.
    if (e.key === "Escape" && !e.defaultPrevented) {
      if (imeEscape(e) || layerAbove(layer)) return;
      e.preventDefault();
      close();
      return;
    }
    const chord = findChord(e, isMac ? e.metaKey : e.ctrlKey);
    if (chord === "next" || chord === "prev") {
      e.preventDefault();
      step(chord === "next" ? 1 : -1);
    }
  }
</script>

<svelte:window onkeydown={windowKeys} />

{#if open}
  <div class="find-bar" data-find-in-page bind:this={bar} role="search" aria-label="Find in page">
    <input data-no-swap autocorrect="off" autocapitalize="off"
      class="find-field"
      bind:this={field}
      bind:value={query}
      oninput={onInput}
      onkeydown={fieldKeys}
      placeholder="Find"
      aria-label="Find in page"
      autocomplete="off"
      spellcheck="false"
    />
    <span class="find-count" class:none={query.length > 0 && hits.length === 0}>{label}</span>
    <button class="find-btn up" use:tip={"Previous match (⇧⏎)"} disabled={hits.length === 0} onclick={() => step(-1)}>
      <Icon name="chev" size={12} />
    </button>
    <button class="find-btn" use:tip={"Next match (⏎)"} disabled={hits.length === 0} onclick={() => step(1)}>
      <Icon name="chev" size={12} />
    </button>
    {#if !scoped && !app.search.open}
      <!-- The way to the search panel (backlog 117), in the bar's own
           voice since backlog 139 (blocker 203, board a): a glyph button
           before the ×, the words in its tooltip; the dot says the panel
           still holds results to go back to. -->
      <button
        class="find-btn find-all"
        class:kept={keptIsCurrent(app.search, app.project?.id ?? null)}
        use:tip={keptIsCurrent(app.search, app.project?.id ?? null) ? `Back to the results (${SEARCH_CHORD_LABEL})` : `Search all chats for this (${SEARCH_CHORD_LABEL})`}
        aria-label={keptIsCurrent(app.search, app.project?.id ?? null) ? "Back to the search results" : "Search all chats"}
        onclick={toPanel}
      >
        <Icon name="search" size={12} />
      </button>
    {/if}
    <button class="find-btn" use:tip={"Close (⎋)"} onclick={close}>
      <Icon name="x" size={12} />
    </button>
  </div>
{/if}

<style>
  /* Positioned by `App.svelte`'s `.content`, the transcript's area: top
     right, clear of the message navigator's strip at the right edge. */
  .find-bar {
    position: absolute;
    top: 8px;
    right: 26px;
    z-index: 10;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px 6px;
    background: var(--sheet);
    border: 1px solid var(--line2);
    border-radius: 8px;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.35);
    font-family: var(--sans);
  }
  .find-field {
    width: 14rem;
    background: var(--well);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 4px 8px;
    font: inherit;
    font-size: 13px;
    color: var(--ink);
    outline: none;
  }
  .find-field:focus {
    border-color: var(--accent);
  }
  .find-field::placeholder {
    color: var(--dim);
  }
  .find-count {
    min-width: 4.5rem;
    padding: 0 6px;
    font-size: 11.5px;
    color: var(--dim);
    text-align: right;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .find-count.none {
    color: var(--failed);
  }
  .find-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: 5px;
    background: transparent;
    color: var(--ink2);
    cursor: pointer;
  }
  .find-btn:hover:not(:disabled) {
    background: var(--well);
    color: var(--ink);
  }
  .find-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .find-btn.up :global(svg) {
    transform: rotate(180deg);
  }
  /* ~~The link to the search panel (backlog 117), after a hairline
     (`.find-sep`, `.find-link`, `.find-link-key`).~~ Superseded 2026-09-17
     (backlog 139): the way to the panel is a `find-btn` like its
     neighbours, before the ×; a dot at its corner while the panel holds
     results. */
  .find-all {
    position: relative;
  }
  .find-all.kept::after {
    content: "";
    position: absolute;
    top: 3px;
    right: 3px;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
  }

  /* Item 567 (Filament IV stage 10): the bar as a Filament IV menu — the
     card colour, square-ish corners, a light shadow; the field on the
     code ground in mono, the count in mono. Filament IV only (item 542's
     gate); Classic keeps the rules above. */
  :global(:where(:root:not([data-layout="classic"]))) .find-bar {
    gap: 3px;
    padding: 5px;
    background: var(--raised);
    border-radius: var(--r2);
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.4);
  }
  :global(:where(:root:not([data-layout="classic"]))) .find-field {
    height: 28px;
    box-sizing: border-box;
    background: var(--term);
    border-color: var(--line2);
    border-radius: var(--r1);
    font-family: var(--mono);
    font-size: 12.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .find-count {
    font-family: var(--mono);
    font-size: 11px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .find-btn {
    width: 26px;
    height: 26px;
    border-radius: var(--r1);
  }
  :global(:where(:root:not([data-layout="classic"]))) .find-btn:hover:not(:disabled) {
    background: var(--well2);
  }
</style>
