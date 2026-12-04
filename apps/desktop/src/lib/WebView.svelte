<script lang="ts">
  import { tip } from "./tip";
  /**
   * A web tab's view (nightshift backlog 172): a slim bar — back,
   * forward, reload, the address (read-only: selectable and copyable,
   * never typed into; "not a search engine", his words) and Open in
   * browser — over an empty box the page's child webview is laid on.
   *
   * The webview is native, so it draws above every HTML layer. Each frame
   * this measures the box and tells Rust where the page goes, and hides
   * the page instead while a drag is on (the strips and pane halves must
   * take the drop) or while a dialog, menu or popover overlaps it. The
   * page is hidden, not closed, when the tab goes to the back; it closes
   * with its tab (`closeOrphans`).
   */
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import Icon from "./Icon.svelte";
  import { app } from "./state.svelte";
  import { currentZoom, zoomMechanism } from "./zoom";
  import { OVERLAY_SELECTOR, overlaps } from "./extlink";
  import { findInPage, focusPage, openInBrowser, openPage, placePage, web, webLabel } from "./webtabs.svelte";

  let { tabId, content }: { tabId: string; content: { kind: "web"; url: string; title?: string } } = $props();

  let box: HTMLDivElement | undefined = $state();
  const label = $derived(webLabel(tabId));
  const loading = $derived(web.live[label]?.loading ?? true);
  let failed = $state<string | null>(null);

  function nav(action: "back" | "forward" | "reload"): void {
    invoke("web_nav", { label, action }).catch(() => {});
  }

  // Find in the page (pass 2; the guess pass's question 21, default taken:
  // ⌘F with the page holding the keyboard finds in the page).
  // The field lives in the bar, in the main page; the page itself is
  // searched by `web_find`. Enter / ⌘G next, ⇧Enter / ⌘⇧G previous, Esc
  // closes and hands the keyboard back to the page.
  let finding = $state(false);
  let query = $state("");
  let miss = $state(false);
  let field: HTMLInputElement | undefined = $state();
  // The count when this view mounted: an ask from before (another view
  // of the same tab) is not a fresh ⌘F.
  let seenAsk: number | null = null;

  $effect(() => {
    const n = web.findAsked[label] ?? 0;
    if (seenAsk === null) seenAsk = n;
    if (n === seenAsk) return;
    seenAsk = n;
    finding = true;
    queueMicrotask(() => {
      field?.focus();
      field?.select();
    });
  });

  async function findStep(backwards: boolean, fresh = false): Promise<void> {
    // Typing starts over from the top, so "ab" after "a" is not searched
    // for only after the "a" already found.
    if (fresh || !query) await findInPage(label, "", false);
    if (!query) {
      miss = false;
      return;
    }
    miss = !(await findInPage(label, query, backwards));
  }

  function closeFind(): void {
    finding = false;
    miss = false;
    focusPage(label);
  }

  function onFindKey(e: KeyboardEvent): void {
    const primary = e.metaKey || e.ctrlKey;
    if (e.key === "Escape") {
      e.preventDefault();
      closeFind();
    } else if (e.key === "Enter") {
      e.preventDefault();
      void findStep(e.shiftKey);
    } else if (primary && e.code === "KeyG") {
      e.preventDefault();
      void findStep(e.shiftKey);
    } else if (primary && e.code === "KeyF") {
      // Already here: select the text again, and keep ⌘F from also
      // opening the chat's find bar (App.svelte's window handler).
      e.preventDefault();
      e.stopPropagation();
      field?.select();
    }
  }

  onMount(() => {
    const me = label;
    let frame = 0;
    let last = "";
    let opened = false;
    let dead = false;
    let dragging = false;
    const onDragStart = () => (dragging = true);
    const onDragEnd = () => (dragging = false);
    document.addEventListener("dragstart", onDragStart, true);
    document.addEventListener("dragend", onDragEnd, true);
    document.addEventListener("drop", onDragEnd, true);

    const covered = (r: DOMRect): boolean => {
      for (const el of document.querySelectorAll(OVERLAY_SELECTOR)) {
        if (box && (box.contains(el) || el.contains(box))) continue;
        const o = el.getBoundingClientRect();
        if (o.width > 0 && o.height > 0 && overlaps(o, r)) return true;
      }
      return false;
    };

    const tick = () => {
      if (dead || !box) return;
      const r = box.getBoundingClientRect();
      // Page zoom (backlog 108) scales CSS pixels; the webview is placed in
      // the window's points.
      const z = zoomMechanism() === "webview" ? currentZoom() : 1;
      const hide =
        dragging ||
        app.draggingTab !== null ||
        app.draggingContent !== null ||
        app.draggingTerm ||
        r.width < 2 ||
        r.height < 2 ||
        covered(r);
      const x = Math.round(r.left * z);
      const y = Math.round(r.top * z);
      const w = Math.round(r.width * z);
      const h = Math.round(r.height * z);
      // The page's own height tells Rust how tall the title bar above it
      // is (webtab.rs, `chrome_height`); it changes with full screen.
      const vh = Math.round(window.innerHeight * z);
      const key = hide ? "hidden" : `${x},${y},${w},${h},${vh}`;
      if (key !== last) {
        last = key;
        if (!opened && !hide) {
          opened = true;
          openPage(me, { url: content.url, x, y, w, h, vh }).catch((err) => {
            failed = String(err);
            last = "";
          });
        } else if (opened) {
          placePage(me, { x, y, w, h, vh, visible: !hide });
        }
      }
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);

    return () => {
      dead = true;
      cancelAnimationFrame(frame);
      document.removeEventListener("dragstart", onDragStart, true);
      document.removeEventListener("dragend", onDragEnd, true);
      document.removeEventListener("drop", onDragEnd, true);
      // To the back, not closed: the tab may come forward again, the page
      // where he left it.
      if (opened) placePage(me, { x: 0, y: 0, w: 1, h: 1, vh: 0, visible: false });
    };
  });
</script>

<div class="web">
  <div class="web-bar">
    <button class="wb" use:tip={"Back"} aria-label="Back" onclick={() => nav("back")}><Icon name="chevl" size={13} /></button>
    <button class="wb" use:tip={"Forward"} aria-label="Forward" onclick={() => nav("forward")}><Icon name="chevr" size={13} /></button>
    <button class="wb" use:tip={"Reload"} aria-label="Reload" onclick={() => nav("reload")}><Icon name="refresh" size={12} /></button>
    <input autocorrect="off" autocapitalize="off" spellcheck="false"
      class="addr"
      readonly
      value={content.url}
      aria-label="Address"
      use:tip={"The page's address — select to copy"}
      onfocus={(e) => e.currentTarget.select()}
    />
    {#if loading}<span class="spin" use:tip={"Loading"}>…</span>{/if}
    {#if finding}
      <input data-no-swap autocorrect="off" autocapitalize="off" spellcheck="false"
        class="find"
        class:miss
        bind:this={field}
        bind:value={query}
        placeholder="Find in page"
        aria-label="Find in page"
        oninput={() => void findStep(false, true)}
        onkeydown={onFindKey}
      />
      <button class="wb" use:tip={"Previous match (⇧Enter)"} aria-label="Previous match" onclick={() => void findStep(true)}><Icon name="chevl" size={12} /></button>
      <button class="wb" use:tip={"Next match (Enter)"} aria-label="Next match" onclick={() => void findStep(false)}><Icon name="chevr" size={12} /></button>
      <button class="wb" use:tip={"Close find (Esc)"} aria-label="Close find" onclick={closeFind}>×</button>
    {/if}
    <button class="wb open" use:tip={"Open this page in your browser"} onclick={() => openInBrowser(content.url)}>
      <Icon name="ext" size={12} /><span>Open in browser</span>
    </button>
  </div>
  <div class="web-page" bind:this={box}>
    {#if failed}
      <p class="web-failed">This page could not open here: {failed}</p>
    {/if}
  </div>
</div>

<style>
  .web {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .web-bar {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 5px 8px;
    border-bottom: 1px solid var(--line);
    background: var(--sheet);
    flex: none;
  }
  .wb {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    min-width: 24px;
    justify-content: center;
    padding: 0 6px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--dim);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .wb:hover {
    background: var(--hover, rgba(255, 255, 255, 0.06));
    color: var(--ink);
  }
  .wb.open {
    border-color: var(--line2);
  }
  .addr {
    flex: 1;
    min-width: 0;
    height: 24px;
    padding: 0 8px;
    border: 1px solid var(--line);
    border-radius: 5px;
    background: var(--paper);
    color: var(--dim);
    font: inherit;
    font-size: 12px;
    text-overflow: ellipsis;
  }
  .addr:focus {
    outline: none;
    border-color: var(--line2);
    color: var(--ink);
  }
  .find {
    width: 160px;
    height: 24px;
    padding: 0 8px;
    border: 1px solid var(--line2);
    border-radius: 5px;
    background: var(--paper);
    color: var(--ink);
    font: inherit;
    font-size: 12px;
  }
  .find:focus {
    outline: none;
  }
  .find.miss {
    border-color: #c0504d;
  }
  .spin {
    color: var(--dim);
    font-size: 12px;
  }
  .web-page {
    position: relative;
    flex: 1;
    min-height: 0;
    background: #fff;
  }
  .web-failed {
    margin: 24px;
    color: #333;
    font-size: 13px;
  }

  /* Item 567 (Filament IV stage 10): the web tab's bar as Claude's
     browser's (`f4-browser.png`) — boxed 30 px controls, the address in
     mono on the field colour, the find field likewise. Filament IV only:
     Classic keeps the rules above (item 542's gate; `:where()` adds no
     specificity, so these win by coming later). */
  :global(:where(:root:not([data-layout="classic"]))) .web-bar {
    gap: 8px;
    padding: 8px 14px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .wb {
    height: 30px;
    min-width: 30px;
    border: 1px solid var(--line2);
    border-radius: var(--r1);
    background: var(--well);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
    color: var(--ink2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .wb:hover {
    background: var(--well2);
    border-color: var(--dim);
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .wb:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .wb.open {
    padding: 0 11px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .addr,
  :global(:where(:root:not([data-layout="classic"]))) .find {
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--line2);
    border-radius: var(--r1);
    background: var(--term);
    font-family: var(--mono);
    font-size: 12.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .addr {
    color: var(--ink2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .addr:focus,
  :global(:where(:root:not([data-layout="classic"]))) .find:focus {
    border-color: var(--dim);
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .find.miss {
    border-color: var(--failed);
  }
  :global(:where(:root:not([data-layout="classic"]))) .spin {
    font-family: var(--mono);
    color: var(--signal, var(--live));
  }
</style>
