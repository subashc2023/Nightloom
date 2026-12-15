<script lang="ts">
  /**
   * Item 1292: what the chat's next message will tell it changed beside it —
   * its own asides' changes (item 775) and other chats' of the same project —
   * one row per file, each with its × ("sh be easy to jus like not share one
   * specific change tho"), and the chat's switch for other chats' changes.
   * Folded to one line by default; the fold is kept per chat.
   */
  import { dropPendingChange, hearsOthers, pendingForChat, setHearsOthers } from "./asideNotes.svelte";
  import { questionHead } from "./asideNotes";
  import { sourceWords } from "./sharedChanges";
  import { keptGet, keptSet } from "./keptFolds.svelte";
  import { tip } from "./tip";

  let { chat, project }: { chat: string; project: string | null } = $props();

  type Row = { kind: "own" | "shared"; id: string; from: string; path: string };
  const rows = $derived.by((): Row[] => {
    const p = pendingForChat(chat, project);
    const out: Row[] = [];
    for (const n of p.own) for (const c of n.changes) out.push({ kind: "own", id: n.id, from: `aside "${questionHead(n.question)}"`, path: c.path });
    for (const o of p.others) for (const c of o.changes) out.push({ kind: "shared", id: o.note.id, from: sourceWords(o.note), path: c.path });
    return out;
  });
  const open = $derived(keptGet(`${chat}|pendingchanges`, false));
  const on = $derived(hearsOthers(chat));
</script>

{#if rows.length > 0}
  <div class="pending-changes" data-pending-changes>
    <button
      class="pc-chip"
      aria-expanded={open}
      onclick={() => keptSet(`${chat}|pendingchanges`, !open, false)}
      use:tip={open ? "Fold the list away" : "What your next message tells this chat changed beside it\nDrop any one with its ×"}
    >
      <span class="pc-mark mono">NL</span>next message tells of {rows.length}
      {rows.length === 1 ? "change" : "changes"}<span class="pc-caret">{open ? "▴" : "▾"}</span>
    </button>
    {#if open}
      <ul class="pc-list">
        {#each rows as r (`${r.kind}|${r.id}|${r.path}`)}
          <li>
            <span class="pc-from">{r.from}</span>
            <span class="pc-file mono">{r.path}</span>
            <button
              class="pc-x"
              aria-label={`Don't tell this chat about ${r.path}`}
              use:tip={"Leave this change out of the next message\nOther chats still hear it"}
              onclick={() => dropPendingChange(chat, r.kind, r.id, r.path)}>×</button
            >
          </li>
        {/each}
      </ul>
      {#if project && on}
        <button
          class="pc-off"
          use:tip={"This chat stops hearing other chats' file changes\nTurn back on from the chat's right-click menu"}
          onclick={() => setHearsOthers(chat, false)}>Don't share other chats' changes with this chat</button
        >
      {/if}
    {/if}
  </div>
{/if}

<style>
  .pending-changes {
    margin: 0 0 0.35rem;
    font-size: 0.72rem;
  }
  .pc-chip,
  .pc-off {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.12rem 0.5rem 0.12rem 0.25rem;
    border: 1px solid var(--line2);
    border-radius: 999px;
    background: var(--well);
    color: var(--dim);
    font: inherit;
    font-size: 0.72rem;
    line-height: 1.4;
    cursor: pointer;
    transition:
      color 120ms ease,
      border-color 120ms ease,
      transform 80ms ease;
  }
  .pc-off {
    margin-top: 0.3rem;
    padding-left: 0.5rem;
  }
  .pc-chip:hover,
  .pc-off:hover {
    color: var(--ink);
    border-color: var(--accent-soft);
  }
  .pc-chip:active,
  .pc-off:active,
  .pc-x:active {
    transform: scale(0.97);
  }
  .pc-mark {
    padding: 0 0.3rem;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-ink);
    font-size: 0.62rem;
    letter-spacing: 0.04em;
  }
  .pc-caret {
    font-size: 0.6rem;
  }
  .pc-list {
    margin: 0.35rem 0 0;
    padding: 0;
    list-style: none;
    line-height: 1.45;
    color: var(--ink2);
  }
  .pc-list li {
    display: flex;
    align-items: baseline;
    gap: 0.4rem;
  }
  .pc-from {
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 45%;
  }
  .pc-file {
    flex: 1;
    min-width: 0;
    font-size: 0.7rem;
    overflow-wrap: anywhere;
  }
  .pc-x {
    border: 0;
    border-radius: 4px;
    background: none;
    color: var(--dim);
    font: inherit;
    cursor: pointer;
    padding: 0 0.3rem;
    transition:
      color 120ms ease,
      background 120ms ease;
  }
  .pc-x:hover {
    color: var(--ink);
    background: var(--well);
  }
</style>
