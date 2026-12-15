<script lang="ts">
  import { batchLine, type BatchRun } from "../lib/batchRun";

  /**
   * A chat's batches on the phone (nightshift item 1278b): the Mac's line
   * (`BatchRunLine.svelte`) in the phone's words — a dot, the head, rows
   * done / total and the money spent / the ceiling — with Stop while it
   * runs. The rows come from the chat's host (`GET /api/batches`).
   */
  let { runs, onstop }: { runs: BatchRun[]; onstop: (id: string) => Promise<void> } = $props();
  let stopping = $state<Record<string, boolean>>({});

  async function stop(id: string): Promise<void> {
    if (stopping[id]) return;
    stopping[id] = true;
    try {
      await onstop(id);
    } catch {
      stopping[id] = false;
    }
  }
</script>

{#each runs as r (r.id)}
  {@const v = batchLine(r)}
  <div class="batch {v.state}" role="status" data-batch={r.id} title={v.tip}>
    <span class="dot" aria-hidden="true"></span>
    <span class="words"><b>{stopping[r.id] && v.state === "running" ? "Batch stopping" : v.head}</b> {v.figures}</span>
    {#if v.state === "running" && !stopping[r.id]}
      <button class="btn quiet small" data-act="batch-stop" onclick={() => void stop(r.id)}>Stop</button>
    {/if}
  </div>
{/each}

<style>
  .batch {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 6px 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--dim);
  }
  .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--dim);
  }
  .batch.running .dot {
    background: var(--accent);
    animation: batch-pulse 1.4s ease-in-out infinite;
  }
  .batch.done .dot {
    background: var(--ok, #6c6);
  }
  @keyframes batch-pulse {
    50% {
      opacity: 0.35;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .batch.running .dot {
      animation: none;
    }
  }
  .words {
    flex: 1;
    min-width: 0;
  }
  b {
    color: var(--ink);
    font-weight: 600;
  }
</style>
