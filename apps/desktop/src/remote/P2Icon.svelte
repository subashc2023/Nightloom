<script lang="ts">
  /** Item 1048: the round-2 mock's line icons (24-unit, stroke 1.7), one place for the dock, top bar, tree and rows. */
  export type P2IconName = "home" | "chats" | "jobs" | "search" | "pencil" | "bell" | "menu" | "chev" | "plus" | "check" | "back" | "x" | "gear" | "stop" | "copy" | "more" | "up";
  let { name, cls = "" }: { name: P2IconName; cls?: string } = $props();
</script>

<svg class="p2-ic {cls}" viewBox="0 0 24 24" aria-hidden="true">
  {#if name === "home"}<path d="M4 10.5 12 4l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5.5h-5V20H5a1 1 0 0 1-1-1z" />
  {:else if name === "chats"}<path d="M12 4c4.7 0 8 3 8 7s-3.3 7-8 7c-1 0-2-.1-2.9-.4L5 19l1-3.4C4.8 14.4 4 12.8 4 11c0-4 3.3-7 8-7z" />
  {:else if name === "jobs"}<circle cx="12" cy="12" r="8" /><path d="M12 7.5V12l3 2" />
  {:else if name === "search"}<circle cx="11" cy="11" r="6.5" /><path d="m16 16 4 4" />
  {:else if name === "pencil"}<path d="M5 19.5h4L19 9.5a2.1 2.1 0 0 0-3-3L6 16.5z" /><path d="M13 20h6" />
  {:else if name === "bell"}<path d="M6.5 16.5V11a5.5 5.5 0 0 1 11 0v5.5l1.5 1.5H5z" /><path d="M10 20a2 2 0 0 0 4 0" />
  {:else if name === "menu"}<path d="M5 9h14M5 15h9" />
  {:else if name === "chev"}<path d="m9.5 6 6 6-6 6" />
  {:else if name === "plus"}<path d="M12 6v12M6 12h12" />
  {:else if name === "check"}<path d="m5.5 12.5 4 4 9-9" />
  {:else if name === "back"}<path d="m14.5 6-6 6 6 6" />
  {:else if name === "x"}<path d="m7 7 10 10M17 7 7 17" />
  {:else if name === "gear"}<circle cx="12" cy="12" r="3" /><path d="M12 3.5v2.2M12 18.3v2.2M3.5 12h2.2M18.3 12h2.2M6 6l1.6 1.6M16.4 16.4 18 18M6 18l1.6-1.6M16.4 7.6 18 6" />
  {:else if name === "stop"}<rect x="7" y="7" width="10" height="10" rx="2" />
  {:else if name === "copy"}<path d="M8 8h11v12H8zM5 16V4h11" />
  {:else if name === "more"}<path d="M6 12h.01M12 12h.01M18 12h.01" stroke-width="2.6" />
  {:else if name === "up"}<path d="M12 19V5M6 11l6-6 6 6" />{/if}
</svg>
