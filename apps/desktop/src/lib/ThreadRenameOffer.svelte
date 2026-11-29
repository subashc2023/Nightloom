<script lang="ts">
  /**
   * Item 1037 (blocker 2374, N2): rename a thread's existing chats as a
   * series — old → new for every chat the namer named, his own names never
   * listed. Two forms:
   *
   * - `nudge`: one quiet line under the thread's head, "Name 6 chats as a
   *   series", shown once per thread while something is left to rename and
   *   the offer was never settled; a click opens the dialog.
   * - `dialog`: the list, an editable keyword (the names are worked out
   *   again for it), Accept / Not now. After Accept the dialog says what was
   *   written and offers Undo, which writes the old names back where they
   *   are still the ones written; the undo is kept per thread, so the
   *   thread's menu can open it later.
   *
   * Accept and Undo touch only chats whose title is still the one shown and
   * still the namer's (`chat_series::may_retitle`); the rest are counted.
   */
  import { untrack } from "svelte";
  import { scrimClose } from "./scrimClose";
  import {
    acceptWith,
    loadCounts,
    loadOffer,
    MARK_EVENT,
    nudgeDue,
    readMarks,
    resultLine,
    retitle,
    threadKey,
    undoOf,
    writeMark,
    type Offer,
    type OfferMark,
    type Rename,
  } from "./threadNames";

  let {
    project,
    slug,
    title,
    mode = "dialog",
    onclose = () => {},
    onrenamed = () => {},
  }: {
    project: string | null;
    slug: string;
    title: string;
    mode?: "nudge" | "dialog";
    onclose?: () => void;
    onrenamed?: () => void;
  } = $props();

  const key = $derived(threadKey(project, slug));
  const threadName = $derived(title);
  let mark = $state<OfferMark | undefined>(undefined);
  let offer = $state<Offer | null>(null);
  let keyword = $state("");
  let open = $state(false);
  let busy = $state(false);
  let line = $state("");
  let failed = $state("");
  // The keyword the offer on screen was asked for, and a fetch in flight
  // (review finding 4: Rename waits for the names of the keyword typed).
  let asked = $state<string | null>(null);
  let fetching = $state(false);
  // The nudge's count, from one call per project (review finding 5).
  let count = $state<number | undefined>(undefined);

  async function fetchOffer(kw?: string) {
    failed = "";
    fetching = true;
    try {
      const got = await loadOffer(slug, kw ?? null);
      offer = got;
      asked = kw ?? null;
      keyword = got.keyword;
    } catch (e) {
      failed = String(e);
    } finally {
      fetching = false;
    }
  }

  async function fetchCount() {
    const all = await loadCounts(project);
    count = all[slug] ?? 0;
  }

  function openDialog() {
    open = true;
    void fetchOffer();
  }

  // Once per thread shown (its key) and form: the mark is read, not
  // tracked, so Accept writing it does not close the dialog it shows in.
  $effect(() => {
    const k = key;
    const m = mode;
    untrack(() => {
      mark = readMarks()[k];
      open = m === "dialog";
      line = "";
      // The dialog builds the offer; a nudge asks only for its count, and
      // only when the offer was never settled.
      if (m === "dialog") void fetchOffer();
      else if (!mark) void fetchCount();
    });
  });

  // Review nit 7: an Accept or Not now in another instance (the menu's
  // dialog) settles this thread's nudge too.
  $effect(() => {
    const k = key;
    const heard = (e: Event) => {
      if ((e as CustomEvent).detail === k) mark = readMarks()[k];
    };
    window.addEventListener(MARK_EVENT, heard);
    return () => window.removeEventListener(MARK_EVENT, heard);
  });

  const due = $derived(nudgeDue(mark, count));
  const undo: Rename[] = $derived(mark?.state === "accepted" ? mark.undo : []);

  function close() {
    if (busy) return;
    if (mode === "dialog") onclose();
    else open = false;
  }

  function later() {
    if (!mark) {
      writeMark(key, { state: "later" });
      mark = { state: "later" };
    }
    close();
  }

  async function accept() {
    if (!offer || busy || fetching) return;
    busy = true;
    try {
      const done = await acceptWith(offer, keyword, asked, (k) => loadOffer(slug, k), retitle);
      offer = done.offer;
      const r = done.result;
      const m: OfferMark = { state: "accepted", undo: undoOf(r.done) };
      writeMark(key, m);
      mark = m;
      line = resultLine("Renamed", r);
      onrenamed();
      await fetchOffer(keyword);
    } catch (e) {
      failed = String(e);
    } finally {
      busy = false;
    }
  }

  async function putBack() {
    if (busy || undo.length === 0) return;
    busy = true;
    try {
      const r = await retitle(undo);
      // Settled still: undone is not a reason to offer it again unasked.
      const m: OfferMark = { state: "later" };
      writeMark(key, m);
      mark = m;
      line = resultLine("Put back", r);
      onrenamed();
      await fetchOffer(keyword);
    } catch (e) {
      failed = String(e);
    } finally {
      busy = false;
    }
  }

  function keywordKeys(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      void fetchOffer(keyword);
    }
  }
  function keys(e: KeyboardEvent) {
    if (open && e.key === "Escape") close();
  }
</script>

<svelte:window onkeydown={keys} />

{#if mode === "nudge" && due && count && !open}
  <button type="button" class="tro-nudge" onclick={openDialog}>
    Name {count} chat{count === 1 ? "" : "s"} as a series
  </button>
{/if}

{#if open}
  <div class="tro-scrim" role="presentation" use:scrimClose={close}>
    <div class="ns-card tro-dialog" role="dialog" aria-modal="true" aria-labelledby="tro-title" tabindex="-1">
      <div class="tro-head">
        <span class="tro-mark" aria-hidden="true">◇</span>
        <h2 id="tro-title">Name {threadName}'s chats as a series</h2>
      </div>
      <p class="tro-lead">
        Each chat becomes "keyword number (what it did)"; new chats here and hand-offs follow it on their own.
        Names you typed are not listed and never change.
      </p>
      <label class="tro-kw">
        <span class="ns-k">Keyword</span>
        <input
          type="text"
          bind:value={keyword}
          onkeydown={keywordKeys}
          onblur={() => offer && keyword !== offer.keyword && void fetchOffer(keyword)}
          disabled={busy}
          spellcheck="false"
        />
      </label>
      {#if failed}
        <p class="tro-fail">{failed}</p>
      {:else if !offer}
        <p class="tro-note">Reading the thread's chats…</p>
      {:else if offer.renames.length === 0}
        <p class="tro-note">Nothing left to rename: every chat here is a series name or a name you typed.</p>
      {:else}
        <ol class="tro-list">
          {#each offer.renames as r (r.id)}
            <li><span class="tro-old">{r.from}</span><span class="tro-arrow" aria-hidden="true">→</span><span class="tro-new">{r.to}</span></li>
          {/each}
        </ol>
      {/if}
      {#if line}<p class="tro-done" role="status">{line}</p>{/if}
      <div class="tro-actions">
        {#if undo.length > 0}
          <button class="ns-btn" disabled={busy} onclick={() => void putBack()}>Undo</button>
        {/if}
        <span class="tro-gap"></span>
        <button class="ns-btn" disabled={busy} onclick={later}>{mark ? "Close" : "Not now"}</button>
        <button
          class="ns-btn accent"
          disabled={busy || fetching || !offer || offer.renames.length === 0}
          onclick={() => void accept()}>{busy ? "Renaming…" : `Rename ${offer?.renames.length ?? 0}`}</button
        >
      </div>
    </div>
  </div>
{/if}

<style>
  .tro-nudge {
    display: block;
    margin: 2px 0 4px 22px;
    padding: 2px 6px;
    border: 0;
    border-radius: 6px;
    background: none;
    font: 11.5px var(--sans);
    color: var(--dim);
    cursor: pointer;
    text-align: left;
  }
  .tro-nudge:hover {
    color: var(--ink);
    background: color-mix(in srgb, var(--ink) 6%, transparent);
  }
  .tro-nudge:active {
    transform: translateY(1px);
  }
  .tro-nudge:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .tro-scrim {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.55);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    z-index: 40;
  }
  .tro-dialog {
    width: 600px;
    max-width: 100%;
    max-height: 100%;
    overflow: auto;
    padding: 20px 22px 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    background: var(--raised);
    border-color: var(--line2);
    border-radius: var(--r2);
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.65);
    font: 14px var(--sans);
    color: var(--ink);
  }
  .tro-head {
    display: flex;
    align-items: center;
    gap: 10px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--line2);
  }
  .tro-mark {
    color: var(--accent-ink);
  }
  h2 {
    margin: 0;
    font: 400 19px var(--sans);
    letter-spacing: -0.005em;
  }
  .tro-lead,
  .tro-note {
    margin: 0;
    color: var(--ink2);
  }
  .tro-fail {
    margin: 0;
    color: var(--failed);
  }
  .tro-done {
    margin: 0;
    color: var(--ink);
  }
  .tro-kw {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .tro-kw .ns-k {
    font: 500 10px var(--mono);
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--ink2);
  }
  .tro-kw input {
    flex: 1;
    font: 13px var(--sans);
    color: var(--ink);
    background: var(--bg, transparent);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 5px 8px;
  }
  .tro-kw input:focus {
    outline: none;
    border-color: var(--accent);
  }
  .tro-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
  }
  .tro-list li {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    gap: 10px;
    align-items: baseline;
  }
  .tro-old {
    color: var(--dim);
    overflow-wrap: anywhere;
  }
  .tro-arrow {
    color: var(--dim);
  }
  .tro-new {
    overflow-wrap: anywhere;
  }
  .tro-actions {
    display: flex;
    gap: 8px;
    padding-top: 12px;
    border-top: 1px solid var(--line);
  }
  .tro-gap {
    flex: 1;
  }
  @media (prefers-reduced-motion: no-preference) {
    .tro-dialog {
      animation: tro-rise 90ms ease-out;
    }
    .tro-nudge {
      transition:
        background-color 140ms ease,
        color 120ms ease;
    }
  }
  @keyframes tro-rise {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }
</style>
