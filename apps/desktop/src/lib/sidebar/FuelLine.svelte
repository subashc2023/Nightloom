<script lang="ts">
  /**
   * Item 1034 (option C, his pick, blocker 2373): one 30 × 2 px line at a row's right that replaces the context bar
   * (534) and the cache ring (1022). Length = how full, a tick at the hand-off line, orange past it; colour = the
   * cache — lit amber while warm, dimming as it drains, grey once cold, blue only while the chat runs (the rule:
   * `marks.ts` `fuelLook`). Moves only on a change: its length and colour ease once (0.8 s); never loops; Reduce
   * motion steps. Classic draws it flat.
   *
   * Item 1034b: the same line everywhere a chat shows. `ctx` undefined reads the chat's own reading (the tab strip,
   * the keep-warm list); the sidebar rows pass theirs. `thread` is an aside's row or tab (the cache is the aside's,
   * item 786's rule); an aside has no context reading, so `cacheOnly` draws the stub in the cache colour and the
   * hover says only the cache. `inline` is the tab's and the list's form: 16 × 2 px in the text flow, not at a row's
   * right edge.
   */
  import { tip } from "../tip";
  import { asideDot, chatDot, dotClock, useDotClock } from "../cacheDotState.svelte";
  import { contextOf } from "../chatContext.svelte";
  import { ctxLook } from "../chatList";
  import { mark as handoffMark } from "../handoff.svelte";
  import { fuelLook, fuelTip } from "./marks";

  type Ctx = { used: number; limit: number; mark: number; look: { fill: number; past: boolean } | null };
  let {
    session,
    ctx: given = undefined,
    live = false,
    thread = undefined,
    inline = false,
  }: {
    session: string;
    ctx?: Ctx | null;
    live?: boolean;
    thread?: number | null;
    inline?: boolean;
  } = $props();
  const cacheOnly = $derived(thread !== undefined);
  const ctx = $derived.by((): Ctx | null => {
    if (cacheOnly) return null;
    if (given !== undefined) return given;
    const r = contextOf(session);
    if (!r) return null;
    const mark = handoffMark(session, r.limit || null);
    return { used: r.used, limit: r.limit, mark, look: ctxLook(r.used, r.limit, mark) };
  });

  $effect(() => useDotClock());

  const dot = $derived(cacheOnly ? asideDot(session, thread, dotClock.now) : chatDot(session, dotClock.now));
  const look = $derived(fuelLook(ctx?.look ? ctx.look.fill : null, ctx?.mark ?? 1, dot?.face ?? null, dot?.share ?? 0, live));
  const hint = $derived(
    cacheOnly
      ? live
        ? "Asking · cache in use"
        : dot
          ? dot.tip.split("\n")[0]
          : "No cache yet"
      : fuelTip(
      ctx ? ctx.used : null,
      ctx?.look && ctx.limit > 0 && ctx.mark < 1 ? ctx.mark * ctx.limit : null,
      !!ctx?.look?.past,
      dot ? dot.tip.split("\n")[0] : null,
      live,
    ),
  );
</script>

{#if ctx?.look || dot || live}
  <span class="fuel {look.state}" class:inline class:lit={look.lit} role="img" aria-label={hint.replace("\n", " — ")} data-fuel={look.state} style:--fuel={look.color} use:tip={hint}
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
  /* The tab's and the list's form: in the text flow, before the name. */
  .fuel.inline {
    position: relative;
    display: inline-block;
    right: auto;
    top: auto;
    width: 16px;
    margin: 0 6px 3px 0;
    vertical-align: middle;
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
