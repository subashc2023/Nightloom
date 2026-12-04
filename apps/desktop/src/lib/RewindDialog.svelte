<script lang="ts">
  /**
   * Rewind's confirm when the turns being rewound changed files (item
   * 1087; his words: "there should be some option to either rewind just
   * that message, or the default honestly should be to rewind the files as
   * well").
   *
   * Two answers, drawn as the question card's rows (askLook.css: the
   * amber glass, the mono kicker with its lit dot, a number key on each
   * row): **1 · Rewind messages and files** — the default, picked when
   * the card opens — and **2 · Messages only**. As on every question card
   * since item 1081, a click or a number key only *picks*; Enter or the
   * Rewind ↵ button goes. Esc, a click outside, or Cancel rewinds nothing.
   *
   * Above them, the files the turns changed, each ticked to go back. One
   * changed again after the turn starts unticked and says so: it is never
   * written over unless he ticks it, and then a copy of it as it is now is
   * kept (`restore_rewound_files`). What cannot be put back — a commit, a
   * file outside the snapshot — is named, not hidden.
   *
   * Motion (Jarvis): the card rises with one amber scanline; the picked
   * row turns green as the card leaves. Classic gets the plain dialog;
   * `prefers-reduced-motion` gets neither.
   */
  import { tick } from "svelte";
  import { scrimClose } from "./scrimClose";
  import { answerRewindConfirm, app } from "./state.svelte";
  import { shown, tickedAtFirst, type RestoreFile } from "./rewindRestore";

  /** The most rows drawn; the rest follow their starting ticks. */
  const SHOWN_MAX = 300;

  const c = $derived(app.rewindConfirm);
  // Kept through the leave motion, after `app.rewindConfirm` is cleared.
  // svelte-ignore state_referenced_locally
  const held = app.rewindConfirm;
  const confirm = $derived(c ?? held);
  const files = $derived(confirm?.restore.files ?? []);
  const drawn = $derived(files.slice(0, SHOWN_MAX));

  let ticks = $state<Record<string, boolean>>({});
  /** The answer picked (item 1081: picking sends nothing). */
  // Item 1103: with no file the snapshots hold, "Messages only" is the one answer.
  let pick = $state<"files" | "messages">((app.rewindConfirm?.restore.files.length ?? 1) === 0 ? "messages" : "files");
  const noFiles = $derived(files.length === 0);
  /** Set once he went: the picked row turns green as the card leaves. */
  let picked = $state<"files" | "messages" | null>(null);
  let goBtn = $state<HTMLButtonElement | null>(null);

  const ticked = (f: RestoreFile): boolean => ticks[shown(f)] ?? tickedAtFirst(f);
  const count = $derived(files.filter(ticked).length);
  const since = $derived(files.filter((f) => f.since).length);
  const overwrites = $derived(files.filter((f) => f.since && ticked(f)).length);
  const n = (k: number, one: string, many = `${one}s`) => (k === 1 ? `1 ${one}` : `${k} ${many}`);

  const HOW: Record<RestoreFile["how"], string> = {
    modified: "edited · goes back",
    deleted: "deleted · comes back",
    added: "made by the turn · moved aside, not deleted",
  };

  let gone = false;
  function answer(a: "files" | "messages" | null) {
    if (gone || !app.rewindConfirm) return;
    gone = true;
    picked = a;
    answerRewindConfirm(a, { ...ticks });
  }

  function key(e: KeyboardEvent) {
    if (!app.rewindConfirm) return;
    // Item 1130: Enter that commits an IME composition is not an answer.
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === "Escape") {
      e.preventDefault();
      answer(null);
      return;
    }
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === "1" || e.key === "2") {
      e.preventDefault();
      if (!noFiles) pick = e.key === "1" ? "files" : "messages";
      return;
    }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (noFiles) return;
      pick = pick === "files" ? "messages" : "files";
      return;
    }
    // Enter goes with the picked answer — except on Cancel, which is its own.
    if (e.key === "Enter" && !(e.target instanceof HTMLElement && e.target.classList.contains("rw-cancel"))) {
      e.preventDefault();
      answer(pick);
    }
  }

  $effect(() => {
    void tick().then(() => goBtn?.focus());
  });

  const calm = () =>
    (typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches) ||
    (typeof document !== "undefined" && document.documentElement.getAttribute("data-layout") === "classic");

  /** The card's leave: a short hold on the picked row, then a fade up. */
  function leave(_node: Element) {
    if (calm()) return { duration: 0 };
    return {
      duration: 260,
      css: (t: number) => {
        const p = Math.min(1, t / 0.55);
        return `opacity:${p};transform:translateY(${(1 - p) * -6}px) scale(${0.985 + 0.015 * p})`;
      },
    };
  }
  function veil(_node: Element) {
    return { duration: calm() ? 0 : 260, css: (t: number) => `opacity:${t}` };
  }
</script>

<svelte:window onkeydown={key} />

{#if confirm}
  <div class="rw-scrim" role="presentation" use:scrimClose={() => answer(null)} out:veil|global>
    <div
      class="rw-card"
      role="dialog"
      aria-modal="true"
      aria-labelledby="rw-title"
      tabindex="-1"
      data-picked={picked}
      out:leave|global
    >
      <span class="rw-scan" aria-hidden="true"></span>
      <div class="rw-kicker">
        <span>REWIND · {noFiles ? "NO SNAPSHOT HOLDS THE FILES" : files.length === 1 ? "THE TURN CHANGED 1 FILE" : `THE TURNS CHANGED ${files.length} FILES`}</span>
        <span class="rw-wait">Waiting on you</span>
      </div>
      <h2 id="rw-title">{noFiles ? "The files cannot be put back" : "Put the files back too?"}</h2>

      <div class="rw-files" role="group" aria-label="Files the rewound turns changed">
        {#each drawn as f (shown(f))}
          <label class="rw-file" class:since={f.since}>
            <input
              type="checkbox"
              checked={ticked(f)}
              disabled={picked !== null || pick === "messages"}
              onchange={(e) => (ticks[shown(f)] = (e.currentTarget as HTMLInputElement).checked)}
            />
            <span class="rw-path">{shown(f)}</span>
            <span class="rw-how">{f.since ? (ticked(f) ? "changed after the turn · will be overwritten, a copy is kept" : "changed after the turn · tick to overwrite (a copy is kept)") : HOW[f.how]}</span>
          </label>
        {/each}
        {#if files.length > drawn.length}
          <div class="rw-more">+ {files.length - drawn.length} more, each restored unless it changed after the turn</div>
        {/if}
      </div>

      {#if since > 0 || confirm.commits.length > 0 || confirm.unrestorable.length > 0}
        <div class="rw-notes">
          {#if since > 0}
            <div><span class="rw-k">kept</span>{n(since, "file")} changed after the turn — left as {since === 1 ? "it is" : "they are"} unless ticked</div>
          {/if}
          {#if confirm.commits.length > 0}
            <div><span class="rw-k">not undone</span>{confirm.commits.join(" · ")} — the files go back, the commit stays</div>
          {/if}
          {#if confirm.unrestorable.length > 0}
            <div>
              <span class="rw-k">not restorable</span>{confirm.unrestorable.slice(0, 4).join(", ")}{confirm.unrestorable.length > 4 ? ` and ${confirm.unrestorable.length - 4} more` : ""} — outside the snapshot (another folder, ignored by git, or over 50 MB)
            </div>
          {/if}
        </div>
      {/if}

      <div class="rw-rows" role="radiogroup" aria-label="What the rewind takes back">
        {#if !noFiles}
        <button class="rw-row" class:on={pick === "files"} class:picked={picked === "files"} role="radio" aria-checked={pick === "files"} disabled={picked !== null} onclick={() => (pick = "files")}>
          <span class="rw-key">1</span>
          <span class="rw-what">
            <span class="rw-title">Rewind messages and files</span>
            <span class="rw-sub">
              {#if count === 0}
                no file ticked — the same as Messages only
              {:else}
                {n(count, "file")} back to before the turn{overwrites > 0 ? ` · ${n(overwrites, "later change")} overwritten, copies kept` : ""} · Undo stays offered
              {/if}
            </span>
          </span>
          <span class="rw-enter">{picked === "files" ? "✓ Rewinding" : pick === "files" ? "Picked" : "Default"}</span>
        </button>
        {/if}
        <button class="rw-row" class:on={pick === "messages"} class:picked={picked === "messages"} role="radio" aria-checked={pick === "messages"} disabled={picked !== null} onclick={() => (pick = "messages")}>
          <span class="rw-key">{noFiles ? "1" : "2"}</span>
          <span class="rw-what">
            <span class="rw-title">Messages only</span>
            <span class="rw-sub">the files stay as the turn left them</span>
          </span>
          <span class="rw-enter">{picked === "messages" ? "✓ Rewinding" : pick === "messages" ? "Picked" : ""}</span>
        </button>
      </div>

      <div class="rw-foot">
        <span class="rw-hint">{noFiles ? "↵ rewinds the messages" : "1 · 2 pick · ↵ rewinds"} · esc cancels</span>
        <button class="ns-btn ghost small rw-cancel" disabled={picked !== null} onclick={() => answer(null)}>Cancel</button>
        <button bind:this={goBtn} class="ns-btn accent small rw-go" disabled={picked !== null} onclick={() => answer(pick)}>
          {pick === "files" && count > 0 ? `Rewind + restore ${n(count, "file")} ↵` : "Rewind messages only ↵"}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .rw-scrim {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.55);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    z-index: 40;
  }
  .rw-card {
    position: relative;
    width: 580px;
    max-width: 100%;
    max-height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border: 1px solid color-mix(in srgb, var(--accent) 38%, var(--line2));
    border-radius: var(--r2, 10px);
    background: linear-gradient(180deg, color-mix(in srgb, var(--accent) 6%, var(--raised)), var(--raised) 64%);
    box-shadow:
      inset 0 1px 0 color-mix(in srgb, var(--accent) 24%, transparent),
      0 24px 64px rgba(0, 0, 0, 0.65);
    font-family: var(--sans);
    font-size: 14px;
    color: var(--ink);
  }
  .rw-kicker {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 16px 0;
    font: 500 10px var(--mono);
    letter-spacing: 0.14em;
    color: var(--accent-ink);
  }
  .rw-wait {
    margin-left: auto;
    padding-left: 13px;
    text-transform: uppercase;
    letter-spacing: 0.12em;
    white-space: nowrap;
    background: radial-gradient(circle at 4px 50%, var(--accent) 3px, transparent 3.6px) no-repeat;
    filter: drop-shadow(0 0 4px color-mix(in srgb, var(--accent) 50%, transparent));
  }
  h2 {
    margin: 6px 16px 0;
    font: 400 19px var(--sans);
    letter-spacing: -0.005em;
  }
  .rw-files {
    margin: 12px 16px 0;
    max-height: min(240px, 34vh);
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: color-mix(in srgb, var(--raised) 60%, transparent);
  }
  .rw-file {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    column-gap: 10px;
    padding: 7px 12px;
    border-bottom: 1px solid var(--line);
    cursor: pointer;
    transition: background 90ms ease-out;
  }
  .rw-file:last-child {
    border-bottom: 0;
  }
  .rw-file:hover {
    background: color-mix(in srgb, var(--accent) 7%, transparent);
  }
  .rw-file input {
    grid-row: 1 / span 2;
    margin: 3px 0 0;
    accent-color: var(--accent);
  }
  .rw-path {
    font: 12.5px/1.4 var(--mono);
    overflow-wrap: anywhere;
  }
  .rw-how {
    font-size: 12px;
    color: var(--ink2);
  }
  .rw-file.since .rw-how {
    color: var(--accent-ink);
  }
  .rw-more {
    padding: 7px 12px;
    font-size: 12px;
    color: var(--ink2);
  }
  .rw-notes {
    margin: 10px 16px 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--ink2);
    overflow-wrap: anywhere;
  }
  .rw-k {
    display: inline-block;
    margin-right: 8px;
    font: 500 10px var(--mono);
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .rw-rows {
    margin-top: 14px;
    border-top: 1px solid var(--line);
  }
  .rw-row {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 12px;
    width: 100%;
    padding: 11px 16px;
    border: 0;
    border-bottom: 1px solid var(--line);
    background: none;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
    outline: none;
    transition:
      background 110ms ease-out,
      box-shadow 110ms ease-out;
  }
  .rw-row:hover:not(:disabled),
  .rw-row:focus-visible {
    background: color-mix(in srgb, var(--accent) 7%, transparent);
    box-shadow: inset 2px 0 0 color-mix(in srgb, var(--accent) 55%, transparent);
  }
  .rw-row.on {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .rw-row:active:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 20%, transparent);
  }
  .rw-row:disabled {
    cursor: default;
  }
  .rw-row.picked {
    background: color-mix(in srgb, var(--done) 12%, transparent);
    box-shadow: inset 2px 0 0 var(--done);
  }
  .rw-key {
    flex: none;
    margin-top: 1px;
    padding: 0 5px;
    border: 1px solid var(--line2);
    border-radius: 4px;
    font: 10.5px/16px var(--mono);
    color: var(--dim);
  }
  .rw-row.on .rw-key,
  .rw-row:hover:not(:disabled) .rw-key,
  .rw-row:focus-visible .rw-key {
    border-color: color-mix(in srgb, var(--accent) 60%, var(--line2));
    color: var(--accent-ink);
  }
  .rw-what {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }
  .rw-title {
    font-size: 14px;
  }
  .rw-sub {
    font-size: 12px;
    color: var(--ink2);
  }
  .rw-enter {
    flex: none;
    align-self: center;
    font: 500 10px var(--mono);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--dim);
    white-space: nowrap;
  }
  .rw-row.on .rw-enter {
    color: var(--accent-ink);
  }
  .rw-row.picked .rw-enter {
    color: var(--done);
  }
  .rw-foot {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 16px 11px;
  }
  .rw-hint {
    font: 500 10px var(--mono);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .rw-cancel {
    margin-left: auto;
  }
  .rw-go {
    transition:
      filter 110ms ease-out,
      transform 90ms ease-out,
      box-shadow 110ms ease-out;
  }
  .rw-go:hover:not(:disabled),
  .rw-go:focus-visible {
    filter: brightness(1.08);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 22%, transparent);
  }
  .rw-go:active:not(:disabled) {
    transform: translateY(1px) scale(0.985);
  }
  .rw-scan {
    display: none;
  }

  @media (prefers-reduced-motion: no-preference) {
    :global(:where(:root:not([data-layout="classic"]))) .rw-scrim {
      animation: rw-veil 140ms ease-out;
    }
    :global(:where(:root:not([data-layout="classic"]))) .rw-card {
      animation: rw-rise 180ms cubic-bezier(0.2, 0.8, 0.2, 1);
    }
    :global(:where(:root:not([data-layout="classic"]))) .rw-scan {
      display: block;
      position: absolute;
      left: 0;
      right: 0;
      top: 0;
      height: 2px;
      pointer-events: none;
      background: linear-gradient(90deg, transparent, var(--accent), transparent);
      opacity: 0;
      animation: rw-scan 520ms 80ms ease-out;
    }
  }
  @keyframes rw-veil {
    from {
      opacity: 0;
    }
  }
  @keyframes rw-rise {
    from {
      opacity: 0;
      transform: translateY(8px) scale(0.985);
    }
  }
  @keyframes rw-scan {
    0% {
      opacity: 0.9;
      transform: translateY(0);
    }
    100% {
      opacity: 0;
      transform: translateY(320px);
    }
  }

  /* Classic: the plain dialog's card (ConfirmDialog's), no glass, no kicker glow. */
  :global(:root[data-layout="classic"]) .rw-card {
    border-color: var(--line2);
    background: var(--panel, var(--raised));
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.5);
  }
  :global(:root[data-layout="classic"]) .rw-kicker {
    color: var(--ink2);
  }
  :global(:root[data-layout="classic"]) .rw-wait {
    display: none;
  }
  :global(:root[data-layout="classic"]) h2 {
    font: 500 22px var(--serif);
  }
</style>
