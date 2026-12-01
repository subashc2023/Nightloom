<script lang="ts">
  /**
   * Item 1051 (option Y, his pick, blocker 2400): the row's context as cells on its second line, in place of the
   * "304k" number and the fuel line (1034). One cell per 50k up to the hand-off line (six to 300k), a wall at the
   * line, two past it; lit cells take the cache colour (`fuelLook`: amber warm, grey cold, blue running), the two
   * before the wall orange, past it red. The rule: `handoffLinks.ts` `cellsLook`. Jarvis only.
   */
  import { tip } from "../tip";
  import { chatDot, dotClock, useDotClock } from "../cacheDotState.svelte";
  import { fuelLook } from "./marks";
  import { cellsLook, cellsTip } from "./handoffLinks";

  type Ctx = { used: number; limit: number; mark: number; look: { fill: number; past: boolean } | null };
  let { session, ctx, live = false }: { session: string; ctx: Ctx | null; live?: boolean } = $props();

  $effect(() => useDotClock());

  const dot = $derived(chatDot(session, dotClock.now));
  // The fuel line's colour rule, but a cold chat's lit cells stay clearly lit (his "hard to see", 1051): the grey is
  // the ink's, not the fuel line's 42 % wash, so lit and unlit cells part at a glance.
  const fuel = $derived(fuelLook(null, 1, dot?.face ?? null, dot?.share ?? 0, live));
  const color = $derived(fuel.state === "cold" ? "color-mix(in srgb, var(--ink2) 72%, transparent)" : fuel.color);
  const markTokens = $derived(ctx && ctx.limit > 0 && ctx.mark > 0 && ctx.mark < 1 ? ctx.mark * ctx.limit : null);
  const look = $derived(ctx && ctx.limit > 0 ? cellsLook(ctx.used, markTokens, ctx.limit) : null);
  const hint = $derived(
    ctx && look ? cellsTip(ctx.used, markTokens, look.size, live ? "Running · cache in use" : dot ? dot.tip.split("\n")[0] : "No cache yet") : "",
  );
</script>

{#if ctx && look}
  <span class="cells" role="img" aria-label={hint.replace("\n", " — ")} data-cells={look.cells.filter((c) => c !== "off").length} style:--cell={color} use:tip={hint}
    >{#each look.cells as c, i (i)}{#if look.wall === i}<i class="wall" class:past={look.cells[i] === "past"}></i>{/if}<i class="cell {c}"></i>{/each}</span
  >
{/if}

<style>
  .cells {
    position: relative;
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 2px;
    height: 12px;
  }
  /* A bigger target for the hover than the cells. */
  .cells::before {
    content: "";
    position: absolute;
    inset: -3px -3px;
  }
  .cell {
    width: 3px;
    height: 8px;
    border-radius: 1px;
    background: color-mix(in srgb, var(--ink2) 14%, transparent);
  }
  .cell.on {
    background: var(--cell);
  }
  .cell.near {
    background: color-mix(in srgb, var(--hot) 55%, var(--accent));
  }
  .cell.past {
    background: var(--hot);
    box-shadow: 0 0 4px color-mix(in srgb, var(--hot) 70%, transparent);
  }
  /* The hand-off line: a bright wall the cells must not cross; red once they have. */
  .wall {
    width: 1.5px;
    height: 12px;
    border-radius: 1px;
    background: var(--ink);
    opacity: 0.85;
  }
  .wall.past {
    background: var(--hot);
    opacity: 1;
  }
  @media (prefers-reduced-motion: no-preference) {
    .cell {
      transition: background-color 0.8s ease;
    }
  }
</style>
