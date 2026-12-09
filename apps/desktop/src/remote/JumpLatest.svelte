<script lang="ts">
  /**
   * Item 1239b (blocker 2613, the Mac's 218 and 304): the jump to the latest
   * message on the phone. It shows when he is reading further up than the
   * page's "near the end" (120 px) and takes him to the end on a tap, where
   * the reply is followed again. While a reply is still coming it speaks: the
   * Mac's three dots throbbing out of step, like a voice.
   *
   * Built from the phone's own Jarvis glass (`.p2-g`, phoneR2.css) — the
   * dock's and the top bar's round controls — with the Mac's ⌄ and dots.
   * `look` is the design round's option (jumpLook.svelte.ts).
   */
  import type { JumpLook } from "./jumpLook.svelte";

  interface Props {
    look: JumpLook;
    shown: boolean;
    speaking: boolean;
    /** Messages and replies that arrived below since he left the end. */
    count: number;
    onjump: () => void;
  }
  let { look, shown, speaking, count, onjump }: Props = $props();
  const label = $derived(speaking ? "Jump to the latest message; the reply is still coming" : count > 0 ? `Jump to the latest message; ${count} new below` : "Jump to the latest message");
</script>

{#if look === "A"}
  <!-- A: the Mac's round ⌄, centred just above the box, in the phone's glass. -->
  <button class="jl jl-a p2-g p2-gi" class:shown class:speaking data-jump-latest="A" aria-label={label} aria-hidden={!shown} tabindex={shown ? 0 : -1} onclick={onjump}>
    <span class="jl-dots" aria-hidden="true"><i><b></b></i><i><b></b></i><i><b></b></i></span>
    <svg class="jl-arrow" viewBox="0 0 20 20" aria-hidden="true"><path d="m5 7.5 5 5 5-5" /></svg>
  </button>
{:else if look === "B"}
  <!-- B: the ⌄ by the thumb (right edge, above the box), with how many arrived below; live while a reply streams. -->
  <button class="jl jl-b p2-g p2-gi" class:shown class:speaking data-jump-latest="B" aria-label={label} aria-hidden={!shown} tabindex={shown ? 0 : -1} onclick={onjump}>
    <svg class="jl-arrow jl-b-arrow" viewBox="0 0 20 20" aria-hidden="true"><path d="m5 7.5 5 5 5-5" /></svg>
    {#if count > 0}<span class="p2-badge" class:b-chats={speaking}>{count > 9 ? "9+" : count}</span>{/if}
  </button>
{/if}

<style>
  .jl {
    position: absolute;
    bottom: calc(100% + 10px);
    z-index: 4;
    opacity: 0;
    pointer-events: none;
    transition:
      opacity 0.16s ease,
      transform 140ms var(--p2-ease),
      border-color 140ms,
      box-shadow 140ms;
  }
  .jl.shown {
    opacity: 1;
    pointer-events: auto;
  }
  .jl-a {
    left: 50%;
    transform: translate(-50%, 6px);
  }
  .jl-a.shown {
    transform: translate(-50%, 0);
  }
  .jl-a.shown:active {
    transform: translate(-50%, 0) scale(0.93);
  }
  .jl-b {
    right: 14px;
    transform: translateY(6px);
  }
  .jl-b.shown {
    transform: none;
  }
  .jl-b.shown:active {
    transform: scale(0.93);
  }
  /* A reply still coming: the live colour's ring breathes round the glass (the drawer's running node, `.p2-nd.live`). */
  .jl-b.speaking {
    border-color: var(--p2-signal);
    box-shadow:
      0 0 0 3px var(--p2-signal-soft),
      0 0 9px var(--p2-signal),
      0 8px 22px rgba(0, 0, 0, 0.32);
    color: var(--p2-signal);
  }
  .jl-b.shown.speaking {
    animation: jl-ring 1.6s ease-in-out infinite;
  }
  @keyframes jl-ring {
    0%,
    100% {
      box-shadow:
        0 0 0 3px var(--p2-signal-soft),
        0 0 9px var(--p2-signal),
        0 8px 22px rgba(0, 0, 0, 0.32);
    }
    50% {
      box-shadow:
        0 0 0 6px transparent,
        0 0 3px var(--p2-signal),
        0 8px 22px rgba(0, 0, 0, 0.32);
    }
  }
  .jl-b .jl-b-arrow {
    opacity: 1;
    transform: none;
  }
  .jl-arrow {
    width: 20px;
    height: 20px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.9;
    stroke-linecap: round;
    stroke-linejoin: round;
    transition:
      opacity 0.2s ease,
      transform 0.2s ease;
  }
  /* The Mac's speaking dots (Transcript.svelte, item 304), the accent's colour. */
  .jl-dots {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 3px;
    color: var(--accent);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.2s ease;
  }
  .jl-dots i {
    display: block;
    transition: transform 0.2s ease;
  }
  .jl-dots b {
    display: block;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: currentColor;
    box-shadow: 0 0 6px currentColor;
  }
  .jl-dots i:nth-child(2) b {
    transform: scale(0.7);
  }
  .jl-a.speaking .jl-dots {
    opacity: 1;
  }
  .jl-a.speaking .jl-arrow {
    opacity: 0;
    transform: translateY(-4px) scale(0.4);
  }
  /* A press gathers the dots into the ⌄, as the Mac's hover does. */
  .jl-a.speaking:active .jl-dots {
    opacity: 0;
  }
  .jl-a.speaking:active .jl-arrow {
    opacity: 1;
    transform: none;
  }
  .shown.speaking .jl-dots b {
    animation: jl-throb 0.84s ease-in-out infinite;
  }
  .shown.speaking .jl-dots i:nth-child(2) b {
    animation-duration: 0.62s;
    animation-delay: -0.31s;
  }
  .shown.speaking .jl-dots i:nth-child(3) b {
    animation-duration: 1.06s;
    animation-delay: -0.7s;
  }
  @keyframes jl-throb {
    0%,
    100% {
      transform: scale(0.55);
      opacity: 0.7;
    }
    50% {
      transform: scale(1.25);
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .shown.speaking .jl-dots b,
    .jl-b.shown.speaking {
      animation: none;
    }
    .jl,
    .jl-arrow,
    .jl-dots,
    .jl-dots i {
      transition: none;
    }
  }
</style>
