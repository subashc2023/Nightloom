<script lang="ts">
  /**
   * Item 1173 (his pick B3, blocker 2476): in Model's view, the Summary the model started from at the live compaction,
   * drawn on Home's Steps rail — Home's panel (homeStage/Panel.svelte), each section a node that opens on its own
   * (stage.css `.sp-*`), the text rendered as the chat renders markdown (renderReply into `.md-block`), never raw `##`.
   * Buttons are Home's glass buttons (`.jb`, Btn.svelte); his own words wear his sent bubble's edge. Folds kept per chat.
   */
  import "./homeStage/stage.css";
  import Panel from "./homeStage/Panel.svelte";
  import Btn from "./homeStage/Btn.svelte";
  import Icon from "./Icon.svelte";
  import { renderReply } from "./markdown";
  import { clock, kTokens } from "./home";
  import { sectionOpen, setView, summarySections, toggleSection } from "./fullHistory.svelte";

  let {
    brief,
    at,
    chat,
    undo = null,
    undoBusy = false,
    undoTipText = "",
    phone = false,
  }: { brief: string; at: string; chat: string | null; undo?: (() => void) | null; undoBusy?: boolean; undoTipText?: string; phone?: boolean } = $props();

  const size = $derived(kTokens(Math.round(brief.length / 4)));
  const sections = $derived(summarySections(brief));
</script>

<div class="cs" class:phone data-compact-summary>
  <Panel title="Summary" sub={`${size} · compacted ${clock(at)} · ${sections.length} sections`}>
    {#snippet tools()}
      {#if undo}<Btn small icon="revert" disabled={undoBusy} tip={undoTipText || "Go back to the full chat\nThe summary stays on disk"} onclick={() => undo?.()}>Undo</Btn>{/if}
      <Btn small icon="full" tip={"Every turn, the earlier ones too\nAll kept in the chat's log"} onclick={() => setView(chat, "whole")}>Show whole chat</Btn>
    {/snippet}
    <div class="cs-rail">
      {#each sections as s, i (i)}
        {@const isOpen = sectionOpen(chat, at, i)}
        <div class="sp-row" class:you={s.his} class:isopen={isOpen} style:animation-delay={`${i * 40}ms`}>
          <i class="sp-node"><Icon name={s.his ? "person" : i === 0 ? "spark" : "check"} size={8} /></i>
          <button class="sp-head" aria-expanded={isOpen} onclick={() => toggleSection(chat, at, i)}>
            <span class="sp-title">{s.title}</span>
            <span class="sp-ms">{s.items}</span>
            <span class="h9-chev self">▸</span>
          </button>
          {#if isOpen}<div class="h9-detail cs-sec md-block">{@html renderReply(s.body)}</div>{/if}
        </div>
      {/each}
    </div>
  </Panel>
</div>

<style>
  /* Every rule names the widget it copies. The card's place under the divider: ChatDividers.svelte `.ho-brief`. */
  .cs {
    margin: -4px 0 14px;
    /* Home's Steps rail outside Home: the stage's `--home` trio (stage.css:5), lit in the accent so the rail reads as
       this chat's, not Home's violet. */
    --home: var(--accent);
    --home-soft: color-mix(in srgb, var(--home) 14%, transparent);
    --home-glow: 0 0 8px color-mix(in srgb, var(--home) 70%, transparent);
  }
  .cs :global(.h9-ph) {
    flex-wrap: wrap;
  }
  /* A section's head keeps Steps' hover (stage.css `.sp-head:hover`, the well); its press is `.ns-btn:active` (app.css). */
  .cs-rail :global(.sp-head) {
    transition:
      background-color 120ms,
      border-color 120ms,
      transform 80ms ease-out;
  }
  .cs-rail :global(.sp-head:active) {
    transform: translateY(0.5px) scale(0.985);
    transition-duration: 40ms;
  }
  /* His rows wear his sent bubble (UserBubble.svelte `.user-bubble`): the raised fill, the control edge, his accent down
     the right side with the corners squared there. */
  .cs-rail :global(.sp-row.you > .sp-head) {
    background: var(--raised);
    border: 1px solid var(--line2);
    border-right: 2px solid var(--accent);
    border-radius: var(--r1) 2px 2px var(--r1);
  }
  .cs-rail :global(.sp-row.you > .sp-head:hover) {
    background: var(--well2);
  }
  .cs-rail {
    padding: 4px 4px 6px 2px;
  }
  /* An opened section: Home's `.sp .h9-detail` (stage.css:309) as one block of markdown; tall ones scroll at the
     divider brief's cap (ChatDividers.svelte `.ho-brief`, 22rem). */
  .cs-sec {
    display: block;
    margin: 2px 6px 6px 6px;
    border-left-color: var(--home);
    color: var(--ink2);
    font-size: 12.5px;
    max-height: 22rem;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
  }
  .phone .cs-sec {
    max-height: 18rem;
  }
</style>
