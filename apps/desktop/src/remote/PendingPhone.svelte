<script lang="ts">
  /**
   * Item 1292 on the phone: what the chat's next message (or the aside's next
   * question) tells it changed beside it — the Mac window's rows — each with
   * its × to leave it out. Hidden when the host has none to show (the Mac app
   * closed: the rows live in its window) or nothing is pending. Folded to one
   * line; the fold is kept per chat for the page's life.
   */
  import type { Client, PendingChangeRow } from "./client";

  let {
    client,
    chat,
    project,
    aside = null,
    tick = 0,
  }: {
    client: Client | null;
    chat: string | null;
    project: string | null;
    aside?: "next" | null;
    /** Changes when a reply or send may have moved the list: it is read again. */
    tick?: number;
  } = $props();

  let rows = $state<PendingChangeRow[]>([]);
  let folds = $state<Record<string, boolean>>({});
  const key = $derived(`${chat ?? ""}|${aside ?? "chat"}`);
  const open = $derived(folds[key] === true);

  async function read(c: Client | null, id: string | null, p: string | null, a: "next" | null): Promise<void> {
    if (!c || !id) {
      rows = [];
      return;
    }
    try {
      const got = await c.pendingChanges(id, p, a);
      if (id === chat) rows = Array.isArray(got.rows) ? got.rows : [];
    } catch {
      rows = [];
    }
  }

  $effect(() => {
    void tick;
    void read(client, chat, project, aside);
  });

  async function drop(r: PendingChangeRow): Promise<void> {
    if (!client || !chat) return;
    rows = rows.filter((x) => x !== r);
    try {
      await client.dropChange(chat, r);
    } catch {
      void read(client, chat, project, aside);
    }
  }
</script>

{#if rows.length > 0}
  <div class="pp" data-pending-phone>
    <button class="pp-chip" aria-expanded={open} onclick={() => (folds = { ...folds, [key]: !open })}>
      <span class="pp-mark">NL</span>{aside ? "next question" : "next message"} tells of {rows.length}
      {rows.length === 1 ? "change" : "changes"}<span class="pp-caret">{open ? "▴" : "▾"}</span>
    </button>
    {#if open}
      <ul class="pp-list">
        {#each rows as r (`${r.kind}|${r.recipient}|${r.id}|${r.path}`)}
          <li>
            <span class="pp-from">{r.from}</span>
            <span class="pp-file">{r.path}</span>
            <button class="pp-x" aria-label={`Don't tell this chat about ${r.path}`} onclick={() => void drop(r)}>×</button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
{/if}

<style>
  .pp {
    margin: 0 0 6px;
    font-size: 12px;
  }
  .pp-chip {
    all: unset;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px 4px 4px;
    min-height: 28px;
    box-sizing: border-box;
    border-radius: 999px;
    background: var(--paper);
    color: var(--dim);
    cursor: pointer;
    transition: transform 80ms ease;
  }
  .pp-chip:active,
  .pp-x:active {
    transform: scale(0.96);
  }
  .pp-mark {
    padding: 0 5px;
    border-radius: 999px;
    background: var(--accent);
    color: var(--paper);
    font-size: 10px;
    letter-spacing: 0.04em;
  }
  .pp-caret {
    font-size: 10px;
  }
  .pp-list {
    margin: 6px 0 0;
    padding: 0;
    list-style: none;
  }
  .pp-list li {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 36px;
  }
  .pp-from {
    color: var(--dim);
    max-width: 40%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pp-file {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    font-family: ui-monospace, monospace;
    font-size: 11px;
  }
  .pp-x {
    all: unset;
    min-width: 36px;
    min-height: 36px;
    display: grid;
    place-items: center;
    border-radius: 10px;
    color: var(--dim);
    cursor: pointer;
  }
  .pp-x:active {
    background: var(--paper);
  }
</style>
