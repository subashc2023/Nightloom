<script lang="ts">
  /**
   * Claude's browser tab's logins (nightshift item 1204): *Fill from
   * Bitwarden* — Nightloom reads his vault and types the login into the
   * page; the password never comes back here — and *Saved logins*, the
   * sites the project's browser keeps signed in (cookies and storage,
   * saved per project), each forgotten one by one or all, after a confirm.
   * Which panel is open is kept per chat (view state).
   */
  import { tip } from "./tip";
  import * as api from "./api";
  import { viewGet, viewSet } from "./viewState";
  import {
    type FillOptions,
    type SavedSite,
    fillLogin,
    fillOptions,
    filledWords,
    forgetSites,
    savedSites,
    vaultWords,
  } from "./savedLogins";

  let { session, live }: { session: string; live: boolean } = $props();

  type Open = "" | "fill" | "saved";
  const openKey = $derived(`cb-logins-open:${session}`);
  let open = $state<Open>("");
  $effect.pre(() => {
    open = viewGet(openKey, "") as Open;
  });
  function setOpen(o: Open): void {
    open = open === o ? "" : o;
    viewSet(openKey, open, "");
    if (open === "fill") void loadFill();
    if (open === "saved") void loadSaved();
  }

  // Fill
  let opts = $state<FillOptions | null>(null);
  let busy = $state(false);
  let line = $state<string | null>(null);
  let lineErr = $state(false);
  async function loadFill(): Promise<void> {
    line = null;
    opts = null;
    try {
      opts = await fillOptions(session);
    } catch (e) {
      line = String(e);
      lineErr = true;
    }
  }
  async function unlock(): Promise<void> {
    busy = true;
    try {
      await api.bitwardenTouchUnlock();
    } catch (e) {
      line = String(e);
      lineErr = true;
    }
    busy = false;
    await loadFill();
  }
  async function fill(id: string): Promise<void> {
    busy = true;
    line = null;
    try {
      line = filledWords(await fillLogin(session, id));
      lineErr = false;
    } catch (e) {
      line = String(e);
      lineErr = true;
    }
    busy = false;
  }

  // Saved
  let sites = $state<SavedSite[] | null>(null);
  let confirming = $state<string | null>(null); // a site, or "*" for all
  async function loadSaved(): Promise<void> {
    confirming = null;
    try {
      sites = await savedSites(session);
    } catch (e) {
      sites = [];
      line = String(e);
      lineErr = true;
    }
  }
  async function forget(site: string): Promise<void> {
    busy = true;
    try {
      sites = await forgetSites(session, site === "*" ? null : site);
    } catch (e) {
      line = String(e);
      lineErr = true;
    }
    confirming = null;
    busy = false;
  }
  // A panel left open is read again when the tab comes back.
  $effect(() => {
    void session;
    if (open === "fill" && live) void loadFill();
    if (open === "saved") void loadSaved();
  });
</script>

<button
  class="ns-btn small"
  class:on={open === "fill"}
  disabled={!live}
  data-act="bw-fill"
  use:tip={"Fill this page's login from Bitwarden\nClaude never sees the password"}
  onclick={() => setOpen("fill")}>Fill from Bitwarden</button
>
<button
  class="ns-btn small"
  class:on={open === "saved"}
  data-act="saved-logins"
  use:tip={"Sites this project's browser stays signed in to\nForget one or all"}
  onclick={() => setOpen("saved")}>Saved logins</button
>

{#if open !== ""}
  <div class="pop" role="dialog" aria-label={open === "fill" ? "Fill from Bitwarden" : "Saved logins"} data-logins-pop={open}>
    {#if open === "fill"}
      {#if opts === null && !line}
        <div class="row dim">Reading your vault…</div>
      {:else if opts && opts.ready !== "unlocked"}
        <div class="row">
          <span>{vaultWords(opts.ready)}</span>
          {#if opts.ready === "locked"}
            <button class="ns-btn small accent" disabled={busy} use:tip={"Unlock Bitwarden with Touch ID\nSet up in Settings → Bitwarden"} onclick={() => void unlock()}
              >{busy ? "Unlocking…" : "Unlock with Touch ID"}</button
            >
          {/if}
        </div>
        {#if opts.ready === "locked"}
          <div class="row dim small">Or run <code>bw unlock --raw</code> in Terminal and paste the key on a secret card.</div>
        {/if}
      {:else if opts && opts.logins.length === 0}
        <div class="row dim">{opts.why ?? "No saved login matches this site."}</div>
      {:else if opts}
        <div class="row dim small">{opts.host} — pick the account</div>
        {#each opts.logins as l (l.id)}
          <button class="acct" disabled={busy} use:tip={`${l.name}\n${l.host}`} onclick={() => void fill(l.id)}
            ><b>{l.username || "(no username)"}</b> <span class="dim">{l.name}</span></button
          >
        {/each}
      {/if}
    {:else}
      {#if sites === null}
        <div class="row dim">Reading…</div>
      {:else if sites.length === 0}
        <div class="row dim">No saved logins yet. Sign in to a site in this browser and it stays signed in for this project.</div>
      {:else}
        {#each sites as s (s.site)}
          <div class="row site">
            <span class="mono">{s.site}</span>
            <span class="dim small">{s.cookies} cookie{s.cookies === 1 ? "" : "s"}{s.storage ? ` · ${s.storage} storage` : ""}</span>
            <span class="sp"></span>
            {#if confirming === s.site}
              <span class="small">Forget? You sign in again.</span>
              <button class="ns-btn small danger" disabled={busy} onclick={() => void forget(s.site)}>Forget</button>
              <button class="ns-btn small" onclick={() => (confirming = null)}>Cancel</button>
            {:else}
              <button class="ns-btn small" use:tip={"Sign this project's browser out of it\nAsks first"} onclick={() => (confirming = s.site)}>Forget</button>
            {/if}
          </div>
        {/each}
        <div class="row">
          <span class="sp"></span>
          {#if confirming === "*"}
            <span class="small">Forget all {sites.length}? You sign in again everywhere.</span>
            <button class="ns-btn small danger" disabled={busy} onclick={() => void forget("*")}>Forget all</button>
            <button class="ns-btn small" onclick={() => (confirming = null)}>Cancel</button>
          {:else}
            <button class="ns-btn small" use:tip={`Sign out of all ${sites.length} sites\nAsks first`} onclick={() => (confirming = "*")}>Forget all</button>
          {/if}
        </div>
      {/if}
    {/if}
    {#if line}
      <div class="row small" class:err={lineErr} role={lineErr ? "alert" : "status"}>{line}</div>
    {/if}
  </div>
{/if}

<style>
  .ns-btn.on {
    border-color: var(--accent);
  }
  .pop {
    position: absolute;
    right: 8px;
    top: calc(100% + 4px);
    z-index: 30;
    width: min(380px, calc(100% - 16px));
    max-height: 60vh;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 6px;
    background: var(--sheet);
    border: 1px solid var(--accent);
    border-radius: 10px;
    padding: 10px 12px;
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.25);
    animation: pop-in 160ms ease-out;
    transform-origin: top right;
  }
  @keyframes pop-in {
    from {
      opacity: 0;
      transform: translateY(-4px) scale(0.98);
    }
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    font-size: 13px;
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
    font-size: 11.5px;
  }
  .mono {
    font-family: var(--mono);
    font-size: 12.5px;
  }
  .acct {
    text-align: left;
    font-family: var(--mono);
    font-size: 12.5px;
    color: var(--ink);
    background: var(--paper);
    border: 1px solid var(--line2);
    border-radius: 8px;
    padding: 6px 10px;
    cursor: pointer;
    transition:
      border-color 120ms ease,
      transform 80ms ease;
  }
  .acct:hover:not(:disabled) {
    border-color: var(--accent);
  }
  .acct:active:not(:disabled) {
    transform: scale(0.99);
  }
</style>
