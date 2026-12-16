<script lang="ts">
  /**
   * Item 1321: his proposed sheet edits as his sent message shows them — a compact change card (cell, old → new, per
   * edit) in place of the message's text, which the model reads as written (`sheetEdits.ts`). Drawn wherever his
   * message is (`UserWords`): the Mac's bubble in both looks, main chat and asides, and the phone's. What the model
   * did with each cell ("applied" or "revised: …") is in its reply, as the message asks.
   */
  import Icon from "./Icon.svelte";
  import type { ParsedProposal } from "./sheetEdits";

  let { p }: { p: ParsedProposal } = $props();
  const one = $derived(new Set(p.cells.map((c) => c.tab)).size === 1);
  const blank = (v: string) => (v === "" ? "empty" : v);
</script>

<div class="sp" role="group" aria-label="Proposed edits to {p.file.name}" data-sheet-proposal data-corner-avoid>
  <div class="sp-head">
    <span class="sp-mark"><Icon name="sheet" size={11} /></span>
    <span class="sp-k">Proposed edits</span>
    <span class="sp-name">{p.file.name}</span>
    <span class="sp-n">{p.cells.length} cell{p.cells.length === 1 ? "" : "s"}</span>
  </div>
  <ul class="sp-list">
    {#each p.cells as c, i (i)}
      <li>
        <b>{one ? "" : `${c.tab}!`}{c.cell}</b>
        {#if c.head}<span class="sp-h">{c.head}</span>{/if}
        <span class="sp-old">{blank(c.old)}</span><span class="sp-arr" aria-hidden="true">→</span><span class="sp-new">{blank(c.new)}</span>
        {#if c.now !== undefined}<span class="sp-stale">read {blank(c.now)} when sent</span>{/if}
      </li>
    {/each}
  </ul>
  <div class="sp-foot">The model applies these, or a safer change where one would break something, and says which.</div>
</div>

<style>
  .sp {
    display: flex;
    flex-direction: column;
    gap: 5px;
    margin: 0.2rem 0;
    padding: 7px 10px 8px;
    white-space: normal;
    border: 1px solid var(--line2, var(--line, var(--border, #3a3f47)));
    border-left: 2px solid var(--accent, #e0a040);
    border-radius: 0 6px 6px 0;
    background: linear-gradient(90deg, color-mix(in srgb, var(--accent, #e0a040) 8%, transparent), transparent 70%);
    animation: sp-in 0.4s cubic-bezier(0.2, 0.9, 0.3, 1);
    max-width: 100%;
    min-width: 0;
  }
  .sp-head {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    font-size: 12px;
  }
  .sp-mark {
    color: var(--accent, #e0a040);
    display: inline-grid;
  }
  .sp-k {
    font: 600 10.5px var(--mono, ui-monospace, monospace);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--accent, #e0a040);
  }
  .sp-name {
    font: 500 12px var(--mono, ui-monospace, monospace);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .sp-n {
    margin-left: auto;
    color: var(--dim, #8a8f98);
    font-size: 11px;
    white-space: nowrap;
  }
  .sp-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    font: 12px var(--mono, ui-monospace, monospace);
  }
  .sp-list li {
    display: flex;
    align-items: baseline;
    gap: 6px;
    flex-wrap: wrap;
    min-width: 0;
  }
  .sp-list b {
    font-weight: 600;
    color: var(--accent, #e0a040);
  }
  .sp-h,
  .sp-arr,
  .sp-foot {
    color: var(--dim, #8a8f98);
  }
  .sp-h {
    font-size: 11px;
  }
  .sp-old {
    color: var(--dim, #8a8f98);
    text-decoration: line-through;
    overflow-wrap: anywhere;
  }
  .sp-new {
    overflow-wrap: anywhere;
  }
  .sp-stale {
    font-size: 11px;
    color: var(--danger, var(--accent, #e0a040));
  }
  .sp-foot {
    font-size: 11px;
  }
  @keyframes sp-in {
    0% {
      opacity: 0;
      transform: scale(0.97);
      box-shadow: 0 0 0 0 color-mix(in srgb, var(--accent, #e0a040) 50%, transparent);
    }
    60% {
      opacity: 1;
      transform: scale(1.005);
    }
    100% {
      transform: none;
      box-shadow: 0 0 0 8px transparent;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .sp {
      animation: none;
    }
  }
</style>
