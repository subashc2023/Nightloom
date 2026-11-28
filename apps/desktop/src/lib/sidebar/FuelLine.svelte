<script lang="ts">
  /**
   * Item 1034 (option C, his pick, blocker 2373): one 30 × 2 px line at a row's right that replaces the context bar
   * (534) and the cache ring (1022). Length = how full, a tick at the hand-off line, orange past it; colour = the
   * cache — lit amber while warm, dimming as it drains, grey once cold, blue only while the chat runs (the rule:
   * `marks.ts` `fuelLook`). Moves only on a change: its length and colour ease once (0.8 s); never loops; Reduce
   * motion steps. Classic draws it flat.
   */
  import { tip } from "../tip";
  import { chatDot, dotClock, useDotClock } from "../cacheDotState.svelte";
  import { fuelLook, fuelTip } from "./marks";

  let {
    session,
    ctx,
    live = false,
  }: {
    session: string;
    ctx: { used: number; limit: number; mark: number; look: { fill: number; past: boolean } | null } | null;
    live?: boolean;
  } = $props();

  $effect(() => useDotClock());

  const dot = $derived(chatDot(session, dotClock.now));
  const look = $derived(fuelLook(ctx?.look ? ctx.look.fill : null, ctx?.mark ?? 1, dot?.face ?? null, dot?.share ?? 0, live));
  const hint = $derived(
    fuelTip(
      ctx ? ctx.used : null,
      ctx?.look && ctx.limit > 0 && ctx.mark < 1 ? ctx.mark * ctx.limit : null,
      !!ctx?.look?.past,
      dot ? dot.tip.split("\n")[0] : null,
      live,
    ),
  );
</script>

{#if ctx?.look || dot || live}
  <span class="fuel {look.state}" class:lit={look.lit} role="img" aria-label={hint.replace("\n", " — ")} data-fuel={look.state} style:--fuel={look.color} use:tip={hint}
    ><i class="fb" style:width="{look.base}%"></i>{#if look.tick !== null}<i class="fo" style:left="{look.tick}%" style:width="{look.over}%"></i><i class="tick" style:left="{look.tick}%"></i>{/if}</span
  >
{/if}

<style>
  .fuel {
    position: absolute;
    right: 10px;
    top: 14.5px;
    width: 30px;
    height: 2px;
    border-radius: 1px;
    background: color-mix(in srgb, var(--ink2) 12%, transparent);
  }
  /* A bigger target for the hover than the 2 px line. */
  .fuel::before {
    content: "";
    position: absolute;
    inset: -6px -3px;
  }
  .fuel > i {
    position: absolute;
    top: 0;
    bottom: 0;
    border-radius: 1px;
  }
  .fb {
    left: 0;
    background: var(--fuel);
  }
  .fo {
    background: var(--hot);
  }
  .tick {
    top: -2px !important;
    bottom: -2px !important;
    width: 1px;
    background: color-mix(in srgb, var(--ink2) 45%, transparent);
  }
  .fuel.lit .fb {
    box-shadow: 0 0 5px color-mix(in srgb, var(--fuel) 70%, transparent);
  }
  @media (prefers-reduced-motion: no-preference) {
    .fb,
    .fo {
      transition:
        width 0.8s ease,
        background-color 0.8s ease,
        box-shadow 0.8s ease;
    }
  }
  :global(html[data-layout="classic"]) .fuel.lit .fb {
    box-shadow: none;
  }
</style>
