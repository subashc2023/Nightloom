<script lang="ts">
  // Pictures and video a reply names, under its text (item 820): a plot a
  // chat saved shows here without him opening anything. Every picture —
  // an SVG included — is drawn by <img> (an SVG from a data: URL, the rest
  // from a blob URL; replyMediaStore says why), never as markup
  // in the page, so an SVG's scripts never run; a video is a player with
  // controls. A click on a picture shows it full size over the window
  // (PictureViewer, item 885); Esc, Close or a click outside it closes it. The Mac and the phone share this component;
  // the loader behind `mediaState` is each one's own.
  import { tip } from "./tip";
  import { fmtSize } from "./cards";
  import type { MediaCandidate } from "./replyMedia";
  import { forgetMedia, mediaState } from "./replyMediaStore.svelte";
  // Item 879: a transparent picture with dark ink sits on white paper (the SVGs here already do).
  import { paperIfDarkInk } from "./rasterBacking";
  // Item 885: full size is the shared viewer — a click on the picture zooms there, pinch zooms, only outside/Esc/Close leaves.
  import PictureViewer from "./PictureViewer.svelte";
  import { fromOf, type PictureFrom } from "./pictureMotion";

  let {
    items,
    chat,
    label = (c: MediaCandidate) => c.written,
    onopen,
    inline = false,
  }: {
    items: MediaCandidate[];
    /** Item 875: drawn where the reply placed it (one picture, inside the text), not in the strip under it. */
    inline?: boolean;
    chat: string | null;
    label?: (c: MediaCandidate) => string;
    /** Open the file as a tab (the Mac); absent on the phone. */
    onopen?: (path: string, e?: MouseEvent) => void;
  } = $props();

  const rows = $derived(items.map((c) => ({ c, s: mediaState(c.path, chat) })));
  // A bare path that is not there, or that the Mac would not read, is just
  // text in the reply; only a markdown image says it meant to be shown.
  const shown = $derived(rows.filter(({ c, s }) => s.status !== "failed" || c.explicit));
  // Item 1138: `from`, the thumbnail clicked, so the viewer grows out of it.
  let big = $state<{ url: string; c: MediaCandidate; from?: PictureFrom } | null>(null);

  const nameOf = (p: string) => p.slice(p.lastIndexOf("/") + 1);
</script>

{#if shown.length > 0}
  <div class="rm-strip" class:inline data-reply-media={inline ? "inline" : "strip"}>
    {#each shown as { c, s } (c.path)}
      <figure class="rm-item" class:svg={/\.svg$/i.test(c.path)}>
        {#if s.status === "loading"}
          <div class="rm-wait">Loading {nameOf(c.written)}…</div>
        {:else if s.status === "done" && s.kind === "image"}
          <button class="rm-thumb" use:tip={"Click to see it full size"} aria-label={`Show ${nameOf(c.written)} full size`} onclick={(e) => (big = { url: s.url, c, from: fromOf(e.currentTarget) })}>
            <img src={s.url} alt={label(c)} loading="lazy" decoding="async" use:paperIfDarkInk />
          </button>
        {:else if s.status === "done"}
          <!-- svelte-ignore a11y_media_has_caption -->
          <video class="rm-video" src={s.url} controls preload="metadata" playsinline></video>
        {:else if s.status === "big"}
          <div class="rm-line">{nameOf(c.written)} is {fmtSize(s.size)} — too large to show here.</div>
        {:else if s.status === "failed"}
          <div class="rm-line">
            {nameOf(c.written)}: {s.message}
            <button class="ns-btn ghost small" onclick={() => forgetMedia(c.path, chat)}>Retry</button>
          </div>
        {/if}
        {#if s.status === "done" || s.status === "big"}
          <figcaption class="rm-cap">
            <span class="rm-name" use:tip={c.path}>{label(c)}</span>
            <span class="rm-size">{fmtSize(s.size)}</span>
            {#if onopen}
              <button class="ns-btn ghost small" use:tip={"Open as a tab here — ⌘-click opens it with its application"} onclick={(e) => onopen?.(c.path, e)}>Open</button>
            {/if}
          </figcaption>
        {/if}
      </figure>
    {/each}
  </div>
{/if}

{#if big}
  {@const p = big.c.path}
  <PictureViewer src={big.url} alt={label(big.c)} label={label(big.c)} svg={/\.svg$/i.test(p)} from={big.from} onclose={() => (big = null)}>
    {#snippet actions()}
      {#if onopen}
        <button
          class="ns-btn small"
          onclick={(e) => {
            e.stopPropagation();
            big = null;
            onopen?.(p, e);
          }}>Open as a tab</button
        >
      {/if}
    {/snippet}
  </PictureViewer>
{/if}

<style>
  .rm-strip {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    margin: 6px 0 10px;
  }
  /* Item 875: in place, inside the reply's paragraph. */
  .rm-strip.inline {
    margin: 6px 0;
  }
  .rm-item {
    margin: 0;
    max-width: min(100%, 640px);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .rm-thumb {
    padding: 0;
    border: 1px solid var(--line2, var(--border));
    border-radius: 8px;
    background: var(--well, var(--bg));
    overflow: hidden;
    cursor: zoom-in;
    line-height: 0;
    max-width: 100%;
  }
  /* A plot's SVG is usually drawn on no background at all: on the dark
     look its black axes would vanish, so it sits on paper. */
  .rm-item.svg .rm-thumb {
    background: #fff;
  }
  .rm-thumb:hover {
    border-color: var(--accent);
  }
  .rm-thumb img {
    display: block;
    max-width: 100%;
    max-height: 360px;
    object-fit: contain;
  }
  .rm-video {
    display: block;
    max-width: 100%;
    max-height: 360px;
    border-radius: 8px;
    border: 1px solid var(--line2, var(--border));
    background: black;
  }
  .rm-cap {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 0.75rem;
    color: var(--dim);
    min-width: 0;
  }
  .rm-name {
    font-family: var(--mono, ui-monospace, monospace);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  /* Item 1141: Jarvis's dress for a reply's picture, as for a drawn block (diagramBlock.css): four corner brackets
     that lock on when the picture is shown and glow under the pointer — one layer over the picture, drawn by
     gradients, so nothing is added to the page's text or to a click — the frame lit in the accent on hover, a press
     dip, the caption as a mono read-out. Mac and phone; Classic keeps the rules above. */
  :global(:where(:root:not([data-layout="classic"]))) .rm-thumb {
    position: relative;
    border-radius: var(--r2, 8px);
    transition:
      border-color 160ms ease,
      box-shadow 180ms ease,
      transform 100ms ease;
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-thumb::after {
    --bk: var(--bracket, var(--accent));
    content: "";
    position: absolute;
    inset: 4px;
    pointer-events: none;
    background:
      linear-gradient(var(--bk), var(--bk)) top left / 12px 1.5px no-repeat,
      linear-gradient(var(--bk), var(--bk)) top left / 1.5px 12px no-repeat,
      linear-gradient(var(--bk), var(--bk)) top right / 12px 1.5px no-repeat,
      linear-gradient(var(--bk), var(--bk)) top right / 1.5px 12px no-repeat,
      linear-gradient(var(--bk), var(--bk)) bottom left / 12px 1.5px no-repeat,
      linear-gradient(var(--bk), var(--bk)) bottom left / 1.5px 12px no-repeat,
      linear-gradient(var(--bk), var(--bk)) bottom right / 12px 1.5px no-repeat,
      linear-gradient(var(--bk), var(--bk)) bottom right / 1.5px 12px no-repeat;
    opacity: 0.85;
    animation: rm-lock 420ms cubic-bezier(0.2, 0.9, 0.25, 1.25) both;
    transition:
      opacity 160ms ease,
      filter 180ms ease;
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-thumb:hover {
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 22%, transparent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-thumb:hover::after {
    opacity: 1;
    filter: drop-shadow(0 0 3px var(--accent));
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-thumb:active {
    transform: scale(0.99);
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-thumb:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-thumb img {
    animation: rm-reveal 380ms ease-out both;
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-video {
    border-radius: var(--r2, 8px);
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-cap {
    gap: 7px;
    padding-left: 2px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-cap::before {
    content: "";
    flex: none;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: var(--glow-accent, 0 0 6px var(--accent));
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-name {
    font-size: 11px;
    color: var(--ink2, var(--dim));
  }
  :global(:where(:root:not([data-layout="classic"]))) .rm-size {
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 10px;
    letter-spacing: 0.06em;
  }
  @keyframes rm-lock {
    from {
      inset: -6px;
      opacity: 0;
    }
  }
  @keyframes rm-reveal {
    from {
      clip-path: inset(0 0 100% 0);
      opacity: 0.4;
    }
    to {
      clip-path: inset(0 0 0 0);
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .rm-thumb,
    .rm-thumb::after,
    .rm-thumb img {
      animation: none !important;
      transition: none !important;
    }
  }
  .rm-wait,
  .rm-line {
    font-size: 0.75rem;
    color: var(--dim);
    display: flex;
    align-items: center;
    gap: 8px;
  }
</style>
