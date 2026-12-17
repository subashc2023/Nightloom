<script lang="ts">
  /**
   * A page inside a reply (nightshift item 770): the card `replyPages.ts`
   * mounts where a reply's ```html page block stands. The page is drawn by
   * `HtmlPage` in its sandbox, as tall as its own content (item 1337: no cap),
   * with the app's colours as CSS variables and the kit loadable by name.
   *
   * The card's buttons (item 1337: at its foot, shown on hover; a head
   * bar until then): Source/Page, Copy (the HTML as
   * written), Reload, Expand (the page over the whole window; Close or
   * Esc), and Hide/Show. Whether a page opens drawn or as this one line
   * is the setting (`replyPagePrefs`); what he chose for a page, and its
   * Source/Page, are kept by the page's content (`viewState`, persisted),
   * so they survive a reload, a tab switch and a rewind that keeps the
   * reply. The frame is made only near the viewport, and at most
   * `MAX_LIVE` at once (`replyPageLive.ts`).
   *
   * The Mac's transcript (both looks), its asides, and the phone share
   * this component.
   *
   * Item 1337 (his pick, "lit ground", blocker 2736): the page is drawn as
   * part of the reply — no frame, no head bar, its full height with no
   * scroll inside. While the pointer is on it the dot ground behind it
   * lights amber and its buttons (Source · Copy · Reload · Expand · Hide,
   * a reply footer's) show at its bottom right; their row always keeps its
   * height, so nothing moves. The hover is the card's, wherever the pointer
   * came in (`replyPageInline.ts`). The page keeps the height it last drew
   * at (`page.h:`), so drawing it again — on scrolling back, a switch, a
   * Reload — does not change its size; and the page's own area is left out
   * of scroll anchoring, so a page that grows or folds above the lines he
   * is reading does not move them.
   */
  import { onDestroy, tick, untrack } from "svelte";
  import HtmlPage from "./HtmlPage.svelte";
  import Icon from "./Icon.svelte";
  import { tip } from "./tip";
  import { viewGet, viewSet } from "./viewState";
  import { replyPagePrefs } from "./replyPagePrefs.svelte";
  import { pageHead } from "./replyPage";
  import { readKitTheme } from "./pageTheme";
  import { kitNames } from "./pageKit";
  import { rest, wake, type LivePage } from "./replyPageLive";
  import type { Scheme } from "./htmlPage";
  import { hoverWatch, keepBelow, nativeAnchoring, scrollerOf } from "./replyPageInline";

  let {
    html,
    title,
    pageKey,
    copy,
  }: {
    html: string;
    title: string;
    /** The page's content key (`pageOf`): what its kept choices are filed under. */
    pageKey: string;
    /** Put text on the clipboard, the surface's own way. */
    copy?: (text: string) => void;
  } = $props();

  const scheme: Scheme = typeof document !== "undefined" && document.documentElement.dataset.scheme === "light" ? "light" : "dark";
  const baseHead = pageHead(readKitTheme(null, scheme));
  // Item 1337: the page's text lines up with the reply's (no inset of its own); the frame is always as tall as the
  // page, so the page never scrolls up and down inside it — WebKit drew the unused scroll track as a white strip down
  // the page's right edge at phone width (seen in the design round, in today's framed card too).
  const head = baseHead + "<style>:where(body){padding:2px 0}:where(html){overflow-y:hidden}</style>";
  /** Item 1337: a page in a reply is drawn at its full height, with no scroll inside, up to `CEIL_SCREENS` window
   *  heights; past that it scrolls inside (a runaway page must not leave a block thousands of px tall). */
  const CEIL_SCREENS = 5;
  const kits = $derived(kitNames(html).names);

  // "" = follow the setting; "open" / "closed" = his choice for this page.
  let chosen = $state(viewGet(`page.show:${untrack(() => pageKey)}`, ""));
  let source = $state(viewGet(`page.source:${untrack(() => pageKey)}`, false));
  const open = $derived(chosen === "open" || (chosen === "" && !replyPagePrefs.collapsed));
  function setOpen(on: boolean): void {
    const follows = on === !replyPagePrefs.collapsed;
    chosen = follows ? "" : on ? "open" : "closed";
    viewSet(`page.show:${pageKey}`, chosen, "");
  }
  function setSource(on: boolean): void {
    source = on;
    viewSet(`page.source:${pageKey}`, on, false);
  }
  // Item 1337: the height the page last drew at, so it takes that height before it has drawn again (in memory only:
  // a relaunch's window may be another width).
  let lastH = $state(viewGet(`page.h:${untrack(() => pageKey)}`, 0));
  function onfit(h: number): void {
    const v = Math.ceil(h);
    if (v === lastH) return;
    lastH = v;
    viewSet(`page.h:${pageKey}`, v, 0, { session: true });
  }

  let card = $state<HTMLElement | null>(null);
  let near = $state(false);
  // 770 review: on screen now (no margin). Only these are never put to sleep; a card put to sleep while still
  // near (`dozed`) waits until it is on screen, or leaves and comes back, so two near cards never wake each
  // other in turn. Before this, every card within the 900 px band stayed live: 9 of 12 small pages at 1000 tall.
  let seen = $state(false);
  let dozed = $state(false);
  let awake = $state(false);
  let reloads = $state(0);
  let big = $state(false);
  let copied = $state(false);
  let hot = $state(false);
  let ceil = $state(4000);
  let hw: ReturnType<typeof hoverWatch> | null = null;
  // Item 1337: the height the card was last seen at (the fallback anchoring below, for a browser without it).
  let seenH = 0;

  const me: LivePage = {
    near: () => seen,
    distance: () => {
      if (!card) return Infinity;
      const r = card.getBoundingClientRect();
      return Math.abs((r.top + r.bottom) / 2 - window.innerHeight / 2);
    },
    sleep: () => {
      awake = false;
      dozed = true;
    },
  };

  // The frame is made when the card nears the viewport (two screens' margin), and kept until another needs its place.
  $effect(() => {
    if (!card || typeof IntersectionObserver === "undefined") {
      near = true;
      seen = true;
      return;
    }
    const io = new IntersectionObserver((all) => (near = all[all.length - 1].isIntersecting), { rootMargin: "900px 0px" });
    const on = new IntersectionObserver((all) => (seen = all[all.length - 1].isIntersecting));
    io.observe(card);
    on.observe(card);
    return () => {
      io.disconnect();
      on.disconnect();
    };
  });
  const wants = $derived(open && !source);
  $effect(() => {
    if (!near && dozed) dozed = false;
    if (wants && near && !awake && (!dozed || seen)) {
      dozed = false;
      awake = true;
      ceil = Math.max(1200, Math.round(window.innerHeight * CEIL_SCREENS));
      untrack(() => wake(me));
    } else if (!wants && awake) {
      awake = false;
      untrack(() => rest(me));
    }
  });
  onDestroy(() => rest(me));

  // Item 1337: the hover is the card's — lit wherever the pointer came in, kept while it is over the page's frame.
  $effect(() => {
    if (!card) return;
    const w = hoverWatch(card, (on) => (hot = on));
    hw = w;
    return () => {
      w.stop();
      hw = null;
    };
  });

  // Item 1337: where the browser has no scroll anchoring, hold what he reads by hand when the page above it changes
  // height (WebKit anchors on what follows the page itself, as `.rp-body` opts out).
  $effect(() => {
    const el = card;
    if (!el || typeof ResizeObserver === "undefined" || nativeAnchoring()) return;
    seenH = el.offsetHeight;
    const ro = new ResizeObserver(() => {
      const h = el.offsetHeight;
      const d = h - seenH;
      seenH = h;
      const sc = d ? scrollerOf(el) : null;
      if (!sc) return;
      const by = keepBelow(el.getBoundingClientRect().top, sc.getBoundingClientRect().top, d);
      if (by) sc.scrollTop += by;
    });
    ro.observe(el);
    return () => ro.disconnect();
  });

  /**
   * Item 1337: Hide and Source/Page change the card's height under his pointer. A card that starts above the view
   * (a tall page, its buttons at its foot) keeps its foot where it was, so the lines under it stay where he is
   * reading and the folded line lands where the buttons were; one that starts in view changes downward, as text does.
   */
  async function keeping(change: () => void): Promise<void> {
    const el = card;
    const sc = scrollerOf(el);
    const before = el?.getBoundingClientRect();
    const top = sc?.getBoundingClientRect().top;
    change();
    if (!el || !sc || !before || top === undefined || keepBelow(before.top, top, 1) === 0) return;
    await tick();
    const by = el.getBoundingClientRect().bottom - before.bottom;
    if (by) sc.scrollTop += by;
    seenH = el.offsetHeight;
  }

  function doCopy(): void {
    if (copy) copy(html);
    else void navigator.clipboard?.writeText(html);
    copied = true;
    setTimeout(() => (copied = false), 1200);
  }

  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }
  function onkey(e: KeyboardEvent): void {
    if (big && e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      big = false;
    }
  }
  const lines = $derived(html.split("\n").length);
  const tipPage = "A page this reply wrote. It runs in a sandbox: no network, nothing of the app.";
</script>

<svelte:window onkeydown={onkey} />

<div class="rp" class:closed={!open} class:hot bind:this={card} data-reply-page role="group" aria-label={title}>
  {#if open}
    <div class="rp-body">
      {#if source}
        <pre class="rp-source"><code>{html}</code></pre>
      {:else}
        <i class="rp-ground" aria-hidden="true"></i>
        {#if awake}
          {#key reloads}
            <HtmlPage {html} {scheme} place={`reply-page:${pageKey}`} {title} fit cap={ceil} {head} start={lastH ? Math.min(lastH, ceil) : undefined} {onfit} onleave={() => hw?.left()} />
          {/key}
        {:else}
          <div class="rp-asleep" style:height={`${lastH ? Math.min(lastH, ceil) : 120}px`}>The page draws when it is on screen.</div>
        {/if}
      {/if}
    </div>
    <div class="rp-acts">
      <button class="ns-btn ghost small" class:on={source} use:tip={source ? "Show the page" : "Show the page's HTML"} onclick={() => void keeping(() => setSource(!source))}>
        <Icon name={source ? "note" : "code"} size={12} /> {source ? "Page" : "Source"}
      </button>
      <button class="ns-btn ghost small" use:tip={"Copy the page's HTML"} onclick={doCopy}><Icon name={copied ? "check" : "copy"} size={12} /> {copied ? "Copied" : "Copy"}</button>
      {#if !source}
        <button class="ns-btn ghost small" use:tip={"Draw the page again from the start"} onclick={() => (reloads += 1)}><Icon name="refresh" size={12} /> Reload</button>
        <button class="ns-btn ghost small" use:tip={"Show the page over the whole window"} onclick={() => (big = true)}><Icon name="full" size={12} /> Expand</button>
      {/if}
      <button class="ns-btn ghost small" use:tip={"Fold this page to one line"} onclick={() => void keeping(() => setOpen(false))}><Icon name="eye-off" size={12} /> Hide</button>
    </div>
  {:else}
    <div class="rp-fold">
      <span class="rp-dot"></span>
      <span class="rp-title" use:tip={tipPage}>{title}</span>
      {#each kits as k (k)}<span class="rp-kit">{k}</span>{/each}
      <span class="rp-meta">{lines} line{lines === 1 ? "" : "s"} of HTML</span>
      <span class="rp-gap"></span>
      <button class="ns-btn ghost small" use:tip={"Copy the page's HTML"} onclick={doCopy}><Icon name={copied ? "check" : "copy"} size={12} /> {copied ? "Copied" : "Copy"}</button>
      <button class="ns-btn ghost small" use:tip={"Draw the page here"} onclick={() => setOpen(true)}><Icon name="note" size={12} /> Show</button>
    </div>
  {/if}
</div>

{#if big}
  <div class="rp-over" use:portal role="dialog" aria-modal="true" aria-label={`${title}, over the whole window`}>
    <div class="rp-over-head">
      <span class="rp-title">{title}</span>
      <span class="rp-gap"></span>
      <button class="rp-btn" onclick={() => (big = false)}>Close <span class="rp-esc">Esc</span></button>
    </div>
    <div class="rp-over-body">
      <HtmlPage {html} {scheme} place={`reply-page-big:${pageKey}`} {title} head={baseHead} />
    </div>
  </div>
{/if}

<style>
  /* Item 1337: the page is part of the reply — no frame, ground or head bar. */
  .rp {
    position: relative;
    margin: 0.6em 0 0.4em;
    display: flex;
    flex-direction: column;
  }
  .rp-body {
    position: relative;
    isolation: isolate;
    /* The page's own area never anchors the transcript's scroll: the browser anchors on what follows it, so the page
       growing (or drawing at last) above the lines he reads does not move them. */
    overflow-anchor: none;
  }
  .rp-body :global(.html-page) {
    position: relative;
    z-index: 1;
    background: transparent;
  }
  /* Look H, "lit ground": the app's dot ground behind the page, lit amber while the pointer is on the card. It opens
     from the middle (its mask grows from the centre), whichever edge the pointer came in by, and closes the same way. */
  .rp-ground {
    position: absolute;
    inset: -8px -12px;
    z-index: 0;
    pointer-events: none;
    border-radius: var(--r2, 8px);
    background-image: radial-gradient(circle, color-mix(in srgb, var(--accent) 70%, transparent) 1.3px, transparent 1.6px);
    background-size: 14px 14px;
    background-position: center;
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 12%, transparent);
    -webkit-mask-image: radial-gradient(ellipse 75% 70% at 50% 50%, #000 30%, transparent 85%);
    mask-image: radial-gradient(ellipse 75% 70% at 50% 50%, #000 30%, transparent 85%);
    -webkit-mask-repeat: no-repeat;
    mask-repeat: no-repeat;
    -webkit-mask-position: center;
    mask-position: center;
    -webkit-mask-size: 30% 30%;
    mask-size: 30% 30%;
    opacity: 0;
    transition:
      opacity 0.2s ease,
      -webkit-mask-size 0.2s ease,
      mask-size 0.2s ease;
  }
  .rp.hot .rp-ground {
    opacity: 1;
    -webkit-mask-size: 100% 100%;
    mask-size: 100% 100%;
    transition:
      opacity 0.34s cubic-bezier(0.3, 0.6, 0.3, 1),
      -webkit-mask-size 0.34s cubic-bezier(0.3, 0.6, 0.3, 1),
      mask-size 0.34s cubic-bezier(0.3, 0.6, 0.3, 1);
  }
  /* The buttons: a reply footer's, at the page's bottom right, shown while the card is hovered or a button has the
     focus, with a short rise. The row always keeps its height, so nothing under the page moves when they show. */
  /* The row stays a scroll anchor on purpose: with it opted out too (tried, 1337 review), a page straddling the top of
     the view had no anchor inside it, so the browser held the card's top and the lines under a growing page moved
     986 px (WebKit probe). Hide removes the row, so the browser corrects nothing there and keeping() does it, measured
     after layout — if the browser did correct, keeping() finds nothing left to move (no double correction). */
  .rp-acts {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    align-items: center;
    gap: 2px;
    min-height: 26px;
    padding-top: 2px;
    opacity: 0;
    transform: translateY(-2px);
    transition:
      opacity 0.14s ease,
      transform 0.14s ease;
  }
  .rp.hot .rp-acts,
  .rp-acts:focus-within {
    opacity: 1;
    transform: none;
  }
  @media (hover: none) {
    .rp-acts {
      opacity: 1;
      transform: none;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .rp-ground,
    .rp.hot .rp-ground,
    .rp-acts {
      transition: none;
    }
  }
  .rp-acts :global(.ns-btn.small),
  .rp-fold :global(.ns-btn.small) {
    gap: 4px;
  }
  .rp-acts :global(.ns-btn.on) {
    color: var(--ink);
    border-color: var(--line2, var(--line));
  }
  /* The phone page has no app.css `.ns-ico`: the line icons' stroke, here. */
  .rp :global(svg.ns-ico) {
    stroke: currentColor;
    fill: none;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
    flex: none;
  }
  /* Hidden: one line, always shown (there is nothing to hover), as a folded thinking row reads. */
  .rp-fold {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 3px 0;
    font-size: 12px;
    color: var(--dim);
  }
  .rp-dot {
    flex: none;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: var(--glow-accent, 0 0 6px var(--accent));
  }
  .rp-title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rp-fold .rp-title {
    color: var(--ink2, var(--ink, var(--text)));
  }
  .rp-over-head .rp-title {
    color: var(--ink, var(--text));
    font-weight: 500;
  }
  .rp-kit,
  .rp-meta {
    flex: none;
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 10.5px;
    color: var(--dim);
  }
  .rp-kit {
    border: 1px solid var(--line, var(--border));
    border-radius: 999px;
    padding: 0 6px;
  }
  .rp-gap {
    flex: 1;
    min-width: 4px;
  }
  .rp-over-head {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 8px 12px;
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--dim);
    background: var(--sheet, var(--bg));
    border-bottom: 1px solid var(--line, var(--border));
  }
  .rp-btn {
    flex: none;
    font: inherit;
    font-size: 11px;
    color: var(--dim);
    background: transparent;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 1px 6px;
    cursor: pointer;
    white-space: nowrap;
  }
  .rp-btn:hover {
    color: var(--ink, var(--text));
    border-color: var(--line, var(--border));
    background: var(--well);
  }
  .rp-esc {
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 10px;
    opacity: 0.7;
  }
  /* Source is code, so it keeps a code box. */
  .rp-source {
    margin: 0;
    padding: 10px 12px;
    max-height: 420px;
    overflow: auto;
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 12px;
    line-height: 1.5;
    color: var(--ink, var(--text));
    background: var(--term, var(--well));
    border: 1px solid var(--line, var(--border));
    border-radius: var(--r2, 8px);
    white-space: pre;
  }
  .rp-source code {
    font: inherit;
    background: none;
    padding: 0;
    border: none;
  }
  .rp-asleep {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 12px;
    color: var(--dim);
  }
  .rp-over {
    position: fixed;
    inset: 0;
    z-index: 1000;
    display: flex;
    flex-direction: column;
    background: var(--paper, var(--bg));
  }
  .rp-over-body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  @media (max-width: 520px) {
    .rp-kit {
      display: none;
    }
  }
</style>
