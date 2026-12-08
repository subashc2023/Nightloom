<script lang="ts">
  // Item 1153: after a rewind, the files of his that nothing could put back
  // (no snapshot, and the turn's own calls cannot undo them). Nightloom's own
  // bookkeeping never reaches this card. One plain sentence, short names
  // (full path on hover), nothing ticked to start with: Keep is the safe
  // default, and Move to trash appears only once something is ticked. Built
  // like the permission card (item 1073): an accent rail, a band with a
  // mono caps tag, rising in.
  import { app, keepRewound, setAsideRewound, untrashRewound } from "./state.svelte";
  import { leftSentence, shortName } from "./rewoundFiles";
  import { tip } from "./tip";

  /** Item 1192d: the aside whose rewind this card is for (its uid) — null: the chat's own. */
  let { aside = null }: { aside?: string | null } = $props();
  let ticks = $state<Record<string, boolean>>({});
  $effect(() => {
    void app.rewoundWrites;
    ticks = {};
  });
  const rw = $derived(
    app.rewoundWrites && app.rewoundWrites.session === app.activeSessionId && (app.rewoundWrites.aside ?? null) === aside ? app.rewoundWrites : null,
  );
  const chosen = $derived((rw?.files ?? []).filter((f) => ticks[f.path]).map((f) => f.path));
  const label = (n: number) => (n === 1 ? "1 file" : `${n} files`);
</script>

{#if rw}
  <div class="rf-card" role="group" aria-label="files the rewind could not put back" data-rewound-card>
    <div class="rf-head">
      <span class="rf-kick">Files</span>
      <span class="rf-title">{rw.done === null ? "Not rewound" : "Done"}</span>
    </div>
    {#if rw.done === null}
      <p class="rf-text" data-rewound-sentence>{leftSentence(rw.files.length)}</p>
      <div class="rf-files">
        {#each rw.files as f (f.path)}
          {@const s = shortName(f.path)}
          <label class="rf-file" use:tip={f.path}>
            <input type="checkbox" checked={ticks[f.path] ?? false} onchange={(e) => (ticks[f.path] = (e.currentTarget as HTMLInputElement).checked)} />
            <span class="rf-name">{s.name}</span>
            {#if s.folder}<span class="rf-folder">{s.folder}</span>{/if}
          </label>
        {/each}
      </div>
      <div class="rf-actions">
        <button class="ns-btn small" data-rewound-keep onclick={keepRewound}>Keep {rw.files.length === 1 ? "it" : "them"}</button>
        {#if chosen.length > 0}
          <button
            class="ns-btn accent small"
            data-rewound-trash
            use:tip={"Moved to Nightloom's trash, kept 30 days, then deleted"}
            onclick={() => void setAsideRewound(chosen)}>Move {label(chosen.length)} to trash</button
          >
        {/if}
      </div>
    {:else}
      <p class="rf-text" use:tip={rw.folder ?? ""}>{rw.done}</p>
      <div class="rf-actions">
        {#if rw.back?.length}
          <button class="ns-btn small" onclick={() => void untrashRewound()}>Undo</button>
        {/if}
        <button class="ns-btn ghost small" onclick={keepRewound}>Done</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .rf-card {
    position: relative;
    margin: 10px 0;
    border: 1px solid var(--line2);
    border-left: 3px solid var(--accent);
    border-radius: var(--r2, 8px);
    background: var(--sheet);
    box-shadow: 0 8px 22px rgba(0, 0, 0, 0.28);
    padding: 0 14px 12px 13px;
    display: flex;
    flex-direction: column;
    gap: 9px;
  }
  /* Jarvis corner brackets, as the question card's. */
  .rf-card::before,
  .rf-card::after {
    content: "";
    position: absolute;
    width: 9px;
    height: 9px;
    border-color: color-mix(in srgb, var(--accent) 70%, transparent);
    border-style: solid;
    pointer-events: none;
  }
  .rf-card::before {
    top: -1px;
    right: -1px;
    border-width: 1px 1px 0 0;
    border-top-right-radius: var(--r2, 8px);
  }
  .rf-card::after {
    bottom: -1px;
    right: -1px;
    border-width: 0 1px 1px 0;
    border-bottom-right-radius: var(--r2, 8px);
  }
  .rf-head {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 -14px 0 -13px;
    padding: 7px 10px 7px 13px;
    background: color-mix(in srgb, var(--accent) 7%, var(--sheet));
    border-bottom: 1px solid var(--line);
    border-top-right-radius: calc(var(--r2, 8px) - 1px);
    font-size: 13.5px;
    font-weight: 500;
  }
  .rf-kick {
    padding: 2px 7px;
    border: 1px solid color-mix(in srgb, var(--accent) 40%, var(--line2));
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent-ink);
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    line-height: 1.4;
  }
  .rf-text {
    margin: 0;
    font-size: calc(var(--transcript-size, 16px) - 2px);
    line-height: 1.45;
    color: var(--ink);
  }
  .rf-files {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .rf-file {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 4px 6px;
    border-radius: 5px;
    cursor: pointer;
    min-width: 0;
    transition: background 120ms ease;
  }
  .rf-file:hover {
    background: color-mix(in srgb, var(--accent) 8%, transparent);
  }
  .rf-file input {
    accent-color: var(--accent);
    align-self: center;
  }
  .rf-name {
    font-family: var(--mono);
    font-size: 12.5px;
    color: var(--ink);
    white-space: nowrap;
  }
  .rf-folder {
    font-size: 12px;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  .rf-actions {
    display: flex;
    gap: 6px;
    padding-top: 9px;
    border-top: 1px solid var(--line);
  }
  .rf-actions :global(.ns-btn) {
    transition:
      background 120ms ease,
      transform 80ms ease;
  }
  .rf-actions :global(.ns-btn:active) {
    transform: scale(0.97);
  }
  @media (prefers-reduced-motion: no-preference) {
    .rf-card {
      animation: rf-in 220ms cubic-bezier(0.2, 0.8, 0.2, 1) both;
    }
  }
  @keyframes rf-in {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
</style>
