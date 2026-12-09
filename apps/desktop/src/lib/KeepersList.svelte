<script lang="ts">
  import FuelLine from "./sidebar/FuelLine.svelte"; // Item 1034b: the chat row's fuel line
  import UnreadDot from "./sidebar/UnreadDot.svelte";
  import { chatUnread } from "./sidebar/unread.svelte";
  /*
   * Item 913 (his ask, 2026-11-23: a screen "to look at all of the open … cache
   * things that are … saving my cache so that i can easily … extend or stop any
   * of them from that screen directly"). Settings → Claude Code → Keeping caches
   * warm → Chats kept warm now: every chat whose cache the pings keep warm right
   * now (the backend's whole list, `keep_warm_list`, then its `keep-warm` events),
   * soonest to go cold first; Extend holds it longer (the ♨ switch's hold menu,
   * 12 h then 24 h), Stop ends the run now (the chat's switch stays as set).
   */
  import { onMount } from "svelte";
  import { app } from "./state.svelte";
  import { holdKeepWarm, keepWarm, loadAllKeepWarm, openKeeper, sleepAll, stopKeeper } from "./keepWarm.svelte";
  import { keeperLine, keeperName, keeperRows, nextHold } from "./keepWarm";
  import { tip } from "./tip";

  /*
   * Item 1234: `opens` (the sidebar's menu) makes each row's name a button that opens the chat, in its own
   * project; `onopen` runs after (the menu closes). Settings' list keeps plain names.
   */
  let { opens = false, onopen }: { opens?: boolean; onopen?: () => void } = $props();

  let now = $state(Date.now());
  let busy = $state<string | null>(null);
  let note = $state<string | null>(null);
  // Item 1234: a chat outside the open project reads its title from the backend's list
  // (`keepWarm.homes`); one that started keeping since the list was read asks for it once.
  const asked = new Set<string>();

  onMount(() => {
    void loadAllKeepWarm();
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });

  const rows = $derived(keeperRows(keepWarm.byChat, now));

  $effect(() => {
    const missing = rows.filter((s) => !titleOf(s.chat) && !(s.chat in keepWarm.homes) && !asked.has(s.chat));
    if (missing.length === 0) return;
    for (const s of missing) asked.add(s.chat);
    void loadAllKeepWarm();
  });

  function titleOf(chat: string): string | null {
    return app.sessions.find((s) => s.id === chat)?.title ?? null;
  }
  const nameOf = (chat: string): string => keeperName(titleOf(chat), keepWarm.homes[chat]);

  async function open(chat: string): Promise<void> {
    onopen?.();
    await openKeeper(chat);
  }

  async function extend(chat: string, hours: number): Promise<void> {
    busy = chat;
    note = await holdKeepWarm(chat, hours);
    busy = null;
  }
  let sleeping = $state(false);
  async function sleep(): Promise<void> {
    sleeping = true;
    await sleepAll();
    sleeping = false;
  }
  async function stop(chat: string): Promise<void> {
    busy = chat;
    note = null;
    await stopKeeper(chat);
    busy = null;
  }
</script>

<div class="keepers" aria-label="Chats kept warm now">
  {#if !opens}
    <!-- Item 1240: Sleep from Settings — every keeper stops until its next message (the warm menu has its own). -->
    <div class="all">
      <button class="ns-btn small" disabled={sleeping} use:tip={"Stop every chat's keep-warm until its next message\nThe away server's too · Undo in the toast"} onclick={() => void sleep()}>Stop all</button>
    </div>
  {/if}
  {#if rows.length === 0}
    <p class="empty">
      No chat's cache is being kept warm right now. A chat shows here from its reply until its cache would go cold,
      unless you stop it; the ♨ switch under its message box turns it on or off.
    </p>
  {:else}
    <ul>
      {#each rows as s (s.chat)}
        {@const next = nextHold(s)}
        <li>
          <div class="who">
            {#if opens}
              <button class="name go" use:tip={"Open this chat"} onclick={() => void open(s.chat)}
                ><UnreadDot on={chatUnread(s.chat).on} hint={chatUnread(s.chat).hint} /><FuelLine session={s.chat} inline />{nameOf(s.chat)}</button
              >
            {:else}
              <span class="name"><UnreadDot on={chatUnread(s.chat).on} hint={chatUnread(s.chat).hint} /><FuelLine session={s.chat} inline />{nameOf(s.chat)}</span>
            {/if}
            <span class="line" use:tip={keeperLine(s, now)}>{keeperLine(s, now)}</span>
          </div>
          <div class="acts">
            <button
              class="ns-btn small"
              disabled={busy === s.chat || next === null}
              use:tip={next === null ? `Held ${s.hold_hours} h, the longest` : `Keep warm up to ${next} h after its last reply${s.sleep_cut ? ", through your sleep" : ""}`}
              onclick={() => next !== null && void extend(s.chat, next)}>{next === null ? `Held ${s.hold_hours} h` : `Extend to ${next} h`}</button
            >
            <button
              class="ns-btn small danger"
              disabled={busy === s.chat}
              use:tip={"Stop the pings until its next message\nThe chat's switch stays as it is"}
              onclick={() => void stop(s.chat)}>Stop</button
            >
          </div>
        </li>
      {/each}
    </ul>
  {/if}
  {#if note}<p class="empty err" role="status">{note}</p>{/if}
</div>

<style>
  .keepers {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 8px 7px 10px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--well);
  }
  .who {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .name,
  .line {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .name {
    font-size: 13px;
    color: var(--ink);
  }
  .name.go {
    display: block;
    width: 100%;
    padding: 0;
    border: none;
    background: none;
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
    transition: color 0.12s;
  }
  .name.go:hover {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .name.go:active {
    opacity: 0.75;
  }
  .line {
    font: 11px var(--mono);
    color: var(--dim);
  }
  .all {
    display: flex;
    justify-content: flex-end;
  }
  .acts {
    display: flex;
    gap: 6px;
    flex: none;
  }
  .empty {
    margin: 0;
    color: var(--dim);
    font-size: 12px;
    line-height: 1.45;
  }
  .empty.err {
    color: var(--failed);
  }
  :global(:where(:root:not([data-layout="classic"]))) li {
    border-radius: var(--r1);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .empty {
    font-size: 12.5px;
  }
</style>
