<script lang="ts">
  /**
   * The bell's Toasts tab (nightshift item 1075): every toast, macOS banner, phone toast and push, newest first,
   * read back from the toast log — so one that went before he could read or screenshot it is here. A click on a
   * row copies its words. "Errors" keeps only what went wrong (the log's errors file); the choice is kept.
   */
  import * as api from "./api";
  import { tip } from "./tip";
  import { toastHistory as mine } from "./state/toasts.svelte";
  import { clockWords, loadToastFilter, saveToastFilter, toastRows, type ToastFilter } from "./toastHistory";

  let past = $state<api.ToastLogEntry[] | null>(null);
  let readAt = $state(0);
  let loading = $state(false);
  let filter = $state<ToastFilter>(loadToastFilter());
  let copied = $state<string | null>(null);

  async function load(): Promise<void> {
    loading = true;
    const at = Date.now();
    try {
      past = await api.toastHistory(300);
      readAt = at;
    } catch {
      past = null;
    } finally {
      loading = false;
    }
  }
  $effect(() => {
    void load();
  });

  const rows = $derived(toastRows(past, readAt, mine, filter));
  const errors = $derived(toastRows(past, readAt, mine, "errors").length);

  function setFilter(f: ToastFilter): void {
    filter = f;
    saveToastFilter(f);
  }

  async function copy(key: string, text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      copied = key;
      setTimeout(() => {
        if (copied === key) copied = null;
      }, 1400);
    } catch {
      /* no clipboard: nothing to say */
    }
  }
</script>

<div class="th-head">
  <span class="th-filter" role="group" aria-label="Which toasts">
    <button class="ns-btn ghost small" class:on={filter === "all"} aria-pressed={filter === "all"} onclick={() => setFilter("all")}>All</button>
    <button class="ns-btn ghost small" class:on={filter === "errors"} aria-pressed={filter === "errors"} onclick={() => setFilter("errors")}
      >Errors<span class="th-n">{errors}</span></button
    >
  </span>
  <span class="th-spacer"></span>
  <button class="ns-btn ghost small" use:tip={"Read the log again"} disabled={loading} onclick={() => void load()}>Refresh</button>
</div>

<div class="th-body" role="tabpanel">
  {#if rows.length === 0}
    <p class="th-empty">{loading ? "Reading the log…" : filter === "errors" ? "No errors logged." : "No toasts logged yet."}</p>
  {/if}
  {#each rows as r (r.key)}
    <button class="th-row" class:err={r.kind === "error"} use:tip={"Copy these words"} onclick={() => void copy(r.key, r.title ? `${r.title}: ${r.text}` : r.text)}>
      <span class="th-dot" aria-label={r.kind === "error" ? "error" : "notice"}></span>
      <span class="th-when">{clockWords(r.at)}</span>
      <span class="th-main">
        {#if r.title}<span class="th-title">{r.title}</span>{/if}
        <span class="th-text">{r.text}</span>
        {#if r.where}<span class="th-where">{r.where}</span>{/if}
      </span>
      <span class="th-copied" class:show={copied === r.key} aria-live="polite">{copied === r.key ? "Copied" : ""}</span>
    </button>
  {/each}
</div>

<div class="th-foot">
  <span class="th-last">Kept in Nightloom's logs folder: toasts-errors.jsonl and toasts-info.jsonl</span>
</div>

<style>
  /* The panel's head, body and foot (NotificationCentre's are scoped to it), the same measures. */
  .th-head,
  .th-foot {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    flex: none;
  }
  .th-head {
    border-bottom: 1px solid var(--line2);
  }
  .th-foot {
    border-top: 1px solid var(--line2);
  }
  .th-spacer {
    flex: 1;
  }
  .th-body {
    overflow-y: auto;
    min-height: 0;
    padding: 4px 12px 8px;
  }
  .th-empty {
    color: var(--dim);
    margin: 12px 0;
  }
  .th-last {
    color: var(--dim);
    font-size: 11.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .th-last {
    font-family: var(--mono);
    font-size: 10.5px;
  }
  .th-filter {
    display: inline-flex;
    gap: 4px;
  }
  .th-filter .on {
    color: var(--ink);
    background: var(--raised);
  }
  .th-n {
    margin-left: 6px;
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--dim);
  }
  .th-row {
    display: grid;
    grid-template-columns: 8px 6.6rem minmax(0, 1fr) 3.5rem;
    gap: 10px;
    align-items: start;
    width: 100%;
    padding: 7px 6px;
    border: 0;
    border-top: 1px solid var(--line2);
    background: transparent;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition: background 120ms;
  }
  .th-row:hover {
    background: color-mix(in srgb, var(--raised) 70%, transparent);
  }
  .th-row:active {
    background: var(--raised);
  }
  .th-row:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .th-dot {
    width: 6px;
    height: 6px;
    margin-top: 6px;
    border-radius: 50%;
    background: var(--dim);
  }
  .th-row.err .th-dot {
    background: var(--warn, var(--accent));
  }
  .th-when {
    color: var(--dim);
    font-size: 11.5px;
    white-space: nowrap;
    padding-top: 1px;
  }
  .th-main {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .th-title {
    font-weight: 600;
  }
  .th-text {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    line-height: 1.4;
  }
  .th-where {
    color: var(--dim);
    font-size: 11px;
  }
  .th-copied {
    color: var(--accent-ink, var(--accent));
    font-size: 11px;
    text-align: right;
    opacity: 0;
    transition: opacity 160ms;
  }
  .th-copied.show {
    opacity: 1;
  }
  /* Jarvis: mono clock and source, the error's amber lead like Needs you's waiting row. */
  :global(:where(:root:not([data-layout="classic"]))) .th-when,
  :global(:where(:root:not([data-layout="classic"]))) .th-where,
  :global(:where(:root:not([data-layout="classic"]))) .th-copied {
    font-family: var(--mono);
    font-size: 10.5px;
    letter-spacing: 0.04em;
  }
  :global(:where(:root:not([data-layout="classic"]))) .th-where {
    text-transform: uppercase;
    letter-spacing: 0.1em;
  }
  :global(:where(:root:not([data-layout="classic"]))) .th-row.err {
    box-shadow: inset 2px 0 0 color-mix(in srgb, var(--accent) 55%, transparent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .th-row.err .th-dot {
    background: var(--accent);
    box-shadow: var(--glow-accent, none);
  }
  :global(:where(:root:not([data-layout="classic"]))) .th-filter .on {
    color: var(--accent-ink);
    border-color: color-mix(in srgb, var(--accent) 50%, var(--line2));
  }
  @media (prefers-reduced-motion: no-preference) {
    :global(:where(:root:not([data-layout="classic"]))) .th-row {
      animation: th-in 0.4s cubic-bezier(0.3, 0.6, 0.3, 1) both;
    }
  }
  @keyframes th-in {
    0% {
      clip-path: inset(0 0 100% 0);
    }
    100% {
      clip-path: inset(0 0 0 0);
    }
  }
</style>
