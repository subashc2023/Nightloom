<script lang="ts">
  /**
   * The dividers of one continuous chat (nightshift item 763, H3), in both transcripts: a date line
   * between two messages whose local days differ ("Tuesday, November 17"), and a hand-off line where the
   * chat handed off in place ("Handed off in place · 212k → fresh · 4:12 AM"), its brief folded under it —
   * the fold kept under the chat and the event, so it survives leaving and coming back.
   */
  import { tip } from "./tip";
  import { keptOpen } from "./keptFolds.svelte";
  import { carriedLabel, dividerWords, handOffTip, lastCarried, type Divider } from "./home";
  import { undoOffered, undoTip } from "./autoCompact";
  import { viewOf } from "./fullHistory.svelte";
  import CompactSummary from "./CompactSummary.svelte";

  let {
    dividers,
    foldKey,
    classic = false,
    liveCompact = null,
    undoBusy = false,
    undoEarlier = false,
    onundo,
    codex = false,
    chat = null,
  }: {
    dividers: readonly Divider[];
    /** Where a hand-off's fold is kept, by its log index; null keeps nothing. */
    foldKey: (index: number) => string | null;
    classic?: boolean;
    /** Item 1063: the log index of the live compaction — its divider carries Undo. */
    liveCompact?: number | null;
    /** A reply is running in this chat: Undo waits. */
    undoBusy?: boolean;
    /** Vet row 17 i: the live compaction is a second one, so Undo goes to the earlier compaction. */
    undoEarlier?: boolean;
    /** Undo the live compaction (the rail's "Continue from the full chat instead"). */
    onundo?: () => void;
    /** Item 1121: the chat is on ChatGPT — a compaction's divider says Codex keeps its summary. */
    codex?: boolean;
    /** Item 1173: the chat these dividers are in — in its Model's view the live compaction's Summary stands under
     *  its divider, and an earlier compaction's divider is not drawn (nothing before the live one is). */
    chat?: string | null;
  } = $props();
  const model = $derived(liveCompact != null && viewOf(chat) === "model");
</script>

{#each dividers as d (d.kind === "date" ? `d:${d.day}` : `h:${d.index}`)}
  {#if d.kind === "date"}
    <div class="day-rule" class:classic role="separator" aria-label={d.label}>
      <span class="day-line"></span>
      <span class="day-label">{d.label}</span>
      <span class="day-line"></span>
    </div>
  {:else if model && d.index < (liveCompact ?? 0)}
    <!-- Item 1173: Model's view — an earlier compaction is part of what the Summary replaced. -->
  {:else}
    {@const entry = lastCarried(d.brief)}
    {@const words = dividerWords(d, codex)}
    <details class="hand-off" class:classic data-hand-off={d.index} use:keptOpen={{ key: foldKey(d.index) }}>
      <summary use:tip={handOffTip(d)}>
        <span class="ho-row">
          <span class="ho-line"></span>
          <span class="ho-label">{words.line}</span>
          <span class="ho-chev" aria-hidden="true">▾</span>
          {#if onundo && undoOffered(d, liveCompact)}
            <!-- Item 1063: Undo on the row, never toggling the fold (the click stops at the button). -->
            <button
              class="ho-undo"
              type="button"
              data-undo-compact
              disabled={undoBusy}
              use:tip={undoTip(undoBusy, undoEarlier)}
              onclick={(e) => {
                e.preventDefault();
                e.stopPropagation();
                onundo?.();
              }}>Undo</button
            >
          {/if}
          <span class="ho-line"></span>
        </span>
        {#if entry}
          <!-- Items 789 + 791: the run log's newest entry — the slice above, in its own words — folded or not. -->
          <span class="ho-entry" data-run-entry><span class="ho-entry-head">{carriedLabel(entry)}</span>{entry.body}</span>
        {/if}
      </summary>
      <div class="ho-brief">
        <div class="ho-head">{words.head}</div>{words.body}
      </div>
    </details>
    {#if model && d.index === liveCompact}
      <!-- Item 1173 (blocker 2476, B3): what the model started from, on Home's Steps rail. -->
      <CompactSummary brief={codex || !d.brief ? words.body : d.brief} at={d.at} {chat} undo={onundo && undoOffered(d, liveCompact) ? onundo : null} {undoBusy} undoTipText={undoTip(undoBusy, undoEarlier)} />
    {/if}
  {/if}
{/each}

<style>
  .day-rule,
  .ho-row {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .day-rule {
    margin: 18px 0 10px;
  }
  .day-line,
  .ho-line {
    flex: 1;
    min-width: 16px;
    height: 1px;
    background: var(--line2);
  }
  .day-label {
    text-align: center;
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .classic .day-label {
    font-family: var(--sans);
    font-size: 12px;
    letter-spacing: 0;
    text-transform: none;
    color: var(--ink2);
  }
  .hand-off {
    margin: 16px 0 12px;
  }
  .hand-off summary {
    list-style: none;
    cursor: pointer;
    display: block;
  }
  .hand-off summary::-webkit-details-marker {
    display: none;
  }
  .ho-line {
    background: color-mix(in srgb, var(--accent-ink) 45%, transparent);
  }
  .ho-label {
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--accent-ink);
    text-align: center;
    min-width: 0;
    max-width: calc(100% - 64px);
  }
  .classic .ho-label {
    font-family: var(--sans);
    font-size: 12.5px;
  }
  .ho-chev {
    color: var(--accent-ink);
    font-size: 10px;
    margin-left: -6px;
    transition: transform 0.12s;
    transform: rotate(-90deg);
  }
  .hand-off[open] .ho-chev {
    transform: none;
  }
  .ho-undo {
    flex: none;
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.04em;
    color: var(--accent-ink);
    background: transparent;
    border: 1px solid color-mix(in srgb, var(--accent-ink) 45%, transparent);
    border-radius: 6px;
    padding: 2px 9px;
    cursor: pointer;
    transition:
      background 0.12s,
      border-color 0.12s,
      transform 0.08s;
  }
  .ho-undo:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent-ink) 14%, transparent);
    border-color: var(--accent-ink);
  }
  .ho-undo:active:not(:disabled) {
    background: color-mix(in srgb, var(--accent-ink) 24%, transparent);
    transform: scale(0.96);
  }
  .ho-undo:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .classic .ho-undo {
    font-family: var(--sans);
    font-size: 12px;
    letter-spacing: 0;
    color: var(--ink2);
    border-color: var(--line2);
  }
  .classic .ho-undo:hover:not(:disabled) {
    background: var(--line2);
    border-color: var(--line2);
  }
  .hand-off summary:hover .ho-label {
    text-decoration: underline;
  }
  .ho-brief {
    margin: 10px 0 0;
    padding: 10px 14px;
    border: 1px dashed var(--line2);
    border-radius: 8px;
    font-size: 13px;
    line-height: 1.5;
    color: var(--ink2);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 22rem;
    overflow-y: auto;
  }
  .ho-entry {
    margin: 8px 0 0;
    padding: 0 12px;
    border-left: 2px solid color-mix(in srgb, var(--accent-ink) 45%, transparent);
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--ink2);
    white-space: pre-wrap;
    word-break: break-word;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
  }
  .hand-off[open] .ho-entry {
    -webkit-line-clamp: unset;
    line-clamp: unset;
  }
  .ho-entry-head {
    font-family: var(--mono);
    font-size: 10.5px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--dim);
    margin-right: 8px;
  }
  .classic .ho-entry-head {
    font-family: var(--sans);
    font-size: 12px;
    letter-spacing: 0;
    text-transform: none;
  }
  .ho-head {
    font-family: var(--mono);
    font-size: 10.5px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--dim);
    margin-bottom: 6px;
  }
</style>
