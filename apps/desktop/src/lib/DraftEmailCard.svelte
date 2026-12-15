<script lang="ts">
  /**
   * Item 1259 — an email the model drafted for him, as a card in the reply: his pick G3 "Bus terminal" (blocker
   * 2632, 2026-12-14), from the design rounds' harness (w-1259e 0743ce5d), with his two changes: the Send key at the
   * composer Send's height and normal button proportions, and the version marker travelling in 300 ms.
   *
   * The ground is round 2's F · Lit edge (the lit top-left corner and top edge, "by far the best"); versions are
   * stations on the reticle's data bus, a packet travels to the one he picks with a lit tile gliding behind it; the
   * fields take F's blue ring, and hover never outranks focus or the picked state (round 3's root fix). Send sits at
   * the end of a dashed data line from the other buttons, on a diamond node. Styles: `draftEmailCard.css`; actions:
   * `DraftEmailActs`; state and his kept words: `draftEmailState.svelte.ts`.
   */
  import { onMount, tick } from "svelte";
  import { slide, fly } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import AskLock from "./AskLock.svelte";
  import DraftEmailActs from "./DraftEmailActs.svelte";
  import { fitToText } from "./boxGrow";
  import { tip } from "./tip";
  import type { DraftEmail } from "./draftEmail";
  import { makeDraftCard, type DraftDeps } from "./draftEmailState.svelte";
  import "./draftEmailCard.css";

  let { draft, key, deps, holdMs }: { draft: DraftEmail; key: string; deps: DraftDeps; holdMs?: number } = $props();
  // svelte-ignore state_referenced_locally
  const card = makeDraftCard(
    () => draft,
    () => key,
    () => deps,
    holdMs,
  );
  // The accounts are read once the draft is whole (a streaming draft has no actions yet).
  let asked = false;
  $effect(() => {
    if (draft.partial || asked) return;
    asked = true;
    void card.loadAccounts();
  });

  // The fold, kept per draft with the chat's view state (practices §7).
  const FOLD = $derived(`nightloom.draftEmailFold.${key}`);
  let open = $state(true);
  onMount(() => {
    try {
      open = localStorage.getItem(FOLD) !== "0";
    } catch {
      /* no storage: open */
    }
  });
  let opened = $state(0); // bumps on every unfold: replays the open motion
  const toggle = () => {
    open = !open;
    if (open) opened++;
    try {
      localStorage.setItem(FOLD, open ? "1" : "0");
    } catch {
      /* kept for this run */
    }
  };

  let box = $state<HTMLTextAreaElement | null>(null);
  const fit = () => box && fitToText(box, 520);
  $effect(() => {
    void card.v;
    void open;
    queueMicrotask(fit);
  });
  const multi = $derived(draft.versions.length > 1);
  const words = (i: number) => card.body(i).trim().split(/\s+/).filter(Boolean).length;

  // The packet and its lit tile sit under the chosen version: measured, then they glide.
  let pick = $state<HTMLElement | null>(null);
  let mark = $state({ x: 0, w: 0, ready: false });
  const measure = () => {
    const on = pick?.querySelector<HTMLElement>(".on");
    if (!pick || !on) return;
    mark = { x: on.offsetLeft, w: on.offsetWidth, ready: true };
  };
  $effect(() => {
    void card.v;
    void open;
    void tick().then(measure);
  });
  onMount(() => {
    const ro = new ResizeObserver(measure);
    if (pick) ro.observe(pick);
    return () => ro.disconnect();
  });
</script>

<div class="de-card dcr" class:partial={draft.partial} class:sent={card.sent} class:folded={!open} role="group" aria-label="Email draft: {card.subject || 'no subject'}">
  <AskLock header=".dcr-title" />
  <button type="button" class="dcr-head" onclick={toggle} aria-expanded={open} use:tip={open ? "Fold the draft smaller" : "Open the draft"}>
    <span class="dcr-mark"><Icon name="mail" size={11} /></span>
    <span class="dcr-title">Email draft</span>
    {#if draft.partial}<span class="dcr-st live">writing…</span>{:else if card.sent}<span class="dcr-pill done">sent</span>{:else if card.edited()}<span class="dcr-pill">edited</span>{/if}
    <span class="dcr-sum">{#if !open}{card.subject || "(no subject)"}{" · "}{card.to || "no address"}{#if multi}{" · "}{draft.versions[card.v]?.label}{/if}{/if}</span>
    <span class="dcr-st">{words(card.v)} words{#if multi}{" · "}{draft.versions.length} versions{/if}</span>
    <span class="dcr-chev" class:open><Icon name="chevr" size={11} /></span>
  </button>
  {#if open}
    <div class="dcr-in" transition:slide={{ duration: 240 }}>
      {#key opened}<i class="dcr-sweep" aria-hidden="true"></i>{/key}
      {#if multi}
        <div class="pk-bus" role="tablist" aria-label="Versions" bind:this={pick}>
          <i class="pk-line" aria-hidden="true"></i>
          <i class="pk-glide" class:ready={mark.ready} style:transform="translateX({mark.x}px)" style:width="{mark.w}px" aria-hidden="true"></i>
          <i class="pk-packet" class:ready={mark.ready} style:transform="translateX({mark.x}px)" style:width="{mark.w}px" aria-hidden="true"></i>
          {#each draft.versions as ver, i (i)}
            <button type="button" role="tab" class="pk-stn" class:on={card.v === i} aria-selected={card.v === i} disabled={card.locked} onclick={() => (card.v = i)}>
              <span class="pk-lab"><b>{String.fromCharCode(65 + i)}</b>{ver.label}{#if card.edited(i)}<i class="pk-ed" use:tip={"Edited"}></i>{/if}<em class="pk-w">{words(i)}w</em></span>
              <i class="pk-node" aria-hidden="true"></i>
            </button>
          {/each}
        </div>
      {/if}
      <div class="dcr-fields">
        {#if card.accounts && card.accounts.length > 1}
          <label class="dcr-f" in:fly={{ y: 4, duration: 200, delay: 20 }}
            ><span class="dcr-h">From</span><select class="dcr-from" value={card.account?.connector} disabled={card.locked || !!draft.partial} onchange={(e) => (card.from = e.currentTarget.value)}
              >{#each card.accounts as a (a.connector)}<option value={a.connector}>{a.label}</option>{/each}</select
            ></label
          >
        {:else if card.account}
          <div class="dcr-f"><span class="dcr-h">From</span><span class="dcr-fromone">{card.account.label}</span></div>
        {/if}
        <label class="dcr-f" in:fly={{ y: 4, duration: 200, delay: 40 }}><span class="dcr-h">To</span><input type="text" value={card.to} placeholder="who gets it — an address" disabled={card.locked || !!draft.partial} oninput={(e) => (card.to = e.currentTarget.value)} /></label>
        {#if card.cc}<label class="dcr-f" in:fly={{ y: 4, duration: 200, delay: 70 }}><span class="dcr-h">Cc</span><input type="text" value={card.cc} disabled={card.locked || !!draft.partial} oninput={(e) => (card.cc = e.currentTarget.value)} /></label>{/if}
        <label class="dcr-f" in:fly={{ y: 4, duration: 200, delay: 100 }}><span class="dcr-h">Subject</span><input class="dcr-subj" type="text" value={card.subject} placeholder="(no subject)" disabled={card.locked || !!draft.partial} oninput={(e) => (card.subject = e.currentTarget.value)} /></label>
      </div>
      <div class="dcr-bodywrap">
        <textarea class="dcr-body" bind:this={box} value={card.body()} disabled={card.locked || draft.partial} spellcheck="true" aria-label="Body" oninput={(e) => (card.setBody(e.currentTarget.value), fit())}></textarea>
        {#if card.edited()}<button type="button" class="dcr-reset" onclick={() => card.reset()} use:tip={"Put Claude's words back for this version (your edit goes)"}>Claude's text</button>{/if}
      </div>
      <DraftEmailActs {card} />
    </div>
  {/if}
</div>
