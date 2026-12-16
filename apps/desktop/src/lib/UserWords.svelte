<script lang="ts">
  import MathText from "./MathText.svelte";
  import { renderReply } from "./markdown";
  import { splitTables } from "./userTables";
  import SheetProposal from "./SheetProposal.svelte";
  import { parseProposal } from "./sheetEdits";

  /**
   * Item 1210: his own words (outside quotes and code), as every surface that draws his sent message draws them —
   * the Mac's bubble in both looks (main chat and asides: one `UserBubble`) and the phone's (`PhoneUserText`).
   * A Markdown table is drawn as a table (the reply's `.markdown` table rules); the rest is `MathText`.
   */
  let { text, links = false }: { text: string; links?: boolean } = $props();
  // Item 1321: a sheet card's proposal draws as its change card; his note after it, as words.
  const prop = $derived(parseProposal(text));
  const parts = $derived(splitTables(prop ? prop.note : text));
</script>

{#if prop}<SheetProposal p={prop} />{/if}{#each parts as part, i (i)}{#if part.kind === "table"}<div class="user-table markdown rendered" data-user-table>{@html renderReply(part.text)}</div>{:else}<MathText text={part.text} {links} />{/if}{/each}

<style>
  .user-table {
    white-space: normal;
    margin: 0.35rem 0;
    max-width: 100%;
    overflow-x: auto;
  }
  .user-table :global(table) {
    margin: 0;
    border-collapse: collapse;
  }
  /* The reply's cell rules (app.css `.markdown th/td`), here too for the phone page, which does not load app.css. A
     word breaks only when it cannot fit a line alone (never "Submitt/ed"); a table too wide scrolls. */
  .user-table :global(:is(th, td)) {
    border: 1px solid var(--border, var(--line2, #3a3f47));
    padding: 0.35em 0.65em;
    word-break: normal;
    overflow-wrap: break-word;
    vertical-align: top;
  }
</style>
