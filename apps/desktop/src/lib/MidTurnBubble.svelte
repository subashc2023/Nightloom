<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import UserBubble from "./UserBubble.svelte";
  // Item 542: under the Classic layout, 1d4ca17's bubble.
  import UserBubbleClassic from "./UserBubbleClassic.svelte";
  import { classic } from "./layout.svelte";
  const Bubble = $derived(classic() ? UserBubbleClassic : UserBubble);
  import { tip } from "./tip";
  import type { Attachment } from "./types";
  import WaitAct from "./WaitAct.svelte";
  import FoldText from "./FoldText.svelte";
  import { arrive as arriveFrom, fly, launchAt, QUEUED_CHANNEL, reducedMotion, takeHandOff, takeLaunch } from "./sendMotion";
  import { handoff } from "./handoff.svelte";
  import { app } from "./state.svelte";
  import { agentsBeside, asideSendNow } from "./state.svelte";
  import { readDraft } from "./drafts.svelte";
  import {
    bubblePlan,
    flightLeft,
    flying,
    heldTip,
    pendingHead,
    sendHeld,
    takeMidLanding,
    trackFlight,
    type HeldWhy,
    cancelPending,
    editPending,
    mainWait,
    offersReply,
    offersSendNow,
    sendNowWhat,
    waitTip,
    type MainWait,
    pendingLabel,
    pendingState,
    sendAsReply,
    sendNow,
    sentAtOf,
    nowHead,
  } from "./pendingBubble.svelte";
  import type { QueuedMessage } from "./drafts.svelte";
  import { brighten, noteLeft, peekLeft, takeLeft } from "./midBrighten";

  /**
   * His message sent while a turn runs (nightshift item 465), drawn as his
   * bubble: `row` (still queued) greyed with its pending mark and choices,
   * or `delivered` (the turn took it) as an ordinary bubble in the reply.
   * Its own component so the transcript renderer only places it.
   */
  let {
    row = null,
    chatKey = "",
    delivered = null,
    waiting = false,
    held = null,
    aside = null,
  }: {
    row?: QueuedMessage | null;
    chatKey?: string;
    delivered?: { text: string; after: string } | null;
    /** Item 522: a prompt waits on him in this chat — no process runs. */
    waiting?: boolean;
    /** Item 548 (Filament IV): no turn runs and the row waits — why. */
    held?: HeldWhy | null;
    /** Item 674's follow-up: a row of an aside's queue — it goes when the
     *  aside's answer ends; nothing reaches a running answer. Item 1039
     *  (asides mirror the main chat): its Send now stops the aside's
     *  answer (what arrived stays) and asks this next. */
    aside?: { busy: boolean; blocked: "engine" | null; joins?: boolean } | null;
  } = $props();
  /** Item 1281: ticks once a second while Send now is out for this row, for the line's seconds. */
  let nowTick = $state(0);
  $effect(() => {
    if (!row?.inject?.now) return;
    const t = setInterval(() => nowTick++, 1000);
    return () => clearInterval(t);
  });
  /** Item 1281: whole seconds since Send now went out for this row (`_tick`: read so the line re-reads each second). */
  function nowSecsOf(r: QueuedMessage | null, _tick: unknown): number | null {
    const at = r?.inject?.nowAt;
    return at === undefined ? null : Math.max(0, Math.floor((Date.now() - at) / 1000));
  }
  /** An aside row's state line and its tip (the aside box's own words). */
  const asideHead = $derived(
    !aside
      ? null
      : aside.busy && aside.joins && row?.inject?.now
        ? // Item 1281: Send now went out — the step is being cut; the seconds tick (with `wait`, once a second).
          { line: nowHead(null, nowSecsOf(row, nowTick)), tip: "Send now went out: Claude Code cuts the step it is in and reads this.\nA long tool step can take a few seconds to stop" }
      : aside.busy && aside.joins
        ? // Item 1273: a pinned aside's answer takes it as it runs, as the chat's turn does.
          { line: "goes into this answer at its next step", tip: "Sent into the running answer — Claude reads it at its next step; Send now cuts the step it is in and it reads this at once" }
        : aside.busy
        ? { line: "queued · sent when this answer ends", tip: "Not sent yet — this aside is not a Claude Code session of its own (ChatGPT, Gemini), so its answer takes nothing mid-way; it goes as the next question when this answer ends" }
        : // Item 1274: ~~a "waiting for its chat to be open" line~~ — an aside sends whatever chat is open.
          aside.blocked === "engine"
          ? { line: "queued · waiting — connect Claude Code", tip: "Not sent yet — an aside is answered by Claude Code" }
          : { line: "queued · waiting to send", tip: "Not sent yet" },
  );

  /** Items 548/549/547: the Filament IV look; Classic keeps 465's words. */
  const filament = $derived(!classic());
  /** The wrap-up Nightloom queued while he was away (item 548: its tag, as the tray row had). */
  const wrapUp = $derived(!!row && handoff.queuedId === row.id && handoff.chat !== null && handoff.chat === app.activeSessionId);

  const pending = $derived(row !== null);
  const st = $derived(row ? pendingState(row, waiting) : null);
  /** Item 536: what *Send now* does for this row, and why it is not handed in. */
  const plan = $derived(row && st ? bubblePlan(chatKey, row.id) : null);
  let working = $state(false);
  /**
   * Item 1039: what a handed-in row waits on — the main thread's open
   * calls and the seconds since he sent it, or that Claude is writing —
   * read once a second (a stream of short calls flips the line at most
   * that often, never on every event).
   */
  const shownAt = $derived(sentAtOf(row?.id ?? null));
  const readWait = (): MainWait | null => (pending ? mainWait(app.live?.segments, Date.now() - shownAt) : null);
  let wait = $state<MainWait | null>(untrack(readWait));
  $effect(() => {
    if (!pending) return;
    const t = setInterval(() => (wait = untrack(readWait)), 1000);
    return () => clearInterval(t);
  });
  /** Item 703: agents run beside the turn (Send now then cuts nothing). */
  const agents = $derived(pending && !aside ? agentsBeside().length > 0 : false);
  /** The aside's Send now (item 1039): what it would do, or why it cannot. */
  const asideSend = $derived(
    !aside ? null : aside.blocked === "engine" ? "An aside is answered by Claude Code — connect it to send" : null,
  );

  const images = $derived((row?.attachments ?? []).filter((a: Attachment) => a.kind === "image" && a.data).map((a) => ({ media_type: a.media_type, data: a.data! })));
  const documents = $derived(
    (row?.attachments ?? []).filter((a: Attachment) => a.kind === "document" && a.data).map((a) => ({ media_type: a.media_type, name: a.name, data: a.data! })),
  );

  /** Item 515: a file for Claude Code it carries, as a card by name. */
  const sending = $derived((row?.attachments ?? []).filter((a: Attachment) => a.kind === "file").map((a) => a.name));
  /**
   * Item 547: once *Send now* is pressed, the bubble's place is kept each
   * frame; when it leaves (the turn took it, or the stopped turn's next
   * message is it), that place is where the delivered bubble flies from.
   */
  let bubbleEl = $state<HTMLElement | null>(null);
  // Item 1311: ~~Jarvis only (`|| !filament`)~~ — Classic's Send now lands the same way.
  $effect(() => {
    if (!row) return;
    const qid = row.id;
    const text = row.text;
    const key = chatKey;
    if (!flying[qid]) return;
    let raf = 0;
    const loop = () => {
      const el = bubbleEl?.querySelector(".user-bubble") ?? bubbleEl;
      if (el?.isConnected) trackFlight(qid, text, el);
      raf = requestAnimationFrame(loop);
    };
    loop();
    return () => {
      cancelAnimationFrame(raf);
      // Read once the redraw has settled: a teardown can be this effect
      // re-running (the bubble stays and goes on tracking) or the bubble
      // leaving, and the row's removal may land in the same redraw.
      setTimeout(() => {
        const still = readDraft(key).queue.some((r) => r.id === qid && r.inject?.after === undefined);
        if (still && alive) return;
        flightLeft(qid, still, launchAt);
      }, 0);
    };
  });
  let alive = true;
  onDestroy(() => {
    alive = false;
    // Item 1084: the delivered bubble that replaces this one brightens from here.
    if (pending && row) noteLeft(row.text);
  });
  function lift(): void {
    // Item 1311: ~~`row && filament && …`~~ — Classic's Send now flies too.
    if (row && !reducedMotion()) flying[row.id] = true;
  }

  /**
   * Item 547, the landing: a delivered bubble (the turn took his message)
   * that is the one he pressed *Send now* on flies in from its waiting
   * place — backlog 194's ghost and thread, `sendMotion.fly`. Watched for
   * a few frames, since the waiting bubble and this one change in the same
   * redraw in either order. Reduced motion: nothing moves.
   */
  function landMid(node: HTMLElement, text: string) {
    let raf = 0;
    let tries = 0;
    let cancel: (() => void) | null = null;
    let dimmed = false;
    const look = () => {
      raf = 0;
      if (reducedMotion()) return;
      const m = takeMidLanding(text);
      const bubble = node.querySelector<HTMLElement>(".user-bubble") ?? node;
      if (m) {
        if (dimmed) {
          bubble.style.removeProperty("opacity");
          bubble.style.removeProperty("filter");
        }
        takeLeft(text);
        takeLaunch("chat");
        const w = window as unknown as { __sendMotionHold?: number };
        cancel = fly(node, bubble, { channel: "midturn", at: m.at, x: m.x, y: m.y, w: m.w, h: m.h }, typeof w.__sendMotionHold === "number" ? w.__sendMotionHold : null);
        return;
      }
      // Item 1286: the turn took it while its send flight was still on the way (a reply only waiting on a
      // background step reads it at once) — this bubble flies the rest of the way, thread and all, as it
      // would have landed on the waiting one.
      const h = takeHandOff(text);
      if (h) {
        if (dimmed) {
          bubble.style.removeProperty("opacity");
          bubble.style.removeProperty("filter");
        }
        takeLeft(text);
        const w = window as unknown as { __sendMotionHold?: number };
        cancel = fly(node, bubble, h.launch, typeof w.__sendMotionHold === "number" ? w.__sendMotionHold : null, h.elapsed);
        return;
      }
      // Item 1084: no flight (the turn took it by itself, not Send now) — it eases up from the waiting dim instead
      // of snapping bright. After a few frames, so a Send now's flight (noted in the same redraw) wins.
      // Held at the waiting dim meanwhile, so it never shows bright first.
      if (!dimmed && peekLeft(text)) {
        dimmed = true;
        bubble.style.opacity = "0.55";
        bubble.style.filter = "saturate(0.5)";
      }
      if (dimmed && tries >= 2 && takeLeft(text)) {
        bubble.style.removeProperty("opacity");
        bubble.style.removeProperty("filter");
        brighten(bubble);
        return;
      }
      if (++tries < 12) raf = requestAnimationFrame(look);
    };
    raf = requestAnimationFrame(look);
    return {
      destroy() {
        if (raf) cancelAnimationFrame(raf);
        cancel?.();
      },
    };
  }

  async function run(f: () => Promise<unknown>): Promise<void> {
    if (working) return;
    working = true;
    try {
      await f();
    } finally {
      working = false;
    }
  }
</script>

{#if filament}
<!-- Items 548 + 549 + 547 (Filament IV): a short state line (the long one
     is its tip), the words folded past six lines with "more", the actions
     as icons, and Send now flies the message into the turn. -->
<div
  class="midturn fil"
  class:pending
  data-midturn={pending ? "pending" : "delivered"}
  data-queue-id={row?.id}
  data-hand={plan?.why ?? undefined}
  data-held={held ?? undefined}
>
  <div class="mt-key">
    {#if pending && st}
      <span class="mt-mark" class:still={!!held} aria-hidden="true"></span>
      {#if asideHead}
        <span class="mt-state" data-state={held ? `held-${held}` : st} data-aside use:tip={asideHead.tip}>{asideHead.line}</span>
      {:else}
        <span class="mt-state" data-state={held ? `held-${held}` : st} use:tip={held ? heldTip(held) : plan ? waitTip(st, wait, plan.plan, plan.why, agents) : pendingLabel(st, wait)}>{pendingHead(st, held, wait, nowSecsOf(row, nowTick))}</span>
      {/if}
      {#if wrapUp}
        <span class="ns-chip mono" data-wrapup use:tip={"Put here by Nightloom: the window crossed this chat's hand-off mark while you were away. Cancel takes it back."}
          >wrap-up · queued while you were away</span
        >
      {/if}
    {:else if delivered}
      <span class="mt-state" use:tip={`The running turn took it ${delivered.after}.`}>sent mid-reply · {delivered.after}</span>
    {/if}
    <span class="ns-k">You</span>
  </div>
  {#if pending && row}
    <!-- Item 924: sent mid-reply, it flies from the box to here. -->
    <div class="mt-bubble" bind:this={bubbleEl} use:arriveFrom={{ channel: QUEUED_CHANNEL, bubble: ".user-bubble", handOff: row.text }}>
      <FoldText foldKey={`q:${row.id}`}>
        <Bubble text={row.text} {images} {documents} {sending} />
      </FoldText>
    </div>
  {:else}
    <div class="mt-bubble" use:landMid={delivered?.text ?? ""}>
      <Bubble text={delivered?.text ?? ""} {images} {documents} {sending} />
    </div>
  {/if}
  {#if pending && row && st}
    <div class="mt-actions" role="group" aria-label="this message is not sent yet">
      <!-- Item 925: no "Cancel message / Keep it" ask — Cancel goes at once;
           its toast's Undo puts the message back (his words: "it should
           jus delete it"). -->
        {#if held && !aside}
          <WaitAct
            icon="send"
            accent
            label="Send now"
            hint="send it as the next message"
            data-mt="send-held"
            disabled={working || !app.connection}
            onclick={() => {
              lift();
              void run(() => sendHeld(row!.id));
            }}
          />
        {/if}
        {#if !held && !aside && offersReply(st)}
          <WaitAct
            icon="send"
            accent
            label="Send now"
            hint="in place of an answer: Claude reads your message instead of waiting on the card above, and carries on from it"
            data-mt="send-reply"
            disabled={working}
            onclick={() => {
              lift();
              void run(() => sendAsReply(chatKey, row!.id));
            }}
          />
        {/if}
        {#if !held && !aside && plan && offersSendNow(st, plan.plan)}
          <!-- Item 1039: Claude Code's send now under the send icon, always
               full strength; no confirm, no toast of its own (blocker 2381). -->
          <WaitAct
            icon="send"
            accent
            label="Send now"
            hint={sendNowWhat(plan.plan, wait, agents).replace(/^Send now: /, "")}
            data-mt="send-now"
            data-plan={plan.plan}
            disabled={working}
            onclick={() => {
              lift();
              void run(() => sendNow(chatKey, row!.id));
            }}
          />
        {/if}
        {#if aside}
          <WaitAct
            icon="send"
            accent
            label="Send now"
            hint={asideSend ?? (aside.joins ? "into this answer at once: the step it is in is cut and it reads this; the answer goes on" : "stop this answer (what arrived stays) and ask this next")}
            data-mt="send-now"
            data-aside=""
            disabled={working || asideSend !== null}
            onclick={() => {
              lift();
              void run(() => asideSendNow(chatKey, row!.id));
            }}
          />
        {/if}
        {#if st !== "replying"}
          <WaitAct icon="pencil" label="Edit" hint="take it back into the message box to change it" data-mt="edit" disabled={working} onclick={() => void run(() => editPending(chatKey, row!.id))} />
          <WaitAct icon="x" label="Cancel" hint="do not send it (Undo in the toast brings it back)" data-mt="cancel" disabled={working} onclick={() => void run(() => cancelPending(chatKey, row!.id))} />
        {/if}
    </div>
  {/if}
</div>
{:else}
<div class="midturn" class:pending data-midturn={pending ? "pending" : "delivered"} data-queue-id={row?.id} data-hand={plan?.why ?? undefined}>
  <div class="mt-key">
    {#if pending && st}
      <span class="mt-mark" aria-hidden="true"></span>
      <span class="mt-state" data-state={st} use:tip={plan && !aside ? waitTip(st, wait, plan.plan, plan.why, agents) : null}>{aside && asideHead ? asideHead.line : pendingLabel(st, wait)}</span>
    {:else if delivered}
      <span class="mt-state" use:tip={`The running turn took it ${delivered.after}.`}>sent mid-reply · {delivered.after}</span>
    {/if}
    <span class="ns-k">You</span>
  </div>
  <!-- Item 1311: Classic's send flight as Jarvis's (item 1286): the waiting bubble hands a flight the turn took
       mid-way on, and the delivered one lands (Send now's flight, the hand-off, else the brighten from the dim).
       ~~one bubble with `active: pending`, the delivered one never moving~~ -->
  {#if pending && row}
    <div class="mt-bubble" bind:this={bubbleEl} use:arriveFrom={{ channel: QUEUED_CHANNEL, bubble: ".user-bubble", handOff: row.text }}>
      <Bubble text={row.text} {images} {documents} {sending} />
    </div>
  {:else}
    <div class="mt-bubble" use:landMid={delivered?.text ?? ""}>
      <Bubble text={delivered?.text ?? ""} {images} {documents} {sending} />
    </div>
  {/if}
  {#if pending && row && st}
    <div class="mt-actions" role="group" aria-label="this message is not sent yet">
      <!-- Item 925: no "Cancel message / Keep it" ask — Cancel goes at once;
           its toast's Undo puts the message back (his words: "it should
           jus delete it"). -->
        {#if !aside && offersReply(st)}
          <button
            class="ns-btn small"
            data-mt="send-reply"
            disabled={working}
            use:tip={"Send this now, in place of an answer: Claude reads your message instead of waiting on the card above, and carries on from it."}
            onclick={() => {
              lift();
              void run(() => sendAsReply(chatKey, row!.id));
            }}>Send now</button
          >
        {/if}
        {#if !aside && plan && offersSendNow(st, plan.plan)}
          <button
            class="ns-btn small"
            data-mt="send-now"
            data-plan={plan.plan}
            disabled={working}
            use:tip={waitTip(st, wait, plan.plan, plan.why, agents)}
            onclick={() => {
              lift();
              void run(() => sendNow(chatKey, row!.id));
            }}>Send now</button
          >
        {/if}
        {#if aside}
          <button
            class="ns-btn small"
            data-mt="send-now"
            data-aside=""
            disabled={working || asideSend !== null}
            use:tip={asideSend ?? (aside.joins ? "Into this answer at once: the step it is in is cut and it reads this; the answer goes on" : "Stop this answer (what arrived stays) and ask this next")}
            onclick={() => {
              lift();
              void run(() => asideSendNow(chatKey, row!.id));
            }}>Send now</button
          >
        {/if}
        {#if st !== "replying"}
        <button class="ns-btn ghost small" data-mt="edit" disabled={working} use:tip={"Take it back into the message box to change it"} onclick={() => void run(() => editPending(chatKey, row!.id))}>Edit</button>
        <button class="ns-btn ghost small" data-mt="cancel" disabled={working} use:tip={"Do not send it (Undo in the toast brings it back)"} onclick={() => void run(() => cancelPending(chatKey, row!.id))}>Cancel</button>
        {/if}
    </div>
  {/if}
</div>
{/if}

<style>
  .midturn {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 6px;
    margin: 14px 0;
  }
  /* Item 478: taken by the turn, it is drawn inside the reply (640 px at
     most), but sits where his own messages sit — the right edge of the
     turns' column (`.inner`, the transcript's `turns` container), not the
     reply's. Only where that container is; elsewhere it keeps the reply's. */
  @container turns (min-width: 0px) {
    .midturn:not(.pending) {
      width: 100cqw;
    }
  }
  .mt-key {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .mt-state {
    font-size: 11.5px;
    color: var(--dim);
  }
  .pending .mt-bubble {
    opacity: 0.55;
    filter: saturate(0.5);
  }
  .pending .mt-bubble :global(.user-bubble) {
    border: 1px dashed var(--line2, var(--line));
  }
  .mt-mark {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.5px solid var(--dim);
    border-top-color: transparent;
    animation: mt-spin 900ms linear infinite;
  }
  @media (prefers-reduced-motion: reduce) {
    .mt-mark {
      animation: none;
      border-top-color: var(--dim);
      border-style: dotted;
    }
  }
  @keyframes mt-spin {
    to {
      transform: rotate(360deg);
    }
  }
  .mt-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    align-items: center;
    gap: 6px;
  }
  /* Item 549: the icon row sits tight under the bubble. */
  .fil .mt-actions {
    gap: 2px;
  }
  .fil .mt-bubble {
    max-width: 100%;
    min-width: 0;
  }
  /* The greying is the bubble's, not its "more" (which stays readable). */
  .fil.pending .mt-bubble {
    opacity: 1;
    filter: none;
  }
  .fil.pending .mt-bubble :global(.user-bubble) {
    opacity: 0.55;
    filter: saturate(0.5);
  }
  /* A held row waits on him, not on a turn: a still ring, not a spinner. */
  .mt-mark.still {
    animation: none;
    border-top-color: var(--dim);
    border-style: dotted;
  }
</style>
