<script lang="ts">
  import { tip } from "./tip";
  import Icon from "./Icon.svelte";
  import { asideKey, batchLine, runsFor } from "./batchRun";
  import { batches, stopBatch } from "./batchRuns.svelte";

  /**
   * A chat's batches (nightshift item 1278b): each run its tool or its
   * shell started is one live line under the conversation — the
   * still-running line's look (`StillRunningLine.svelte`, item 593's stop
   * icon under Jarvis, the word under Classic), no style of its own:
   * "Batch running 40 / 120 rows · $0.03 / $1.00", Stop while it runs; it
   * turns done, stopped or failed when the run ends and stays half an hour.
   * `aside` null is the chat's own; an aside shows only the runs it started.
   */
  let { chat, aside = null }: { chat: string | null; aside?: string | null } = $props();

  const rows = $derived(runsFor(batches.runs, chat, aside, batches.now));
  let stopping = $state<Record<string, boolean>>({});

  async function stop(id: string): Promise<void> {
    if (stopping[id] || !chat) return;
    stopping[id] = true;
    try {
      await stopBatch(id, chat, aside === null ? null : asideKey(aside));
    } catch {
      stopping[id] = false;
    }
  }
</script>

{#each rows as r (r.id)}
  {@const v = batchLine(r)}
  <div class="still {v.state}" role="status" data-batch={r.id} use:tip={v.tip}>
    {#if v.state === "running" && !stopping[r.id]}
      <button
        class="ns-icon-btn stop-ico"
        aria-label="Stop this batch"
        use:tip={"Stop this batch — no more rows are sent; rows in flight finish, answers so far are kept"}
        onclick={() => void stop(r.id)}><Icon name="stop" size={11} /></button
      >
    {/if}
    <span class="dot" aria-hidden="true"></span>
    <span class="words">
      <span class="head">{stopping[r.id] && v.state === "running" ? "Batch stopping" : v.head}</span>
      {v.figures}
    </span>
    {#if v.state === "running" && !stopping[r.id]}
      <button
        class="ns-btn ghost small stop"
        use:tip={"Stop this batch; rows in flight finish, answers so far are kept"}
        onclick={() => void stop(r.id)}>Stop</button
      >
    {/if}
  </div>
{/each}

<style>
  /* The still-running line's own rules (StillRunningLine.svelte), so the
     two read as one kind of line. */
  .still {
    display: flex;
    align-items: baseline;
    gap: 8px;
    font-family: var(--sans);
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--dim);
  }
  .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--dim);
    transform: translateY(-1px);
  }
  .still.running .dot {
    background: var(--accent);
    animation: still-pulse 1.4s ease-in-out infinite;
  }
  .still.done .dot {
    background: var(--ok, #6c6);
  }
  @keyframes still-pulse {
    50% {
      opacity: 0.35;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .still.running .dot {
      animation: none;
    }
  }
  .words {
    flex: 1;
    min-width: 0;
  }
  .head {
    color: var(--ink2, var(--ink));
    font-weight: 600;
  }
  .stop {
    flex: none;
    align-self: center;
  }
  .stop-ico {
    width: 20px;
    height: 20px;
    align-self: flex-start;
    margin: -0.5px -2px -0.5px -4px;
  }
  .stop-ico:hover,
  .stop-ico:focus-visible {
    color: var(--accent);
  }
  :global(:where([data-layout="classic"])) .stop-ico,
  :global(:where(:root:not([data-layout="classic"]))) .stop {
    display: none;
  }
</style>
