<script lang="ts">
  /**
   * Item 1292: what the chat's next message will tell it changed beside it —
   * its own asides' changes (item 775) and other chats' of the same project —
   * each with its × ("sh be easy to jus like not share one specific change
   * tho"), "Don't share these" (item 1335: this message only — the chat-wide
   * switch lives in the chat's right-click menu), and, when that switch is
   * off, a line saying so with a one-click turn-on.
   * Item 1339: grouped per source chat, each named by what it is called now
   * (a deleted one says so) with how many files and when — "BlueDot · 3
   * files · 2h ago" — unfolding to its files; the chip says why they wait
   * ("8 changes from 2 other chats since this chat's last message"); a
   * group's × leaves that chat's changes out of this message.
   * Folded to one line by default; the fold (and each group's) is kept per chat.
   */
  import { chatHasSent, dropPendingChange, hearsOthers, pendingRows, setHearsOthers, type PendingRow } from "./asideNotes.svelte";
  import { keptGet, keptSet } from "./keptFolds.svelte";
  import { chipWords, groupMeta, groupRows, type PendingGroup } from "./pendingGroups";
  import { exactTime } from "./time";
  import { tip } from "./tip";

  let {
    chat,
    project,
    aside = null,
  }: {
    chat: string;
    project: string | null;
    /** An aside thread's box: what its next question carries (other chats' changes only). */
    aside?: { uid: string; since: number } | null;
  } = $props();

  const rows = $derived(pendingRows(chat, project, aside));
  const groups = $derived(groupRows(rows));
  const foldKey = $derived(`${aside ? `aside:${aside.uid}` : chat}|pendingchanges`);
  const open = $derived(keptGet(foldKey, false));
  const on = $derived(hearsOthers(chat));
  /** Item 1335: the chat-wide switch is off — shown (even with no rows) so he can see and undo it. */
  const offLine = $derived(!!project && !on);
  const words = $derived(chipWords(groups, { aside: !!aside, firstMessage: !aside && !chatHasSent(chat) }));

  /** "2h ago" moves on while the strip is up. */
  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(t);
  });

  /** A group unfolds to its files; one group alone starts unfolded. */
  const groupOpen = (g: PendingGroup): boolean => keptGet(`${foldKey}|${g.key}`, groups.length === 1);
  const flip = (g: PendingGroup): void => keptSet(`${foldKey}|${g.key}`, !groupOpen(g), groups.length === 1);

  function drop(list: readonly PendingRow[]): void {
    for (const r of [...list]) dropPendingChange(r.recipient, r.kind, r.id, r.path);
  }
</script>

{#if offLine}
  <div class="pc-offline" data-pending-off>
    Other chats' changes are off for this chat ·
    <button
      class="pc-on"
      use:tip={"Share other chats' changes with this chat again\nOr use its right-click menu"}
      onclick={() => setHearsOthers(chat, true)}>Turn on</button
    >
  </div>
{/if}
{#if rows.length > 0}
  <div class="pending-changes" data-pending-changes data-corner-avoid>
    <button
      class="pc-chip"
      aria-expanded={open}
      onclick={() => keptSet(foldKey, !open, false)}
      use:tip={open
        ? "Fold the list away"
        : `Files changed beside this chat since it last heard\nYour next ${aside ? "question" : "message"} tells it, so it re-reads them`}
    >
      <span class="pc-mark mono">NL</span><span class="pc-words">{words}</span><span class="pc-caret">{open ? "▴" : "▾"}</span>
    </button>
    {#if open}
      <div class="pc-card" data-pending-list>
        {#each groups as g (g.key)}
          {@const gOpen = groupOpen(g)}
          <div class="pc-group" data-pending-group={g.label}>
            <div class="pc-head">
              <button
                class="pc-name"
                aria-expanded={gOpen}
                onclick={() => flip(g)}
                use:tip={g.at !== null ? `${gOpen ? "Hide" : "Show"} its files\nLast change ${exactTime(g.at)}` : `${gOpen ? "Hide" : "Show"} its files`}
              >
                <span class="pc-caret">{gOpen ? "▾" : "▸"}</span>
                <span class="pc-chat">{g.label}</span>
                <span class="pc-meta">· {groupMeta(g, now)}</span>
              </button>
              <button
                class="pc-x"
                data-pending-drop-group
                aria-label={`Don't tell this chat about ${g.label}'s changes`}
                use:tip={"Leave these changes out of the next message\nOther chats still hear them"}
                onclick={() => drop(g.rows)}>×</button
              >
            </div>
            {#if gOpen}
              <ul class="pc-files">
                {#each g.rows as r (`${r.kind}|${r.recipient}|${r.id}|${r.path}`)}
                  <li>
                    <span class="pc-file mono">{r.path}</span>
                    <button
                      class="pc-x"
                      aria-label={`Don't tell this chat about ${r.path}`}
                      use:tip={"Leave this change out of the next message\nOther chats still hear it"}
                      onclick={() => dropPendingChange(r.recipient, r.kind, r.id, r.path)}>×</button
                    >
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {/each}
        <div class="pc-foot">
          <button
            class="pc-off"
            data-pending-drop-all
            use:tip={"Leave these changes out of the next message\nLater changes are still shared"}
            onclick={() => drop(rows)}>Don't share these</button
          >
        </div>
      </div>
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
    max-width: 100%;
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
  .pc-words {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pc-off {
    padding-left: 0.5rem;
  }
  .pc-chip:hover,
  .pc-off:hover {
    color: var(--ink);
    border-color: var(--accent-soft);
  }
  .pc-chip:active,
  .pc-off:active,
  .pc-x:active,
  .pc-name:active {
    transform: scale(0.97);
  }
  .pc-mark {
    flex: none;
    padding: 0 0.3rem;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-ink);
    font-size: 0.62rem;
    letter-spacing: 0.04em;
  }
  .pc-caret {
    flex: none;
    font-size: 0.6rem;
  }
  .pc-card {
    margin-top: 0.35rem;
    padding: 0.25rem;
    border: 1px solid var(--line2);
    border-radius: 8px;
    background: var(--well);
    transform-origin: top left;
    animation: pc-in 140ms ease-out;
  }
  @keyframes pc-in {
    from {
      opacity: 0;
      transform: translateY(-3px) scale(0.99);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .pc-card {
      animation: none;
    }
  }
  .pc-group + .pc-group {
    border-top: 1px solid var(--line2);
  }
  .pc-head {
    display: flex;
    align-items: center;
    gap: 0.25rem;
  }
  .pc-name {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 0.35rem;
    padding: 0.22rem 0.35rem;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition:
      background 120ms ease,
      transform 80ms ease;
  }
  .pc-name:hover {
    background: var(--paper);
  }
  .pc-name .pc-caret {
    color: var(--dim);
    width: 0.7rem;
  }
  .pc-chat {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .pc-meta {
    flex: none;
    color: var(--dim);
  }
  .pc-files {
    margin: 0 0 0.2rem;
    padding: 0 0 0 1.4rem;
    list-style: none;
    line-height: 1.45;
    color: var(--ink2);
  }
  .pc-files li {
    display: flex;
    align-items: baseline;
    gap: 0.4rem;
  }
  .pc-file {
    flex: 1;
    min-width: 0;
    font-size: 0.7rem;
    overflow-wrap: anywhere;
  }
  .pc-x {
    flex: none;
    border: 0;
    border-radius: 4px;
    background: none;
    color: var(--dim);
    font: inherit;
    cursor: pointer;
    padding: 0 0.35rem;
    transition:
      color 120ms ease,
      background 120ms ease,
      transform 80ms ease;
  }
  .pc-x:hover {
    color: var(--ink);
    background: var(--paper);
  }
  .pc-foot {
    display: flex;
    justify-content: flex-end;
    padding: 0.25rem 0.1rem 0.05rem;
    border-top: 1px solid var(--line2);
  }
  .pc-offline {
    margin: 0 0 0.35rem;
    font-size: 0.72rem;
    color: var(--dim);
  }
  .pc-on {
    border: 0;
    background: none;
    padding: 0;
    font: inherit;
    color: var(--accent-ink);
    text-decoration: underline;
    cursor: pointer;
  }
</style>
