<script lang="ts">
  import UserWords from "../lib/UserWords.svelte";
  import { quoteNeedsRender, splitQuotes } from "../lib/replyQuote.svelte";
  import { renderReply } from "../lib/markdown";

  /**
   * Item 1158: his sent message on the phone, with the quotes a Reply or a comment left (runs of `> ` lines) drawn as
   * quotes, as the Mac's bubble does (`UserBubble.svelte`, item 1142). The words are exactly the Mac's: the quote
   * without its `> `, his own lines as typed. The look is backgrounds and an inset shadow only, so no text or element
   * is added and a selection or copy gives what it gave before; Copy in the message menu reads the message's source.
   */
  let { text }: { text: string } = $props();
</script>

{#each splitQuotes(text) as seg, k (k)}{#if seg.kind === "quote" && quoteNeedsRender(seg.text)}<blockquote class="pq markdown rendered">{@html renderReply(seg.text)}</blockquote>{:else if seg.kind === "quote"}<blockquote class="pq">{seg.text}</blockquote>{:else}<UserWords text={seg.text} links />{/if}{/each}

<style>
  .pq {
    margin: 0.4rem 0;
    padding: 0.3rem 0.7rem 0.3rem 0.85rem;
    border-left: 3px solid var(--accent, #ffb454);
    color: var(--ink2, #b9c2cd);
    font-size: 0.95em;
  }
  .pq.rendered {
    white-space: normal;
  }
  .pq.rendered :global(p) {
    margin: 0.2em 0;
  }
  .pq.rendered :global(.katex-display) {
    margin: 0.3em 0;
  }
  /* The Jarvis look of 1142: the rail with a tick at its top and foot, on an accent wash that fades to the right. */
  :global(:where(:root:not([data-layout="classic"]))) .pq {
    border-left: 0;
    border-radius: 0 var(--r1, 6px) var(--r1, 6px) 0;
    background:
      linear-gradient(var(--accent), var(--accent)) top left / 7px 1.5px no-repeat,
      linear-gradient(var(--accent), var(--accent)) bottom left / 7px 1.5px no-repeat,
      linear-gradient(90deg, color-mix(in srgb, var(--accent) 10%, transparent), color-mix(in srgb, var(--accent) 2%, transparent) 75%);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .pq + :global(*) {
    margin-top: 0.15rem;
  }
</style>
