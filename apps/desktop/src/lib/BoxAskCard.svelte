<script lang="ts">
  /**
   * Item 1154's card inside a reply's `<ask>` box (`askCardMount`), with item 1151's Add to reply when a message
   * box takes it (`onstage`, the transcript's or Home's stage). Staged, the card's place shows one quiet line,
   * as under the transcript (`TurnAskHost`): "Answer added to your reply · change"; × on the chip brings the card
   * back by itself (the line reads the staged store).
   */
  import TurnAsk, { seedAskDraft } from "./TurnAsk.svelte";
  import { stagedFor, unstage } from "./stagedAnswers.svelte";
  import { tip } from "./tip";
  import type { Ask } from "./askTag";

  let {
    ask,
    idBase,
    note,
    sending,
    whose,
    onsend,
    ondismiss,
    onstage,
  }: {
    ask: Ask;
    idBase: string;
    note: string;
    sending: boolean;
    /** Whose question, when a message box takes Add to reply here; else null (no Add to reply). */
    whose: string | null;
    onsend: (answer: string) => void;
    ondismiss: () => void;
    onstage?: (answer: string, held: { picks: string[]; other: string; notes: Record<string, string> }) => void;
  } = $props();

  const stagedHere = $derived(whose ? stagedFor(whose, -1, ask.question) : null);
  function change(): void {
    const s = stagedHere;
    if (!s) return;
    const a = unstage(s.key, s.a.id, false);
    if (a) seedAskDraft(idBase, a);
  }
</script>

{#if stagedHere}
  <div class="ta-dismissed" data-staged="1">
    <span class="ta-d-words">Answer added to your reply</span>
    <span class="ta-d-dot" aria-hidden="true">·</span>
    <button type="button" class="ta-d-show" use:tip={"Change the answer\nIt leaves your reply until you add it again"} onclick={change}>change</button>
  </div>
{:else}
  <TurnAsk {ask} {idBase} {note} {sending} {onsend} {ondismiss} {onstage} />
{/if}

<style>
  /* As TurnAskHost's staged line (item 1151). */
  .ta-dismissed {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 10px 0 4px;
    font-size: 12px;
    color: var(--dim);
  }
  .ta-d-show {
    font: inherit;
    padding: 2px 8px;
    border: 1px solid var(--line2);
    border-radius: 999px;
    background: transparent;
    color: var(--ink2);
    cursor: pointer;
    transition:
      background 120ms ease,
      border-color 120ms ease,
      color 120ms ease;
  }
  .ta-d-show:hover {
    background: var(--well);
    color: var(--ink);
  }
  .ta-d-show:active {
    transform: translateY(1px);
  }
  .ta-d-show:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-dismissed {
    font: 11px var(--mono);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-d-show:hover {
    color: var(--accent-ink);
    border-color: color-mix(in srgb, var(--accent) 50%, var(--line2));
  }
</style>
