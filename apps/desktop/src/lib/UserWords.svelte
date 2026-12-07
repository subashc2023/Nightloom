<script lang="ts">
  import MathText from "./MathText.svelte";
  import { renderReply } from "./markdown";
  import { splitTables } from "./userTables";

  /**
   * Item 1210: his own words (outside quotes and code), as every surface that draws his sent message draws them —
   * the Mac's bubble in both looks (main chat and asides: one `UserBubble`) and the phone's (`PhoneUserText`).
   * A Markdown table is drawn as a table (the reply's `.markdown` table rules); the rest is `MathText`.
   */
  let { text, links = false }: { text: string; links?: boolean } = $props();
  const parts = $derived(splitTables(text));
</script>

{#each parts as part, i (i)}{#if part.kind === "table"}<div class="user-table markdown rendered" data-user-table>{@html renderReply(part.text)}</div>{:else}<MathText text={part.text} {links} />{/if}{/each}

<style>
  .user-table {
    white-space: normal;
    margin: 0.35rem 0;
    max-width: 100%;
    overflow-x: auto;
  }
  .user-table :global(table) {
    margin: 0;
  }
</style>
