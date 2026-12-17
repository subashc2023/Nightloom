<script lang="ts">
  // Settings → Accounts (nightshift item 1120): a row per subscription —
  // Claude (Claude Code), ChatGPT (Codex) and, item 1125, Gemini (Antigravity) — signed in or out, with Sign
  // in / Sign out. A thin view: the rows are `accountsPane.ts`, the state and
  // the actions `accounts.svelte.ts`. Mounted inside the pane's card by
  // SettingsModal.
  import { onDestroy, onMount, untrack } from "svelte";
  import { fade } from "svelte/transition";
  import { tip } from "../tip";
  import ConfirmDialog from "../ConfirmDialog.svelte";
  import SettingRow from "./SettingRow.svelte";
  import { copyText } from "../clipRing.svelte";
  import { confirmFor, type AccountId, type Tone } from "./accountsPane";
  import { accounts, cancelCodexSignIn, followCodexLogin, refreshAccounts, rows, signInsDone, signInTo, signOutOf, stopCodexPoll } from "./accounts.svelte";
  import SignInTerminal from "./SignInTerminal.svelte";
  import { settleSignIns, signInTerms } from "./inlineSignIn.svelte";

  const r = $derived(rows());
  let confirming = $state<AccountId | null>(null);
  const confirm = $derived(confirming ? confirmFor(confirming) : null);
  let copied = $state<string | null>(null);
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;

  // Item 1325: an inline sign-in terminal closes once its row reads Signed in (Claude's own poll moves its
  // store without passing through this pane's reads, so the pane watches the answer too).
  $effect(() => {
    const done = signInsDone();
    untrack(() => void settleSignIns(done));
  });

  const PILL: Record<Tone, string> = { ok: "done", warn: "partial", muted: "grey", checking: "unknown" };

  // Read on open, and again whenever the window comes back to the front (he
  // signed in in a terminal or the browser and returned).
  onMount(() => {
    void refreshAccounts();
    void followCodexLogin();
    // Item 1326: focus re-reads Claude and ChatGPT only (Gemini's ask starts `agy acp`).
    const again = () => void refreshAccounts(false, "focus");
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  });
  onDestroy(() => {
    stopCodexPoll();
    clearTimeout(copiedTimer);
  });

  function act(id: AccountId, action: "sign-in" | "sign-out" | "cancel") {
    if (action === "cancel") void cancelCodexSignIn();
    else if (action === "sign-in") void signInTo(id);
    else confirming = id;
  }

  async function signOutConfirmed() {
    const id = confirming;
    if (!id) return;
    await signOutOf(id);
    confirming = null;
  }

  async function copy(text: string) {
    try {
      await copyText(text);
      copied = text;
      clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => (copied = null), 1600);
    } catch {
      copied = null;
    }
  }
</script>

<div class="acc">
  {#each [r.claude, r.codex, r.gemini] as row (row.id)}
    <div class="acct" role="group" aria-label={`${row.name} account`}>
    <SettingRow fold={`accounts/${row.id}`}>
      {#snippet label()}
        <span class="who">{row.name}</span><span class="via">{row.via}</span>
      {/snippet}
      {#snippet control()}
        <span class="ns-pill {PILL[row.tone]}" data-state={row.state}><span class="dot"></span>{row.state}</span>
        {#each row.actions as a (a.id)}
          <button
            class="ns-btn small"
            class:accent={a.id === "sign-in"}
            class:ghost={a.id === "sign-out" || a.id === "cancel"}
            disabled={a.disabled}
            use:tip={a.tip}
            onclick={() => act(row.id, a.id)}>{a.label}</button
          >
        {/each}
      {/snippet}
      {#if row.hint}<p class="hint" class:err={!!accounts.errors[row.id]}>{row.hint}</p>{/if}
      {#if row.install.length > 0}
        <div class="install">
          {#each row.install as l, i (i)}
            {#if l.command}
              <div class="cmd">
                <code>{l.text}</code>
                <button class="ns-btn ghost small" use:tip={"Copy\nPaste it in a terminal"} onclick={() => void copy(l.text)}
                  >{copied === l.text ? "Copied" : "Copy"}</button
                >
              </div>
            {:else}
              <p class="hint">{l.text}</p>
            {/if}
          {/each}
        </div>
      {/if}
    </SettingRow>
    {#if signInTerms.open[row.id]}
      <SignInTerminal account={row.id} shellId={signInTerms.open[row.id]!.shell} name={row.name} />
    {/if}
    {#if signInTerms.done[row.id]}
      <p class="done-line" role="status" transition:fade={{ duration: 180 }}>{signInTerms.done[row.id]}</p>
    {/if}
    </div>
  {/each}
  <div class="foot">
    <button
      class="ns-btn ghost small"
      disabled={accounts.checking}
      use:tip={"Check again\nReads every sign-in"}
      onclick={() => void refreshAccounts(true)}>{accounts.checking ? "Checking…" : "Check again"}</button
    >
  </div>
</div>

{#if confirm && confirming}
  <ConfirmDialog
    title={confirm.title}
    lead={confirm.lead}
    confirmLabel={confirm.confirmLabel}
    busyLabel={confirm.busyLabel}
    busy={accounts.working[confirming] === "sign-out"}
    onconfirm={() => void signOutConfirmed()}
    onclose={() => {
      if (!confirming || accounts.working[confirming] !== "sign-out") confirming = null;
    }}
  />
{/if}

<style>
  .acc {
    display: flex;
    flex-direction: column;
  }
  /* SettingRow drops its rule as a last child; each row is one here, so the rule is the wrapper's. */
  .acct + .acct {
    border-top: 1px solid var(--line);
  }
  .who {
    font-weight: 500;
  }
  .via {
    color: var(--dim);
    font-size: 12px;
  }
  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--dim);
    line-height: 1.45;
  }
  .hint.err {
    color: var(--failed);
  }
  .install {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .cmd {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .cmd code {
    flex: 1;
    min-width: 0;
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 12px;
    padding: 5px 8px;
    border-radius: 6px;
    background: var(--well);
    color: var(--ink);
    user-select: text;
    overflow-x: auto;
    white-space: nowrap;
  }
  .done-line {
    margin: 0 0 10px;
    font-size: 12px;
    color: var(--done, var(--ok, var(--accent)));
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    padding-top: 10px;
  }
</style>
