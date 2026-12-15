<script lang="ts">
  /**
   * The email draft card's actions (item 1259, G3 "Bus terminal"): Copy, Open in Gmail, Save as Gmail draft, Send.
   * Send is two clicks — the confirm names who it goes to and from which account, with the whole mail above it (the
   * card's own fields, locked), then "Send to …" starts the 5 s hold with Undo (993e) — never one. A mail whose end
   * is unknown holds Send until his "I checked Sent: not sent".
   * The app's buttons (`ns-btn`: hover lift, press give); the confirm arrives with the question card's lock-on
   * brackets (`lk-shell` + AskLock), the receipt with 993's stamp.
   */
  import { fly, slide } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import AskLock from "./AskLock.svelte";
  import { tip } from "./tip";
  import type { DraftCard } from "./draftEmailState.svelte";

  let { card, compact = false }: { card: DraftCard; compact?: boolean } = $props();
  const who = $derived(card.to.split(/[,;]/)[0]?.trim() || "them");
  const many = $derived(card.to.split(/[,;]/).filter((s) => s.trim()).length + (card.cc ? card.cc.split(/[,;]/).filter((s) => s.trim()).length : 0));

  const focusMe = (el: HTMLElement) => void queueMicrotask(() => el.focus({ preventScroll: true }));
  let root = $state<HTMLElement | null>(null);
  // Keys count only inside this card (a Return typed in the message box never sends a mail).
  function onkey(e: KeyboardEvent): void {
    const box = root?.closest(".de-card");
    if (!box || !(e.target instanceof Node) || !box.contains(e.target)) return;
    if (card.phase === "confirm" && e.key === "Enter" && !(e.target instanceof HTMLTextAreaElement) && !(e.target instanceof HTMLButtonElement)) {
      e.preventDefault();
      void card.confirmSend();
    } else if (card.phase === "confirm" && e.key === "Escape") {
      e.preventDefault();
      card.back();
    } else if (card.phase === "hold" && e.key === "Escape") {
      e.preventDefault();
      card.undo();
    }
  }
</script>

<svelte:window onkeydown={onkey} />

<div class="de-acts" class:compact bind:this={root}>
  {#if card.phase === "edit"}
    <div class="de-row" role="group" aria-label="Email actions">
      <button type="button" class="ns-btn ghost small de-b" onclick={() => void card.copy()} disabled={!!card.draft.partial} use:tip={"Copy the body"}><Icon name="copy" size={12} />Copy</button>
      <button type="button" class="ns-btn small de-b" onclick={() => void card.openGmail()} disabled={!card.gmailUrl || !!card.draft.partial} use:tip={card.gmailUrl ? "A Gmail compose, filled in, in Chrome — you send it there" : "Too long for a Gmail link: save it as a draft"}><Icon name="ext" size={12} />Open in Gmail</button>
      <button type="button" class="ns-btn small de-b" onclick={() => void card.saveDraft()} disabled={card.busy !== null || card.saveWhy !== null} use:tip={card.saveWhy ?? "Into your Gmail Drafts; nothing is sent"}><Icon name="mail" size={12} />{card.busy === "save" ? "Saving…" : "Save as draft"}</button>
      <span class="de-sp"></span>
      <button type="button" class="ns-btn accent small de-b de-send" onclick={() => card.askSend()} disabled={card.sendWhy !== null} use:tip={card.sendWhy ?? "Shows the whole mail and who gets it first"}><Icon name="send" size={12} />{card.sent ? "Sent" : "Send…"}</button>
    </div>
  {:else}
    <div class="de-cf lk-shell" class:holding={card.phase !== "confirm"} in:fly={{ y: 6, duration: 180 }}>
      <AskLock header=".de-q" />
      {#if card.phase === "confirm"}
        <div class="de-q">Confirm · nothing sent yet</div>
        <div class="de-qt">Send <b>{card.subject || "(no subject)"}</b> to <b>{card.to}</b>{#if card.cc}, cc <b>{card.cc}</b>{/if}{#if many > 1}{" · "}{many} people{/if}{#if card.account}{" · from "}<b>{card.account.label}</b>{/if}</div>
        {#if !card.subject}<div class="de-warn">No subject: it goes with an empty subject line.</div>{/if}
        <div class="de-row">
          <button type="button" class="ns-btn accent small de-b de-send" onclick={() => void card.confirmSend()} use:focusMe>Send to {who} <span class="de-k">↵</span></button>
          <button type="button" class="ns-btn ghost small de-b" onclick={() => card.back()}>Back <span class="de-k">esc</span></button>
        </div>
      {:else}
        <div class="de-q">{card.phase === "hold" ? `Sending to ${who} in ${card.secondsLeft} s` : `Sending to ${who}…`}</div>
        <div class="de-bar" aria-hidden="true"><i style:transform="scaleX({card.holdDone})"></i></div>
        <div class="de-row">
          <button type="button" class="ns-btn small de-b" onclick={() => card.undo()} disabled={card.phase !== "hold"}>Undo <span class="de-k">esc</span></button>
          <span class="de-note">Your words are locked while it counts.</span>
        </div>
      {/if}
    </div>
  {/if}
  {#if card.maybe && card.phase === "edit"}
    <div class="de-maybe" role="status">
      <span class="de-rt">{card.maybe}</span>
      <button type="button" class="ns-btn ghost small de-b" onclick={() => card.clearMaybe()} use:tip={"Send comes back on, here and on your phone"}>I checked Sent: not sent</button>
    </div>
  {/if}
  {#if card.stamp}
    <div class="de-rc" class:bad={card.stamp.word === "Failed"} role="status" transition:slide={{ duration: 160 }}>
      <span class="de-stamp">{card.stamp.word}</span><span class="de-rt">{card.stamp.text}</span>
    </div>
  {/if}
</div>

<style>
  .de-acts {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }
  .de-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .de-sp {
    flex: 1;
  }
  .compact .de-sp {
    display: none;
  }
  .de-b {
    gap: 5px;
  }
  .de-k {
    font: 10px var(--mono);
    opacity: 0.7;
    margin-left: 2px;
  }
  /* The confirm: 993's rc-cf shape — a well inset in the card, the lock-on brackets at its corners. */
  .de-cf {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 10px 12px;
    border-radius: var(--r1, 6px);
    background: color-mix(in srgb, var(--well) 70%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 45%, var(--line2));
  }
  .de-cf.holding {
    border-color: color-mix(in srgb, var(--signal) 55%, var(--line2));
  }
  .de-q {
    font: 500 11px var(--sans);
    letter-spacing: 0.07em;
    text-transform: uppercase;
    color: var(--accent-ink, var(--accent));
  }
  .holding .de-q {
    color: var(--signal);
  }
  .de-qt {
    font-size: 13px;
    color: var(--ink2);
    overflow-wrap: anywhere;
  }
  .de-qt b {
    color: var(--ink);
    font-weight: 600;
  }
  .de-warn {
    font-size: 12px;
    color: var(--warn, var(--accent-ink));
  }
  .de-note {
    font-size: 12px;
    color: var(--dim);
  }
  /* The hold's bar: the trace's live colour running out to the send. */
  .de-bar {
    height: 3px;
    border-radius: 2px;
    background: var(--well2);
    overflow: hidden;
  }
  .de-bar i {
    display: block;
    height: 100%;
    background: linear-gradient(90deg, color-mix(in srgb, var(--signal) 60%, transparent), var(--signal));
    transform-origin: left;
    transition: transform 100ms linear;
  }
  /* 993's receipt: a stamp and one line. */
  .de-rc {
    display: flex;
    align-items: baseline;
    gap: 8px;
    font-size: 12.5px;
    color: var(--ink2);
    min-width: 0;
  }
  .de-stamp {
    font: 600 10.5px var(--mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--done, #6fd39b);
    border: 1px solid color-mix(in srgb, var(--done, #6fd39b) 50%, transparent);
    border-radius: 4px;
    padding: 1px 6px;
    flex: none;
  }
  .de-rc.bad .de-stamp {
    color: var(--failed);
    border-color: color-mix(in srgb, var(--failed) 50%, transparent);
  }
  .de-maybe {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--warn, var(--accent-ink));
  }
  .de-rt {
    overflow-wrap: anywhere;
  }
</style>
