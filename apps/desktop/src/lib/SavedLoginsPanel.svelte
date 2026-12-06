<script lang="ts">
  /**
   * The Model panel's saved logins (nightshift item 1204 (c)), beside the
   * Claude's browser row: what this chat could ask to sign in with (his
   * Bitwarden logins, by site and username — never a password), the sites
   * it may fill without asking (*Always for this site*, revocable here), and
   * its approvals history (his reference: title, site, outcome, when).
   * Folded by default; the fold is kept (view state).
   */
  import { tip } from "./tip";
  import * as api from "./api";
  import { viewGet, viewSet } from "./viewState";
  import { LOGIN_TITLE, type LoginsPanel, loginLine, loginsPanel, outcomeWords, revokeAlways, vaultWords, whenWords } from "./savedLogins";

  let { session }: { session: string } = $props();

  const FOLD_KEY = "rail-saved-logins-open";
  let openFold = $state(viewGet(FOLD_KEY, false));
  let data = $state<LoginsPanel | null>(null);
  let err = $state<string | null>(null);
  let filter = $state("");
  let busy = $state(false);

  async function load(): Promise<void> {
    err = null;
    try {
      data = await loginsPanel(session);
    } catch (e) {
      err = String(e);
    }
  }
  $effect(() => {
    void session;
    if (openFold) void load();
  });
  function toggle(): void {
    openFold = !openFold;
    viewSet(FOLD_KEY, openFold, false);
  }
  async function unlock(): Promise<void> {
    busy = true;
    try {
      await api.bitwardenTouchUnlock();
    } catch (e) {
      err = String(e);
    }
    busy = false;
    await load();
  }
  async function revoke(host: string): Promise<void> {
    busy = true;
    try {
      await revokeAlways(session, host);
    } catch (e) {
      err = String(e);
    }
    busy = false;
    await load();
  }
  const shown = $derived(
    (data?.logins ?? []).filter((l) => {
      const f = filter.trim().toLowerCase();
      return !f || l.host.toLowerCase().includes(f) || l.username.toLowerCase().includes(f) || l.name.toLowerCase().includes(f);
    }),
  );
</script>

<div class="swq">
  <span class="t">Saved logins</span>
  <button class="ns-btn ghost small" aria-expanded={openFold} use:tip={"What this chat can ask to sign in with\nAlways-allowed sites, history"} onclick={toggle}
    >{openFold ? "Hide" : "Show"}</button
  >
</div>
{#if openFold}
  <div class="sl" data-saved-logins>
    {#if err}<div class="row err" role="alert">{err}</div>{/if}
    {#if data === null && !err}
      <div class="row dim">Reading…</div>
    {:else if data}
      <div class="head">Always for this site</div>
      {#if data.always.length === 0}
        <div class="row dim">None: every sign-in asks on a card.</div>
      {:else}
        {#each data.always as a (a.host)}
          <div class="row">
            <span class="mono">{a.host}</span><span class="dim">as {a.username || "(no username)"}</span>
            <span class="sp"></span>
            <button class="ns-btn small" disabled={busy} use:tip={"Ask on a card again\nfor this site, in this chat"} onclick={() => void revoke(a.host)}>Revoke</button>
          </div>
        {/each}
      {/if}

      <div class="head">Approvals history</div>
      {#if data.history.length === 0}
        <div class="row dim">No sign-in asked yet in this chat.</div>
      {:else}
        {#each data.history as h, i (i)}
          <div class="hist">
            <span class="globe" aria-hidden="true">◎</span>
            <div>
              <div class="h-title">{h.title || LOGIN_TITLE}</div>
              <div class="dim">{loginLine(h.host)}{h.username ? ` (${h.username})` : ""}</div>
              <div class="dim small">{outcomeWords(h.outcome)} · {whenWords(h.at)}</div>
            </div>
          </div>
        {/each}
      {/if}

      <div class="head">Logins Claude can ask for</div>
      {#if data.ready !== "unlocked"}
        <div class="row">
          <span>{vaultWords(data.ready)}</span>
          {#if data.ready === "locked"}
            <button class="ns-btn small accent" disabled={busy} use:tip={"Unlock Bitwarden with Touch ID\nSet up in Settings → Bitwarden"} onclick={() => void unlock()}>Unlock</button>
          {/if}
        </div>
      {:else}
        <input class="filter" type="text" placeholder={`Filter ${data.logins.length} logins`} bind:value={filter} aria-label="Filter saved logins" />
        <div class="list">
          {#each shown.slice(0, 200) as l, i (i)}
            <div class="row"><span class="mono">{l.host || "(no site)"}</span><span class="dim">{l.username || "(no username)"}</span></div>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
{/if}

<style>
  .sl {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 4px 0 8px;
    animation: sl-in 160ms ease-out;
  }
  @keyframes sl-in {
    from {
      opacity: 0;
      transform: translateY(-3px);
    }
  }
  .head {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
    margin-top: 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    font-size: 12.5px;
    color: var(--ink);
  }
  .row.err {
    color: var(--danger, #e5484d);
  }
  .sp {
    flex: 1;
  }
  .dim {
    color: var(--dim);
  }
  .small {
    font-size: 11px;
  }
  .mono {
    font-family: var(--mono);
    font-size: 12px;
  }
  .hist {
    display: flex;
    gap: 8px;
    font-size: 12.5px;
    color: var(--ink);
    padding: 4px 0;
  }
  .globe {
    color: var(--accent);
  }
  .h-title {
    font-weight: 600;
  }
  .filter {
    font-size: 12.5px;
    color: var(--ink);
    background: var(--paper);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 4px 8px;
  }
  .filter:focus {
    outline: none;
    border-color: var(--accent);
  }
  .list {
    max-height: 220px;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
</style>
