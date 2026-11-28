<script lang="ts">
  /**
   * Item 1034 (option C) + blocker 2372: the amber dot before a chat's name, only while a reply is unread. It
   * arrives with one ping when it turns on under his eyes (never when a list is drawn, never looping); nothing
   * moves under Reduce motion. Draws nothing while off, so the row's name stays the snippet's first text.
   */
  import { tip } from "../tip";

  let { on, hint }: { on: boolean; hint: string } = $props();

  let prev: boolean | null = null;
  let pinging = $state(false);
  $effect(() => {
    const now = on;
    if (prev === false && now) {
      pinging = true;
      const t = setTimeout(() => (pinging = false), 700);
      prev = now;
      return () => clearTimeout(t);
    }
    prev = now;
  });
</script>

{#if on}<span class="unread-dot" class:pinging role="img" aria-label="unread reply" data-unread use:tip={hint}></span>{/if}

<style>
  .unread-dot {
    position: relative;
    display: inline-block;
    flex: none;
    width: 6px;
    height: 6px;
    margin: 0 7px 1px 0;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: var(--glow-accent);
    vertical-align: middle;
  }
  .unread-dot::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: 50%;
    border: 1px solid var(--accent);
    opacity: 0;
    pointer-events: none;
  }
  @media (prefers-reduced-motion: no-preference) {
    .unread-dot.pinging::after {
      animation: unread-ping 0.7s ease-out 1;
    }
  }
  @keyframes unread-ping {
    0% {
      opacity: 0.9;
      transform: scale(1);
    }
    100% {
      opacity: 0;
      transform: scale(2.4);
    }
  }
  /* Classic: the same dot, flat. */
  :global(html[data-layout="classic"]) .unread-dot {
    box-shadow: none;
  }
</style>
