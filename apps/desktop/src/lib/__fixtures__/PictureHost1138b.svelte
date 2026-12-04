<script lang="ts">
  // Item 1138b test host: the ReplyMedia shape, which is what broke 1138's close — `{#if big}`, props read through
  // `big` (`from={big.from}`), an actions snippet that clears `big` ("Open as a tab"), onclose clears `big`.
  import PictureViewer from "../PictureViewer.svelte";
  import type { PictureFrom } from "../pictureMotion";
  let { src, from }: { src: string; from?: PictureFrom } = $props();
  let big = $state<{ url: string; c: { path: string; written: string }; from?: PictureFrom } | null>(null);
  export function open(): void {
    big = { url: src, c: { path: "/tmp/pic.svg", written: "pic.svg" }, from };
  }
  export function isOpen(): boolean {
    return big !== null;
  }
</script>

{#if big}
  {@const p = big.c.path}
  <PictureViewer src={big.url} alt={big.c.written} label={big.c.written} svg={/\.svg$/i.test(p)} from={big.from} onclose={() => (big = null)}>
    {#snippet actions()}
      <button
        class="ns-btn small"
        onclick={(e) => {
          e.stopPropagation();
          big = null;
        }}>Open as a tab</button
      >
    {/snippet}
  </PictureViewer>
{/if}
