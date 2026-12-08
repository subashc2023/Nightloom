<script lang="ts">
  /**
   * Item 1070: a file the reply placed with `![caption](path)`, drawn where it
   * stands — the cards' shape under a reply (backlog 078): extension badge,
   * the caption (or the path), size, Open, Reveal; the path is its hover.
   * Mounted by `replyFileInline.ts`. Item 1221: a folder — badge "folder",
   * no size, Open shows it in the Finder.
   */
  import { tip } from "./tip";
  import { extOf, fmtSize } from "./cards";

  let {
    path,
    label,
    caption = "",
    size,
    dir = false,
    onopen,
    onreveal,
  }: {
    path: string;
    label: string;
    caption?: string;
    size: number;
    dir?: boolean;
    onopen: (path: string, e: MouseEvent) => void;
    onreveal: (path: string) => void;
  } = $props();
</script>

<span class="rf-card" use:tip={path} data-reply-file={path}>
  <span class="rf-ext">{dir ? "folder" : extOf(path)}</span>
  <span class="rf-text">
    {#if caption && caption !== label}
      <span class="rf-title">{caption}</span>
      <span class="rf-sub">{label}</span>
    {:else}
      <span class="rf-title mono">{label}</span>
    {/if}
  </span>
  {#if !dir}<span class="rf-size">{fmtSize(size)}</span>{/if}
  <button class="ns-btn ghost small" use:tip={dir ? "Open in the Finder" : "Open as a tab here — ⌘-click opens it with its application"} onclick={(e) => onopen(path, e)}>Open</button>
  <button class="ns-btn ghost small" use:tip={"Show in the file manager"} onclick={() => onreveal(path)}>Reveal</button>
</span>

<style>
  /* The cards under a reply (AssistantMessage's `.card`), so a placed file
     and a gathered one look the same. */
  .rf-card {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    max-width: min(100%, 560px);
    min-width: 0;
    margin: 4px 0;
    padding: 8px 12px;
    border: 1px solid var(--line2);
    border-radius: var(--r2);
    background: var(--raised);
    font-size: 13.5px;
    line-height: 1.35;
    color: var(--ink);
    vertical-align: middle;
    transition: border-color 120ms ease;
  }
  .rf-card:hover {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--line2));
  }
  :global([data-layout="classic"]) .rf-card {
    border-radius: 8px;
    background: var(--sheet);
  }
  .rf-ext {
    flex: none;
    font-family: var(--mono);
    font-size: 10px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--bg);
    background: var(--dim);
    border-radius: 4px;
    padding: 2px 5px;
  }
  .rf-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .rf-title {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rf-title.mono {
    font-family: var(--mono);
    font-size: 12.5px;
  }
  .rf-sub,
  .rf-size {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rf-size {
    flex: none;
  }
  .rf-card .ns-btn {
    flex: none;
    gap: 4px;
  }
  @media (prefers-reduced-motion: reduce) {
    .rf-card {
      transition: none;
    }
  }
</style>
