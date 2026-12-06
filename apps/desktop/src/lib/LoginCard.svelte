<script lang="ts">
  // The saved-login card (nightshift item 1204 (c)): the model asks to sign
  // in to a site with one of his saved logins. His reference's words — "Fill
  // saved credentials in Browser · The agent wants to sign in to <site>
  // using your saved login details" — on the Playwright card's face: the
  // same head, the same rows, the same buttons. The card shows accounts by
  // username only; Nightloom fills the page itself on Allow, and the model
  // is told only the username. No password ever reaches this card.
  import { keyPicks } from "./cardKeys";
  import { trackCard } from "./waitingNotice.svelte";
  import { tip } from "./tip";
  import { resolveApproval } from "./state.svelte";
  import * as api from "./api";
  import type { ApprovalDecision, ApprovalRequest } from "./types";
  import {
    LOGIN_TITLE,
    type FillOptions,
    loginHost,
    loginLine,
    loginUsername,
    loginsFor,
    pickInput,
    vaultWords,
  } from "./savedLogins";

  let { req }: { req: ApprovalRequest } = $props();

  const host = $derived(loginHost(req.input));
  let opts = $state<FillOptions | null>(null);
  let err = $state<string | null>(null);
  let picked = $state<string | null>(null);
  let done = $state(false);
  let unlocking = $state(false);
  let box = $state<HTMLDivElement | null>(null);

  async function load(): Promise<void> {
    err = null;
    try {
      const o = await loginsFor(host);
      opts = o;
      const want = loginUsername(req.input)?.toLowerCase();
      const match = o.logins.find((l) => l.username.toLowerCase() === want);
      picked = match?.username ?? (o.logins.length === 1 ? o.logins[0].username : picked);
    } catch (e) {
      err = String(e);
    }
  }

  $effect(() => {
    void host;
    void load();
  });
  // Focus the card, never a button: no stray Enter fills a login.
  $effect(() => {
    box?.focus();
  });

  async function unlock(): Promise<void> {
    unlocking = true;
    try {
      await api.bitwardenTouchUnlock();
    } catch (e) {
      err = String(e);
    }
    unlocking = false;
    await load();
  }

  const locked = $derived(opts !== null && opts.ready !== "unlocked");
  const many = $derived((opts?.logins.length ?? 0) > 1);
  const canFill = $derived(!locked && picked !== null && (opts?.logins.length ?? 0) > 0);

  const BUTTONS: { decision: ApprovalDecision; label: string; tip: string }[] = [
    { decision: "allow", label: "Allow once", tip: "Fill this login now\nAsks again next time" },
    { decision: "always", label: "Always for this site", tip: "Fill it now and in this chat from now on\nRevoke in the Model panel" },
    { decision: "deny", label: "Deny", tip: "Nothing is filled\nThe model is told you declined" },
  ];

  function decide(decision: ApprovalDecision): void {
    if (done) return;
    if (decision !== "deny" && decision !== "later" && !canFill) return;
    done = true;
    const answer = decision === "deny" || decision === "later" ? undefined : pickInput(req.input, picked);
    void resolveApproval(req.id, req.name, decision, undefined, answer);
  }
</script>

<div class="ask" bind:this={box} use:trackCard={req.id} use:keyPicks tabindex="-1" role="group" aria-label={LOGIN_TITLE} data-login-card>
  <div class="head">
    <span class="mark" aria-hidden="true">◎</span>
    <span>{LOGIN_TITLE}</span>
    <span class="sp"></span>
    <span class="effect">paused · waiting for you</span>
  </div>

  <div class="why">{loginLine(host)}</div>

  <div class="arg">
    <div class="key">the account</div>
    {#if err}
      <div class="line err">{err}</div>
    {:else if opts === null}
      <div class="line dim">Reading your saved logins…</div>
    {:else if locked}
      <div class="line">
        <span>{vaultWords(opts.ready)}</span>
        {#if opts.ready === "locked"}
          <button class="ns-btn small accent" disabled={unlocking} use:tip={"Unlock Bitwarden with Touch ID\nSet up in Settings → Bitwarden"} onclick={() => void unlock()}
            >{unlocking ? "Unlocking…" : "Unlock with Touch ID"}</button
          >
        {/if}
      </div>
    {:else if opts.logins.length === 0}
      <div class="line dim">{opts.why ?? `No saved login matches ${host}.`}</div>
    {:else if many}
      <div class="accounts" role="radiogroup" aria-label="Which account">
        {#each opts.logins as l (l.id)}
          <button
            class="acct"
            class:on={picked === l.username}
            role="radio"
            aria-checked={picked === l.username}
            use:tip={`${l.name}\n${l.host}`}
            onclick={() => (picked = l.username)}><b>{l.username || "(no username)"}</b> <span class="dim">{l.name}</span></button
          >
        {/each}
      </div>
    {:else}
      <pre class="val"><b>{opts.logins[0].username || "(no username)"}</b>&nbsp; {opts.logins[0].name}</pre>
    {/if}
  </div>

  <div class="actions">
    {#each BUTTONS as b (b.decision)}
      <button
        class="ns-btn"
        class:accent={b.decision === "allow"}
        class:danger={b.decision === "deny"}
        data-pick
        disabled={done || (b.decision !== "deny" && !canFill)}
        use:tip={b.tip}
        onclick={() => decide(b.decision)}>{b.label}</button
      >
    {/each}
    <button class="ns-btn" data-act="later" disabled={done} data-pick use:tip={"Later\nClaude goes on without it, asks again at the end"} onclick={() => decide("later")}>Later</button>
    <span class="keys">the password is never shown to Claude</span>
  </div>
</div>

<style>
  .ask {
    display: flex;
    flex-direction: column;
    gap: 8px;
    box-sizing: border-box;
    background: var(--sheet);
    border: 1px solid var(--accent);
    border-radius: 10px;
    padding: 10px 14px 14px;
    animation: login-in 180ms ease-out;
  }
  @keyframes login-in {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }
  .ask:focus {
    outline: none;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
    min-height: 22px;
  }
  .mark {
    color: var(--accent);
  }
  .sp {
    flex: 1;
  }
  .effect {
    font-size: 11px;
    line-height: 1.5;
    color: var(--dim);
    border: 1px solid var(--line2);
    border-radius: 999px;
    padding: 0 8px;
    white-space: nowrap;
  }
  .why {
    font-family: var(--transcript-font, var(--sans));
    font-size: var(--transcript-size, 16px);
    line-height: 1.55;
    color: var(--ink);
  }
  .key {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
    margin-bottom: 3px;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    font-size: 13px;
    color: var(--ink);
  }
  .line.err {
    color: var(--danger, #e5484d);
  }
  .dim {
    color: var(--dim);
  }
  .val {
    font-family: var(--mono);
    font-size: 12.5px;
    color: var(--ink);
    background: var(--paper);
    border: 1px solid var(--line2);
    border-radius: 8px;
    padding: 7px 10px;
    margin: 0;
    white-space: pre-wrap;
  }
  .accounts {
    display: flex;
    flex-direction: column;
    gap: 4px;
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
      background 120ms ease,
      transform 80ms ease;
  }
  .acct:hover {
    border-color: var(--accent);
  }
  .acct:active {
    transform: scale(0.99);
  }
  .acct.on {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, var(--paper));
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .keys {
    margin-left: auto;
    min-width: 0;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
  }
</style>
