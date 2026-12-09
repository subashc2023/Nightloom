<script lang="ts">
  /*
   * Item 1234, option B: "Warm now" at the top of the sidebar while any chat's cache is kept warm (gone at 0): a
   * ruled mono heading with the count read-out, folded or open as he left it, one row per chat — its name, how
   * long until it goes cold, Extend and Stop (the same calls as Settings' list, item 913). A click on the name
   * opens the chat.
   */
  import { onMount } from "svelte";
  import * as api from "../api";
  import { app, openRun } from "../state.svelte";
  import { holdKeepWarm, keepWarm, loadAllKeepWarm, stopKeeper } from "../keepWarm.svelte";
  import { keeperRows, nextHold } from "../keepWarm";
  import { tip } from "../tip";
  import { coldIn, coldTip, setWarmNowFold, warmNowFold } from "./place.svelte";

  let now = $state(Date.now());
  let busy = $state<string | null>(null);
  let homes = $state<Record<string, { name: string; project: string | null }>>({});
  onMount(() => {
    void loadAllKeepWarm();
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });
  const rows = $derived(keeperRows(keepWarm.byChat, now));
  const titleOf = (chat: string) => app.sessions.find((s) => s.id === chat)?.title ?? null;
  $effect(() => {
    for (const s of rows) {
      if (titleOf(s.chat) || s.chat in homes) continue;
      homes[s.chat] = { name: "", project: null };
      void api
        .chatHome(s.chat)
        .then((h) => (homes[s.chat] = { name: h.found ? `a chat in ${h.name ?? "no project"}` : "a chat", project: h.project }))
        .catch(() => (homes[s.chat] = { name: "a chat", project: null }));
    }
  });
  async function extend(chat: string, hours: number) {
    busy = chat;
    await holdKeepWarm(chat, hours);
    busy = null;
  }
  async function stop(chat: string) {
    busy = chat;
    await stopKeeper(chat);
    busy = null;
  }
</script>

{#if rows.length > 0}
  <section class="warm-now" aria-label="Warm now">
    <button class="head" aria-expanded={!warmNowFold.folded} onclick={() => setWarmNowFold(!warmNowFold.folded)} use:tip={warmNowFold.folded ? "Show the chats kept warm" : "Fold this away\nThe count stays"}>
      <span class="chev" class:open={!warmNowFold.folded}>▸</span>
      <span class="ns-cap cap">Warm now</span>
      {#key rows.length}<span class="j-read"><i class="jr-dot" aria-hidden="true"></i><span class="jr-n">{rows.length}</span><i class="jr-bk l" aria-hidden="true"></i><i class="jr-bk r" aria-hidden="true"></i></span>{/key}
    </button>
    {#if !warmNowFold.folded}
      <ul>
        {#each rows as s (s.chat)}
          {@const next = nextHold(s)}
          {@const title = titleOf(s.chat) ?? (homes[s.chat]?.name || "a chat")}
          <li>
            <button class="who" use:tip={coldTip(s)} onclick={() => void openRun({ session: s.chat, project: homes[s.chat]?.project ?? app.project?.id ?? null, onScreen: false })}>
              <span class="name">{title}</span>
              <span class="when" class:soon={(s.warm_until_ms as number) - now < 20 * 60_000}>{coldIn(s, now)}</span>
            </button>
            <span class="acts">
              <button
                class="ns-btn small"
                disabled={busy === s.chat || next === null}
                use:tip={next === null ? `Held ${s.hold_hours} h, the longest` : `Keep warm up to ${next} h\nAfter its last reply`}
                onclick={() => next !== null && void extend(s.chat, next)}>{next === null ? `${s.hold_hours} h` : `+${next} h`}</button
              >
              <button class="ns-btn small danger" disabled={busy === s.chat} use:tip={"Stop the pings until its next message\nThe chat's switch stays as it is"} onclick={() => void stop(s.chat)}>Stop</button>
            </span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/if}

<style>
  .warm-now {
    flex: none;
    border-bottom: 1px solid var(--line);
    padding: 6px 10px 8px;
  }
  .head {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 6px;
    background: transparent;
    border: none;
    border-radius: 6px;
    cursor: pointer;
    color: var(--ink2);
  }
  .head:hover {
    background: var(--well);
  }
  .cap {
    flex: 1;
  }
  .chev {
    font-size: 9px;
    color: var(--dim);
    transition: transform 160ms ease;
  }
  .chev.open {
    transform: rotate(90deg);
  }
  ul {
    list-style: none;
    margin: 4px 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 6px 4px 8px;
    border-radius: var(--r1, 6px);
    background: var(--well);
    box-shadow: inset 2px 0 0 var(--accent);
    transition: background 140ms ease;
  }
  li:hover {
    background: color-mix(in srgb, var(--accent) 8%, var(--well));
  }
  .who {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 0;
    background: transparent;
    border: none;
    text-align: left;
    cursor: pointer;
  }
  .name,
  .when {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .name {
    font-size: 12.5px;
    color: var(--ink);
  }
  .when {
    font: 10.5px var(--mono);
    color: var(--dim);
  }
  .when.soon {
    color: var(--accent-ink);
  }
  .acts {
    display: flex;
    gap: 4px;
    flex: none;
  }
  .acts :global(.ns-btn.small) {
    padding-inline: 7px;
  }
</style>
