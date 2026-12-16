<script lang="ts">
  // A picture full size over the whole window (item 885; was each caller's own
  // overlay — the reply picture strip 820/875 on the Mac and the phone, and a
  // tool result's images 434). A click ON the picture zooms in on that spot and
  // a second click goes back to fit; a pinch zooms around the fingers; zoomed, a
  // drag or a two-finger scroll pans. Only a click outside the picture, Esc or
  // Close leaves. The zoom is `zoomable` (pictureZoomAction.ts); each opening
  // starts at fit.
  import type { Snippet } from "svelte";
  import { imeEscape, layerAbove, openLayer } from "./escapeLayers";
  import { zoomable } from "./pictureZoomAction";
  import { keyCloses } from "./pictureZoom";
  // Item 879: a transparent picture with dark ink sits on white paper.
  import { paperIfDarkInk } from "./rasterBacking";
  // Item 1138: a short open/close motion out of (and back into) the clicked picture. Item 1138b: the close plays on a
  // stand-in (`pvClose`) — the viewer itself goes at once, so closing never waits on the motion.
  import { pvClose, pvLayer, pvStage, type PictureFrom } from "./pictureMotion";

  let {
    src,
    alt,
    label,
    svg = false,
    onclose,
    actions,
    from,
  }: {
    src: string;
    alt: string;
    /** The line under the picture (its name); the how-to follows it. */
    label?: string;
    /** An SVG: drawn on white paper, as in the strip. */
    svg?: boolean;
    onclose: () => void;
    /** Buttons beside Close (the Mac's "Open as a tab"). */
    actions?: Snippet;
    /** Item 1138: the clicked picture's rectangle — the viewer grows out of it and shrinks back into it. */
    from?: PictureFrom;
  } = $props();

  // Drawn on <body>: a row's entrance animation leaves a transform on an
  // ancestor, and a fixed layer inside a transform is fixed to it.
  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  // Full review (mac-ui #4): an Escape layer while shown — a find bar opened before it yields Escape to it.
  // Pre-merge review 2026-12-16 (nit): and it yields Escape to a layer opened over it, as the others do.
  let layer: number | null = null;
  $effect(() => {
    const l = openLayer("viewer");
    layer = l.id;
    return () => {
      l.release();
      layer = null;
    };
  });
  function onkey(e: KeyboardEvent): void {
    if (keyCloses(e.key)) {
      if (e.key === "Escape" && (imeEscape(e) || layerAbove(layer))) return;
      e.preventDefault();
      e.stopPropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onkey} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<div class="pv-over pv-layer" use:portal use:pvClose={{ from }} role="dialog" aria-modal="true" aria-label={label ? `${label}, full size` : "Picture, full size"} tabindex="-1" onclick={onclose} in:pvLayer|global>
  <div class="pv-stage" data-picture-viewer use:zoomable={{ onoutside: onclose }} in:pvStage|global={{ from }}>
    <img class:svg {src} {alt} draggable="false" use:paperIfDarkInk />
  </div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="pv-hint">
    <span>{label ? `${label} · ` : ""}Click the picture to zoom, pinch to zoom · click outside or Esc to close</span>
    {@render actions?.()}
    <button
      class="ns-btn small"
      onclick={(e) => {
        e.stopPropagation();
        onclose();
      }}>Close</button
    >
  </div>
</div>

<style>
  /* `pv-layer`, not `pv-over`: the close's stand-in (item 1138b, `playClose`) keeps this look but is not the viewer. */
  .pv-layer {
    position: fixed;
    inset: 0;
    z-index: 1000;
    display: flex;
    flex-direction: column;
    background: color-mix(in srgb, black 78%, transparent);
  }
  .pv-stage {
    position: relative;
    flex: 1;
    min-height: 0;
    margin: 30px 40px 0;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
  }
  .pv-stage img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    border-radius: 6px;
    box-shadow: 0 10px 40px rgb(0 0 0 / 0.5);
    user-select: none;
    -webkit-user-select: none;
    -webkit-user-drag: none;
  }
  .pv-stage img.svg {
    background: #fff;
  }
  .pv-hint {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-wrap: wrap;
    gap: 10px;
    padding: 10px 16px 14px;
    font-size: 0.75rem;
    color: rgb(255 255 255 / 0.75);
  }
</style>
