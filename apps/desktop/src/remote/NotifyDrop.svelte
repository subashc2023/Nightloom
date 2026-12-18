<script lang="ts">
  /**
   * Item 1065, Notifications 2 (his pick, 1:18 PM Dec 1): round-1 A's sheet, B's swipe left to clear, C's drop from
   * the top — it unrolls from the bell as its rows are dealt in, and is as tall as its rows need, up to the whole
   * screen (then the list scrolls under its head, with a fade at the foot). Push to this iPhone is the list's last
   * card (switch, Send a test), so push lives in the same sheet. Swipe the grabber up, tap X or the scrim to close.
   *
   * Height follows the rows without animating height: the drop's ground is a full-height layer whose clip-path
   * bottom follows the content (`--h`), so a row dealt in or swiped clear grows or shrinks it on a spring; rows
   * below a cleared one glide up (FLIP, transform). Styles: screens1065.css (§ Notifications 2).
   */
  import { onMount, tick } from "svelte";
  import { slide } from "svelte/transition";
  import P2Icon from "./P2Icon.svelte";
  import PushRow from "./PushRow.svelte";
  import type { PushHost } from "./push";
  import { glideFrom, measure, pullCloses, stillNow, swipeClears } from "./screens1065";
  import { dayGroups, rowTime } from "./notifyDays";

  export interface DropRow {
    key: string;
    unseen: boolean;
    label: string;
    sub: string;
    when: string;
    /** Item 1352 (5): when it happened (ISO), for its day's head. */
    at?: string | null;
    tone: "ok" | "bad" | "need";
    /** It opens a chat (a row without one is inert, B4). */
    opens: boolean;
    /** Blocker 2479: a run of identical rows folded into this one — each of them, newest first; absent for a lone row. */
    kids?: DropRow[];
    /** The fold is open (kept on this phone). */
    open?: boolean;
  }
  interface Props {
    rows: DropRow[];
    unseen: number;
    /** Older, seen rows not listed, and rows he cleared (B6). */
    older: number;
    /** No row in the feed at all (B7's "Nothing handled yet."). */
    never: boolean;
    pushHosts: PushHost[] | null;
    /** Opened from another door to push: the push card starts unfolded. */
    pushFirst: boolean;
    onmarkone: (key: string) => void;
    onmarkall: () => void;
    onclear: (key: string) => void;
    onopenrow: (key: string) => void;
    /** Blocker 2479: a folded run's row was tapped — open or shut its fold. */
    ontogglerun?: (key: string) => void;
    onclose: () => void;
  }
  let { rows, unseen, older, never, pushHosts, pushFirst, onmarkone, onmarkall, onclear, onopenrow, ontogglerun, onclose }: Props = $props();
  // Item 1352 (5): a head per day the rows happened on (~~one "Tonight" for all~~).
  const days = $derived(dayGroups(rows, (r) => r.at, (r) => r.kids?.length ?? 1, Date.now()));

  const still = stillNow();
  let inner = $state<HTMLElement | null>(null);
  let list = $state<HTMLElement | null>(null);
  /** The content's height (px) — the ground's clip follows it. */
  let h = $state(0);
  let full = $state(false);
  /** A row being swiped (its key) and how far; a row on its way out. */
  let sx = $state<{ key: string; dx: number } | null>(null);
  let leaving = $state<string | null>(null);
  /** A pull up on the grabber (px, ≤ 0). */
  let pullY = $state(0);
  let pulling = $state(false);
  /** Rows on screen when it opened are dealt in; later arrivals slide in on their own. */
  let dealt = $state(false);

  onMount(() => {
    const ro = new ResizeObserver(() => {
      if (!inner || !list) return;
      h = inner.offsetHeight;
      full = list.scrollHeight > list.clientHeight + 2;
    });
    if (inner) ro.observe(inner);
    if (list) ro.observe(list);
    setTimeout(() => (dealt = true), still ? 0 : 500); // 1065e: every row dealt by ~450 ms
    // Another door asked for push: the list opens at its last card.
    if (pushFirst) setTimeout(() => list?.scrollTo({ top: list.scrollHeight, behavior: still ? "auto" : "smooth" }), still ? 0 : 480);
    return () => ro.disconnect();
  });

  /** The drop unrolls from the bell: from a sliver under it, out to its width and down to its height. */
  function unroll(_n: Element, { out = false }: { out?: boolean } = {}) {
    const from = pullY;
    return {
      duration: still ? 0 : out ? 180 : 280, // 1065e: was 240 / 420
      easing: out ? (t: number) => t * t : (t: number) => 1 - Math.pow(1 - t, 3) + Math.sin(t * Math.PI) * 0.04,
      css: (t: number) =>
        out
          ? `transform: translate3d(0, ${(from * t).toFixed(1)}px, 0) scale(${0.6 + 0.4 * t}, ${0.04 + 0.96 * t}); opacity: ${Math.min(1, t * 2)};`
          : `transform: scale(${0.6 + 0.4 * t}, ${0.04 + 0.96 * t}); opacity: ${Math.min(1, t * 3)};`,
    };
  }

  // ---- swipe a row left to clear it (B's swipe) ----
  function swipe(node: HTMLElement, key: string) {
    let x0 = 0;
    let y0 = 0;
    let t0 = 0;
    let id: number | null = null;
    let axis: "x" | "y" | null = null;
    const down = (e: PointerEvent) => {
      if ((e.target as Element | null)?.closest?.(".h-hseen")) return;
      id = e.pointerId;
      x0 = e.clientX;
      y0 = e.clientY;
      t0 = performance.now();
      axis = null;
    };
    const move = (e: PointerEvent) => {
      if (e.pointerId !== id) return;
      const dx = e.clientX - x0;
      const dy = e.clientY - y0;
      if (axis === null && Math.hypot(dx, dy) > 8) {
        axis = Math.abs(dx) > Math.abs(dy) ? "x" : "y";
        if (axis === "x") node.setPointerCapture?.(e.pointerId);
      }
      if (axis === "x") sx = { key, dx: Math.min(0, dx) };
    };
    const up = (e: PointerEvent) => {
      if (e.pointerId !== id) return;
      id = null;
      if (axis !== "x" || !sx) return;
      const dx = sx.dx;
      if (swipeClears(dx, node.offsetWidth, performance.now() - t0)) void clear(key);
      else sx = null;
      // A swipe is not a tap on the row.
      const stop = (ev: Event) => ev.stopPropagation();
      node.addEventListener("click", stop, { capture: true, once: true });
      setTimeout(() => node.removeEventListener("click", stop, { capture: true }), 0);
    };
    node.addEventListener("pointerdown", down);
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", up);
    node.addEventListener("pointercancel", up);
    return {
      destroy() {
        node.removeEventListener("pointerdown", down);
        node.removeEventListener("pointermove", move);
        node.removeEventListener("pointerup", up);
        node.removeEventListener("pointercancel", up);
      },
    };
  }

  async function clear(key: string) {
    leaving = key;
    sx = null;
    await new Promise((r) => setTimeout(r, still ? 0 : 140)); // 1065e: was 220
    const before = measure(inner ? inner.querySelectorAll("[data-b5-glide]") : []);
    onclear(key);
    leaving = null;
    await tick();
    glideFrom(before, 220);
  }

  // ---- pull the grabber up to put it away ----
  function pullUp(node: HTMLElement) {
    let y0 = 0;
    let t0 = 0;
    let id: number | null = null;
    const down = (e: PointerEvent) => {
      id = e.pointerId;
      y0 = e.clientY;
      t0 = performance.now();
      pulling = true;
      node.setPointerCapture?.(e.pointerId);
    };
    const move = (e: PointerEvent) => {
      if (e.pointerId === id) pullY = Math.min(0, e.clientY - y0);
    };
    const up = (e: PointerEvent) => {
      if (e.pointerId !== id) return;
      id = null;
      pulling = false;
      if (pullCloses(pullY, performance.now() - t0)) onclose();
      else pullY = 0;
    };
    node.addEventListener("pointerdown", down);
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", up);
    node.addEventListener("pointercancel", up);
    return {
      destroy() {
        node.removeEventListener("pointerdown", down);
        node.removeEventListener("pointermove", move);
        node.removeEventListener("pointerup", up);
        node.removeEventListener("pointercancel", up);
      },
    };
  }

  /** Mark all seen: the unseen edges clear one after another (a ripple down the list). */
  let ripple = $state(false);
  function markAll() {
    ripple = true;
    onmarkall();
    setTimeout(() => (ripple = false), still ? 0 : 900);
  }
</script>

<div class="b5-scrim" onclick={onclose} role="presentation" style:opacity={pullY ? Math.max(0.2, 1 + pullY / 300) : null}></div>
<div
  class="b5-drop"
  class:full
  class:pulling
  class:ripple
  style:--h="{h}px"
  style:transform={pullY ? `translate3d(0, ${pullY}px, 0)` : null}
  in:unroll
  out:unroll={{ out: true }}
  role="dialog"
  aria-label="Notifications"
  data-home-section="handled"
  data-b5-drop
>
  <div class="b5-ground" aria-hidden="true"></div>
  <div class="b5-in" bind:this={inner}>
    <div class="p2-sh-head b5-head">
      <b>Notifications</b>
      <span class="p2-pill3 {unseen ? 'k-need' : 'k-done'}">{unseen ? `${unseen} new` : rows.length ? "all seen" : "nothing new"}</span>
      {#if unseen}<button class="p2-bt" onclick={markAll}>Mark all seen</button>{/if}
      <button class="p2-gi s36 p2-g" onclick={onclose} aria-label="Close"><P2Icon name="x" /></button>
    </div>
    <div class="b5-list" bind:this={list}>
      {#if rows.length > 0}
        {#each days as day, di (day.label + di)}
        <div class="p2-eb b5-eb" data-b5-glide data-b5-day>{day.label} <span class="n k-need">{day.count}</span></div>
        <div class="p2-rc p2-g b5-rows" data-b5-glide>
          {#snippet one(r: DropRow, i: number)}
            <div class="b5-row" class:dealt={!dealt} class:gone={leaving === r.key} style:--i={i} data-b5-glide>
              <span class="b5-under" aria-hidden="true"><P2Icon name="check" /> Clear</span>
              <div class="p2-hrow b5-hrow" class:b5-run={!!r.kids} class:open={!!r.open} class:unseen={r.unseen} class:seen={!r.unseen} class:held={sx?.key === r.key} style:--sx={sx?.key === r.key ? `${sx.dx}px` : null} use:swipe={r.key}>
                <button class="p2-r" disabled={!r.opens && !r.kids} aria-expanded={r.kids ? !!r.open : undefined} onclick={() => (r.kids ? ontogglerun?.(r.key) : onopenrow(r.key))}>
                  <span class="p2-nd" class:done={r.tone === "ok"} class:failed={r.tone === "bad"} class:need={r.unseen && r.tone !== "bad"}>{#if r.tone === "ok"}<P2Icon name="check" />{/if}</span>
                  <!-- Item 1352 (5): the time goes under the title, so the title has the row's width (it was cut at ~16). -->
                  <span class="p2-rb"><b>{r.label}</b><small><span class="b5-when {r.tone === 'bad' ? 'k-failed' : 'k-done'}">{rowTime(r.at, r.when)}</span> · {r.sub}</small></span>
                  {#if r.kids}<span class="p2-ts k-need b5-x" aria-label="{r.kids.length} times">×{r.kids.length}</span>{/if}
                  {#if r.kids}<P2Icon name="chev" cls="p2-chev b5-runchev" />{/if}
                </button>
                {#if r.unseen}<button class="h-hseen" onclick={() => onmarkone(r.key)} aria-label={r.kids ? `Mark all ${r.kids.length} seen — ${r.label}` : `Mark seen — ${r.label}`}><P2Icon name="check" /></button>{/if}
              </div>
              <!-- Blocker 2479: the fold opens on the phone's own fold motion (a 240 ms slide, none with reduced motion). -->
              {#if r.kids && r.open}
                <div class="b5-fold" transition:slide={{ duration: still ? 0 : 240 }} data-b5-fold>
                  {#each r.kids as k, j (k.key)}{@render one(k, j)}{/each}
                </div>
              {/if}
            </div>
          {/snippet}
          {#each day.rows as { row: r, i } (r.key)}{@render one(r, i)}{/each}
        </div>
        {/each}
      {:else}
        <div class="b5-caught" data-b5-glide>
          <span class="p2-nd done b5-big"><P2Icon name="check" /></span>
          <b>{never ? "Nothing handled yet." : "All caught up"}</b>
          {#if !never}<small>nothing new to look at</small>{/if}
        </div>
      {/if}
      {#if older > 0}<p class="p2-empty b5-older" data-b5-glide>{older} older, seen — not shown.</p>{/if}
      {#if pushHosts}
        <div class="b5-pushw" data-b5-glide><PushRow hosts={pushHosts} variant="card" unfolded={pushFirst} /></div>
      {/if}
    </div>
    <span class="p2-grab b5-grab" use:pullUp aria-hidden="true"></span>
  </div>
</div>
