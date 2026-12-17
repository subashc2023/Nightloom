<script lang="ts">
  /**
   * Item 1325: the sign-in terminal drawn just below an Accounts row — the Terminal tab's own xterm
   * (`TerminalShell`) over a loose shell (`signInTerminal.svelte.ts`). It arrives with the question card's
   * lock-on (AskLock: brackets, scanline, decoded header) and folds away when it closes. Its strip says
   * whether the program still runs and offers Open as a tab (the sign-in carries on in the dock) and Close
   * (a sign-in still running asks first: closing it ends it).
   */
  import { onMount, untrack } from "svelte";
  import { slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import AskLock from "../AskLock.svelte";
  import ConfirmDialog from "../ConfirmDialog.svelte";
  import TerminalShell from "../TerminalShell.svelte";
  import { tip } from "../tip";
  import { liveShell, term } from "../terminal.svelte";
  import type { AccountId } from "./accountsPane";
  import { recheck } from "./accounts.svelte";
  import { closeInline, dockInline, signInTerms } from "./inlineSignIn.svelte";

  let { account, shellId, name }: { account: AccountId; shellId: number; name: string } = $props();

  const row = $derived(term.loose.find((s) => s.id === shellId) ?? null);
  const ended = $derived(row?.exit ?? null);
  const status = $derived(
    !ended ? "running" : ended.code !== null ? `ended · exit ${ended.code}` : ended.signal ? `ended · ${ended.signal}` : "ended",
  );
  let asking = $state(false);
  const reduce = typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

  function focusTerm() {
    requestAnimationFrame(() => (liveShell(shellId)?.xterm as { focus?: () => void } | undefined)?.focus?.());
  }

  onMount(focusTerm);

  // A second Sign in gives this terminal the keyboard.
  $effect(() => {
    if (signInTerms.focusTick > 0) untrack(focusTerm);
  });

  // The program ended (signed in, or gave up): read the row now rather than at the next poll — a success
  // closes this terminal through the row's reading; anything else leaves it, with the exit in its strip.
  $effect(() => {
    if (ended) untrack(() => void recheck(account));
  });

  function close() {
    if (ended) void closeInline(account);
    else asking = true;
  }
</script>

<div
  class="sit lk-shell"
  role="region"
  aria-label={`${name} sign-in terminal`}
  data-account={account}
  transition:slide={{ duration: reduce ? 0 : 200, easing: cubicOut }}
>
  <AskLock header=".sit-title" />
  <div class="sit-strip">
    <span class="sit-dot" class:on={!ended}></span>
    <span class="sit-title">{name} sign-in</span>
    <span class="sit-state mono">{status}</span>
    <span class="sit-gap"></span>
    <button class="ns-btn ghost small" use:tip={"Open as a tab\nThe sign-in carries on in the terminal dock"} onclick={() => void dockInline(account)}
      >Open as a tab</button
    >
    <button class="ns-btn ghost small" use:tip={ended ? "Close\nThe terminal goes" : "Close\nAsks first: it ends the sign-in"} onclick={close}
      >Close</button
    >
  </div>
  <div class="sit-body">
    {#if row}<TerminalShell shell={row} visible={true} />{/if}
  </div>
</div>

{#if asking}
  <ConfirmDialog
    title={`End the ${name} sign-in?`}
    lead="It has not finished. Closing the terminal ends it; Open as a tab keeps it going instead."
    confirmLabel="End it"
    busyLabel="Ending…"
    busy={false}
    onconfirm={() => {
      asking = false;
      void closeInline(account);
    }}
    onclose={() => (asking = false)}
  />
{/if}

<style>
  .sit {
    margin: 2px 0 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    overflow: hidden;
    background: var(--term, var(--well));
  }
  .sit-strip {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px 5px 10px;
    border-bottom: 1px solid var(--line);
    background: var(--well);
    font-size: 12px;
  }
  .sit-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--dim);
  }
  .sit-dot.on {
    background: var(--accent);
    box-shadow: 0 0 6px var(--accent);
    animation: sit-breathe 1.8s ease-in-out infinite;
  }
  @keyframes sit-breathe {
    50% {
      opacity: 0.45;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .sit-dot.on {
      animation: none;
    }
  }
  .sit-title {
    font-weight: 500;
    color: var(--ink);
  }
  .sit-state {
    color: var(--dim);
    font-size: 11px;
  }
  .sit-gap {
    flex: 1;
  }
  .sit-body {
    height: 220px;
    display: flex;
    background: var(--term);
  }
  /* The fit leaves under one row spare at the bottom, where xterm's viewport showed its own black: it wears the
     terminal's colour, so the terminal ends flush with its card. */
  .sit-body :global(.xterm-viewport) {
    background-color: var(--term) !important;
  }
</style>
