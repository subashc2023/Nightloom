<script lang="ts">
  // "Left it?" in the window's corner (nightshift item 771, his pick C on blocker 2362: "opens for a couple
  // seconds each day in the bottom right corner of the screen"). Once a day, the first of today's "left behind"
  // chats arrives with the question card's lock-on (AskLock: brackets close in, the scanline, the corners
  // breathe; Classic gets its calm rise), stays `CARD_OPEN_MS`, then tucks itself away with no click. Hovering
  // keeps it open; leaving gives it `CARD_LINGER_MS` more. It never opens while a reply streams in the chat in
  // front of him, while a toast or notice holds the corner, nor with the window in the background — it waits for the next quiet moment that day — and
  // a reply starting there while it is open tucks it away at once. The same answers as Home's block, which
  // keeps the chat until tomorrow.
  //
  // Item 1237 (his "saw it for legit like 2s and it was gone. thats not good. also those should especilaly beo nes
  // that the cache is still being saved … i should be able to turn off the cache being saved from the popup"): a
  // second kind comes first — a chat Nightloom is keeping warm that he left `WARM_AWAY_MS` ago (`warmLeft.ts`). It
  // has no timer: it stays until he answers or the cache goes cold, and it offers Stop keeping warm (Settings'
  // Stop, `stopKeeper`). The daily card's time went 4 s → 8 s. Neither is tucked away by a toast any more: once
  // open, the toasts stack above it (`leftCorner.height`). Each opening is written to the toast log, so a card
  // gone too soon can be found in the bell's Toasts tab.
  import { onDestroy, onMount } from "svelte";
  import { fly } from "svelte/transition";
  import AskLock from "./AskLock.svelte";
  import { tip } from "./tip";
  import { reducedMotion } from "./sendMotion";
  import { app, liveChats } from "./state.svelte";
  import { logToast } from "./state/toasts.svelte";
  import { CARD_DELAY_MS, CARD_LINGER_MS, CARD_OPEN_MS, chatName, whyLine, type Row } from "./leftBehind";
  import {
    answerWarm,
    cardDue,
    chatById,
    leftAt,
    leftCorner,
    markCardShown,
    openLeft,
    refreshLeftBehind,
    rowsNow,
    settleLeft,
    skipNow,
    snoozeLeft,
    warmAsked,
  } from "./leftBehind.svelte";
  import { keepWarm, loadAllKeepWarm, openKeeper, stopKeeper } from "./keepWarm.svelte";
  import { clockTime, keeperName } from "./keepWarm";
  import { warmPick, warmStands, warmWhy } from "./warmLeft";
  import { portal, anchorBelow } from "./portal";
  import { watchSpot, type Placement } from "./cardSpot";

  type Shown = { kind: "daily"; row: Row } | { kind: "warm"; chat: string };
  let shown = $state<Shown | null>(null);
  let hovered = false;
  let closeTimer: ReturnType<typeof setTimeout> | undefined;
  let tryTimer: ReturnType<typeof setTimeout> | undefined;
  let tickTimer: ReturnType<typeof setInterval> | undefined;
  let lastRead = 0;
  let lastWarmRead = 0;
  let now = $state(Date.now());
  let height = $state(0);

  const readingLive = $derived(liveChats().some((c) => c.onScreen));
  /** The toasts and waiting notices share this corner: a card waits for it to be empty before it opens. */
  const cornerBusy = $derived(app.toasts.length > 0 || app.pendingApprovals.length > 0 || Object.keys(app.background).length > 0);
  const quiet = () => !readingLive && !cornerBusy && typeof document !== "undefined" && !document.hidden && document.hasFocus();

  function warmName(chat: string): string {
    const c = chatById(chat);
    if (c) return chatName(c);
    const s = app.sessions.find((x) => x.id === chat);
    const t = (s?.title ?? "").trim();
    if (t) return t;
    // Item 1243: a chat outside the open project — the warm list's own title
    // (item 1234's keep_warm_list), with its project, never a bare "A chat".
    const home = keepWarm.homes[chat];
    const name = keeperName(null, home);
    return home?.title && home.project_name ? `${name} · ${home.project_name}` : name;
  }

  /** Try to open a card: a kept-warm chat first, else today's daily one; else try again in 30 s. */
  async function attempt(): Promise<void> {
    clearTimeout(tryTimer);
    now = Date.now();
    if (!shown && quiet()) {
      if (Date.now() - lastWarmRead > 600_000) {
        lastWarmRead = Date.now();
        await loadAllKeepWarm();
        if (!lastRead) {
          lastRead = Date.now();
          await refreshLeftBehind();
        }
      }
      const w = !shown && quiet() ? warmPick(keepWarm.byChat, Date.now(), skipNow(), leftAt, warmAsked) : null;
      if (w) {
        shown = { kind: "warm", chat: w.chat };
        clearTimeout(closeTimer);
        logToast(`Left it? (kept warm) — ${warmName(w.chat)}`);
      } else if (!shown && cardDue() && quiet()) {
        if (Date.now() - lastRead > 600_000) {
          lastRead = Date.now();
          await refreshLeftBehind();
        }
        const first = rowsNow().find((r) => !r.done) ?? null;
        if (first && !shown && cardDue() && quiet()) {
          shown = { kind: "daily", row: first };
          markCardShown();
          arm(CARD_OPEN_MS);
          logToast(`Left it? — ${chatName(first.chat)}`);
        }
      }
    }
    tryTimer = setTimeout(() => void attempt(), 30_000);
  }
  function arm(ms: number): void {
    clearTimeout(closeTimer);
    // The kept-warm card never goes on a timer (item 1237).
    if (shown?.kind === "warm") return;
    closeTimer = setTimeout(() => {
      if (!hovered && shown?.kind !== "warm") shown = null;
    }, ms);
  }
  function enter(): void {
    hovered = true;
    clearTimeout(closeTimer);
  }
  function leave(): void {
    hovered = false;
    if (shown) arm(CARD_LINGER_MS);
  }
  function done(fn: () => void): void {
    fn();
    shown = null;
  }
  // The daily card: a reply starting in the chat in front tucks it away at once. A toast no longer does — they
  // stack above it. The kept-warm card goes when its cache goes cold, or the chat is in front or running.
  $effect(() => {
    const s = shown;
    if (!s) return;
    if (s.kind === "daily" && readingLive) shown = null;
    else if (s.kind === "warm" && !warmStands(keepWarm.byChat[s.chat], now, skipNow())) shown = null;
  });
  // merge9 review: a card that goes under the pointer (a button, cold, opened) fires no pointerleave; the next
  // card must still close on its timer.
  $effect(() => {
    if (!shown) hovered = false;
  });
  // While a kept-warm card is open, the clock moves (its cold moment, its line's figures).
  $effect(() => {
    clearInterval(tickTimer);
    if (shown?.kind === "warm") tickTimer = setInterval(() => (now = Date.now()), 15_000);
  });
  $effect(() => {
    // Item 1340b: only a card in its place holds room the toasts stack above; a chip holds none.
    leftCorner.height = shown && placement?.kind === "card" ? height : 0;
  });
  onMount(() => {
    tryTimer = setTimeout(() => void attempt(), CARD_DELAY_MS);
  });
  onDestroy(() => {
    clearTimeout(closeTimer);
    clearTimeout(tryTimer);
    clearInterval(tickTimer);
    leftCorner.height = 0;
  });
  const out = () => (reducedMotion() ? { duration: 0 } : { x: 24, duration: 220, opacity: 0 });
  let stopping = $state(false);
  async function stopWarm(chat: string): Promise<void> {
    stopping = true;
    answerWarm(chat);
    await stopKeeper(chat);
    stopping = false;
    shown = null;
  }

  // Item 1340b (blocker 2762): one fixed place — the chat column's bottom-right, above its composer — or, when
  // anything is there, a chip in the tab strip beside the Needs-you pill that opens the same card (`cardSpot.ts`).
  const CARD_W = 300;
  let placement = $state<Placement | null>(null);
  let chipOpen = $state(false);
  let chipEl = $state<HTMLElement | null>(null);
  $effect(() => {
    if (!shown) {
      placement = null;
      chipOpen = false;
      return;
    }
    return watchSpot(
      () => ({ w: Math.min(CARD_W, window.innerWidth - 32), h: height || 132 }),
      (p) => (placement = p),
    );
  });
  /** Svelte action: the chip goes into the tab strip's slot beside the Needs-you pill (the window's top-right when
   *  no strip is drawn). */
  function intoSlot(node: HTMLElement): { destroy(): void } {
    const slot = document.querySelector<HTMLElement>("[data-left-chip-slot]");
    if (slot) slot.appendChild(node);
    else {
      node.classList.add("lc-chip-loose");
      document.body.appendChild(node);
    }
    return { destroy: () => node.parentNode?.removeChild(node) };
  }
  const popAt = $derived.by(() => {
    if (!chipOpen || !chipEl) return null;
    return anchorBelow(chipEl.getBoundingClientRect(), Math.min(CARD_W, window.innerWidth - 32), window.innerWidth);
  });
  const chipWord = $derived(shown?.kind === "warm" ? "Kept warm" : "Left it?");
</script>

{#snippet cardBody()}
{#if shown?.kind === "warm"}
    {@const chat = shown.chat}
    {@const st = keepWarm.byChat[chat]}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div class="lc hud-m lk-shell" role="group" aria-label="Left it? Kept warm" data-left-card data-left-warm bind:clientHeight={height} onpointerenter={enter} onpointerleave={leave} onfocusin={enter} onfocusout={leave} out:fly={out()}>
      <AskLock header=".lc-head" />
      <div class="hud-head lc-head">Left it? · kept warm</div>
      <p class="lc-name">{warmName(chat)}</p>
      {#if st}<p class="lc-why">{warmWhy(st, now, clockTime)}</p>{/if}
      <div class="lc-acts">
        <button class="ns-btn accent" use:tip={"Open it while its cache is warm\nThe next send reads it back cheaply"} onclick={() => done(() => { answerWarm(chat); void openKeeper(chat); })}>Open</button>
        <button class="ns-btn" disabled={stopping} use:tip={"Stop the pings now, as Settings' Stop does\nThe next send or reply starts them again"} onclick={() => void stopWarm(chat)}>Stop keeping warm</button>
        <button class="ns-btn ghost" use:tip={"Keep it warm; not asked again until you have been back in it"} onclick={() => done(() => answerWarm(chat))}>Not now</button>
      </div>
    </div>
  {:else if shown?.kind === "daily"}
    {@const r = shown.row}
    {@const name = chatName(r.chat)}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div class="lc hud-m lk-shell" role="group" aria-label="Left it?" data-left-card bind:clientHeight={height} onpointerenter={enter} onpointerleave={leave} onfocusin={enter} onfocusout={leave} out:fly={out()}>
      <AskLock header=".lc-head" />
      <div class="hud-head lc-head">Left it?</div>
      <p class="lc-name" use:tip={r.chat.project ? `In ${r.chat.project.name}` : "Not in a project"}>{name}</p>
      <p class="lc-why">{whyLine(r)} · {r.days} day{r.days === 1 ? "" : "s"}</p>
      <div class="lc-acts">
        <button class="ns-btn accent" use:tip={r.level === "high" ? "Open it at the reply" : "Open it where you stopped reading"} onclick={() => done(() => void openLeft(r))}>{r.level === "high" ? "Open" : "Open where I stopped"}</button>
        <button class="ns-btn" use:tip={"Move it to Settled in the sidebar\nWrite in it and it comes back"} onclick={() => done(() => settleLeft(r.chat.id, name))}>Left it</button>
        <button class="ns-btn ghost" use:tip={"Not asked about again for 7 days"} onclick={() => done(() => snoozeLeft(r.chat.id))}>Not now</button>
      </div>
    </div>
  {/if}
{/snippet}

{#if shown}
  {#if placement?.kind === "chip"}
    <button
      class="lc-chip"
      class:open={chipOpen}
      use:intoSlot
      bind:this={chipEl}
      data-left-chip
      aria-expanded={chipOpen}
      use:tip={shown.kind === "warm" ? "A chat you left is being kept warm\nClick for Open, Stop keeping warm, Not now" : "A chat you left\nClick for Open, Left it, Not now"}
      onclick={() => (chipOpen = !chipOpen)}><span class="lc-chip-dot" aria-hidden="true"></span>{chipWord}</button
    >
    {#if chipOpen && popAt}
      <div class="lc-pop" use:portal style:left="{popAt.left}px" style:top="{popAt.top}px" data-left-pop>{@render cardBody()}</div>
    {/if}
  {:else}
    <!-- Measured unseen until its place is known; then fixed there. -->
    <div
      class="lc-place"
      use:portal
      data-left-place
      class:measuring={!placement}
      style:left={placement?.kind === "card" ? `${placement.spot.left}px` : null}
      style:top={placement?.kind === "card" ? `${placement.spot.top}px` : null}
    >
      {@render cardBody()}
    </div>
  {/if}
{/if}

<style>
  /* Item 1340b: fixed in its one place (`cardSpot.ts`), over the page's panes, under dialogs. */
  .lc-place {
    position: fixed;
    z-index: 30;
    pointer-events: none;
  }
  .lc-place.measuring {
    left: 0;
    top: 0;
    visibility: hidden;
  }
  .lc-pop {
    position: fixed;
    z-index: 60;
  }
  .lc-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 22px;
    padding: 0 8px;
    margin-left: 6px;
    border: 1px solid var(--border, var(--line2));
    border-radius: 999px;
    background: var(--panel, var(--raised));
    color: var(--text, var(--ink));
    font: 500 11px var(--mono, ui-monospace, monospace);
    cursor: pointer;
    transition: background 0.15s ease, border-color 0.15s ease, transform 0.12s ease;
  }
  .lc-chip:hover,
  .lc-chip.open {
    border-color: color-mix(in srgb, var(--accent) 60%, var(--line2, var(--border)));
    background: color-mix(in srgb, var(--accent) 10%, var(--panel, var(--raised)));
  }
  .lc-chip:active {
    transform: scale(0.96);
  }
  .lc-chip-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }
  :global(.lc-chip-loose) {
    position: fixed;
    top: 8px;
    right: 12px;
    z-index: 60;
  }
  /* Classic: the toasts' own panel. Jarvis: the shared HUD card (hudMenu.css `.hud-m`) over this. */
  .lc {
    pointer-events: auto;
    width: min(300px, calc(100vw - 2rem));
    padding: 10px 12px;
    border: 1px solid var(--border, var(--line2));
    border-radius: 8px;
    background: var(--panel, var(--raised));
    color: var(--text, var(--ink));
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
  }
  .lc-head {
    font: 500 10px var(--mono, ui-monospace, monospace);
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--ink2, var(--dim));
  }
  .lc-name {
    margin: 6px 0 0;
    font-size: 13.5px;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .lc-why {
    margin: 1px 0 0;
    font-size: 12px;
    color: var(--ink2, var(--dim));
  }
  .lc-acts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 8px;
  }
  /* Jarvis's card Open: the HUD menu's terminal-glass accent (as the mock copied it). */
  :global(:root:not([data-layout="classic"])) .lc .ns-btn.accent {
    background: var(--term);
    border: 1px solid color-mix(in srgb, var(--accent) 70%, var(--line2));
    color: var(--accent-ink);
    box-shadow: inset 0 0 10px color-mix(in srgb, var(--accent) 14%, transparent), var(--glow-main, none);
  }
</style>
