<script lang="ts">
  /**
   * The chat's ⋯ sheet rows (item 300, F4: A10, A12). The Claude iOS app's
   * ⋯ menu is short — Rename, Star, Add to project, Delete — and always on
   * screen (`inferred`, his reference app); so the common rows come first
   * and few, the rest wait under "More", and a row this host cannot do is
   * left out instead of greyed. Stop and Delete sit last, in their own group,
   * where the sheet's own scroll always reaches them.
   */
  import type { Snippet } from "svelte";
  // Item 977: the phone's tool-call view, kept in this browser across reloads.
  import { nextToolView } from "../lib/toolView";
  import { phoneTools, stepPhoneToolView, toolViewName } from "./toolView.svelte";
  import { neverSub, type ChatFloor } from "../lib/autoCompact"; // item 1063

  type Icon = "new" | "mac" | "pencil" | "sliders" | "play" | "swap" | "pulse" | "aside" | "council" | "compact" | "stop" | "trash" | "chev" | "note";

  interface Props {
    icon: Snippet<[Icon]>;
    readOnly: boolean;
    canAct: boolean;
    busyHere: boolean;
    /** Why the log cannot change now (a turn runs, the host is away). */
    blocked: string | null;
    /** The project New chat starts in, named when the chat is read-only. */
    newLabel: string;
    /** "Open on the Mac" is shown (the host is the Mac). */
    macRow: boolean;
    macDisabled: boolean;
    aside: boolean;
    asideTag: string | null;
    council: boolean;
    kind: string | undefined;
    compact: boolean;
    /** Item 1058: a Compact from this phone is running (the ledger takes a minute or two). */
    compacting?: boolean;
    /** Item 1362: a turn runs on a Claude Code chat — Compact arms "compact when it ends" rather than being off. */
    compactWaits?: boolean;
    /** Item 1058: the Mac's engine, for the row's words ("claude-code": ledger + record). */
    engine?: string | null;
    /** Item 1063: the live compaction's divider line ("Compacted automatically while idle · …"), or null. */
    compactLine?: string | null;
    onuncompact?: () => void;
    /** Item 1063: "Never auto-compact this chat" — null while unread or on a host without it. */
    autoNever?: boolean | null;
    /** The floor in tokens, from the Mac's Settings; null: "200k". */
    autoFloor?: ChatFloor;
    /** Vet row 17 iii: the Mac's Settings switch; off, the row says nothing is compacted. */
    autoOn?: boolean | null;
    onautonever?: () => void;
    context: boolean;
    /** Item 799: how many chapters the chat has; a Contents row shows when it has any. */
    chapters?: number;
    onchapters?: () => void;
    onrail: () => void;
    onrename: () => void;
    onmac: () => void;
    onnew: () => void;
    onaside: () => void;
    oncouncil: () => void;
    oncontinue: () => void;
    onkind: () => void;
    oncompact: () => void;
    oncontext: () => void;
    /** Item 743: the approval rules sheet. */
    onrules: () => void;
    onstop: () => void;
    ondelete: () => void;
  }
  let p: Props = $props();

  let more = $state(false);
  const build = $derived(p.kind === "build");
  // Item 743: Approval rules is always under More — read-only chats too, since the rules are the host's.
  const hasMore = true;
</script>

<div class="cm">
  <div class="cm-menu">
    {#if !p.readOnly && p.canAct && p.compact && p.compactLine && p.onuncompact}
      <!-- Item 1063: the live compaction, said first, with its Undo (the Mac's "Continue from the full chat instead"). -->
      <button data-act="uncompact" onclick={p.onuncompact} disabled={!!p.blocked}>
        {@render p.icon("compact")}
        <span class="cm-grow">Undo the compaction<small>{p.compactLine}</small></span>
      </button>
    {/if}
    {#if !p.readOnly}
      <button onclick={p.onrename}>{@render p.icon("pencil")} Rename</button>
    {/if}
    {#if (p.chapters ?? 0) > 0 && p.onchapters}
      <button data-act="chapters" onclick={p.onchapters}>{@render p.icon("note")} <span class="cm-grow">Contents<small>{p.chapters} {p.chapters === 1 ? "chapter" : "chapters"} — jump to one</small></span></button>
    {/if}
    <button data-act="rail" onclick={p.onrail}>{@render p.icon("sliders")} Model and settings</button>
    <button onclick={p.onnew}>{@render p.icon("new")} {p.newLabel}</button>
    {#if hasMore}
      <button class="cm-more" aria-expanded={more} onclick={() => (more = !more)}>
        <span class="cm-dots" aria-hidden="true">…</span>
        <span class="cm-grow">{more ? "Fewer" : "More"}</span>
        <span class="cm-chev" class:open={more}>{@render p.icon("chev")}</span>
      </button>
    {/if}
  </div>

  {#if more}
    <div class="cm-menu">
      {#if !p.readOnly && p.aside}
        <button onclick={p.onaside}>
          {@render p.icon("aside")}
          <span class="cm-grow">Ask aside<small>A side question that stays out of this chat</small></span>
          {#if p.asideTag}<span class="cm-tag">{p.asideTag}</span>{/if}
        </button>
      {/if}
      {#if !p.readOnly && p.council}
        <button onclick={p.oncouncil}>{@render p.icon("council")} <span class="cm-grow">Ask the council<small>Several models answer the same question</small></span></button>
      {/if}
      {#if !p.readOnly && p.canAct}
        <button onclick={p.oncontinue} disabled={!!p.blocked}>
          {@render p.icon("play")}
          <span class="cm-grow">Continue<small>Open a new linked chat to carry on from here</small></span>
        </button>
        <button onclick={p.onkind} disabled={!!p.blocked}>
          {@render p.icon("swap")}
          <span class="cm-grow">
            {build ? "Make it a plain chat" : "Make it a build chat"}
            <small>{build ? "This chat can edit files and run commands; a plain chat only talks" : "This chat only talks; a build chat can edit files and run commands"}</small>
          </span>
        </button>
        {#if p.compact && p.engine === "claude-code" && p.onautonever}
          <button data-act="auto-compact-never" role="switch" aria-checked={p.autoNever === true} onclick={p.onautonever} disabled={p.autoNever == null}>
            {@render p.icon("compact")}
            <span class="cm-grow">Never auto-compact this chat<small>{neverSub(p.autoNever, p.autoFloor, p.autoOn ?? true)}</small></span>
            <span class="cm-tag">{p.autoNever ? "on" : "off"}</span>
          </button>
        {/if}
        {#if p.compact}
          <button data-act="compact" onclick={p.oncompact} disabled={(!!p.blocked && !p.compactWaits) || !!p.compacting} aria-busy={!!p.compacting}>
            {@render p.icon("compact")}
            <span class="cm-grow">{p.compacting ? "Compacting…" : p.compactWaits ? "Compact when it ends" : "Compact"}<small>{p.compactWaits ? "A reply or its background step runs; it compacts the moment it ends" : p.engine === "claude-code" ? "Sonnet writes a ledger; the next message starts from it" : "Summarise earlier turns to free up room"}</small></span>
          </button>
        {/if}
      {/if}
      {#if !p.readOnly && p.context}
        <button data-act="context" onclick={p.oncontext}>{@render p.icon("pulse")} <span class="cm-grow">Context<small>What the model is sent, and how much room is left</small></span></button>
      {/if}
      <button data-act="tool-view" onclick={stepPhoneToolView}>{@render p.icon("sliders")} <span class="cm-grow">Tool calls: {toolViewName(phoneTools.view)}<small>Tap for {toolViewName(nextToolView(phoneTools.view))} · every chat on this phone</small></span></button>
      <button data-act="rules" onclick={p.onrules}>{@render p.icon("sliders")} <span class="cm-grow">Approval rules<small>What runs without asking, what asks, what is blocked</small></span></button>
      {#if !p.readOnly && p.macRow}
        <button onclick={p.onmac} disabled={p.macDisabled}>{@render p.icon("mac")} Open on the Mac</button>
      {/if}
    </div>
  {/if}

  {#if p.busyHere || (!p.readOnly && p.canAct)}
    <div class="cm-menu">
      {#if p.busyHere}
        <button class="danger" onclick={p.onstop}>{@render p.icon("stop")} Stop the turn</button>
      {/if}
      {#if !p.readOnly && p.canAct}
        <button class="danger" data-act="delete" onclick={p.ondelete} disabled={!!p.blocked}>{@render p.icon("trash")} Delete</button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .cm {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: none;
  }
  .cm-menu {
    display: flex;
    flex-direction: column;
    background: var(--paper);
    border-radius: 16px;
    overflow: hidden;
    flex: none;
  }
  .cm-menu button {
    all: unset;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 52px;
    padding: 6px 16px;
    box-sizing: border-box;
    cursor: pointer;
    font-size: 16px;
  }
  .cm-menu button + button {
    border-top: 1px solid var(--line);
  }
  .cm-menu button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .cm-menu button.danger,
  .cm-menu button.danger :global(.ico) {
    color: var(--failed);
  }
  .cm-menu :global(.ico) {
    color: var(--ink2);
  }
  .cm-grow {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .cm-grow small {
    font-size: 12px;
    color: var(--dim);
    line-height: 1.3;
  }
  .cm-dots {
    width: 22px;
    text-align: center;
    color: var(--ink2);
    font-weight: 600;
    flex: none;
  }
  .cm-chev {
    display: inline-flex;
    transform: rotate(90deg);
  }
  .cm-chev.open {
    transform: rotate(-90deg);
  }
  .cm-tag {
    font-size: 11px;
    font-weight: 500;
    color: var(--accent-ink);
    background: var(--accent-soft);
    padding: 2px 8px;
    border-radius: 999px;
    flex: none;
  }
</style>
