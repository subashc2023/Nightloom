<script lang="ts">
  /**
   * Item 1151: the answers he staged with a question card's *Add to reply*, as chips over the message box —
   * Jarvis's corner brackets in amber, the question's first line in small mono caps, his answer under it. The
   * chip says where it goes ("at the end", "after “…”"); Send carries each, at its place, as the question
   * quoted and his answer (`stagedMessage`). × takes it out and the card is back; ⌘Z (focus outside a text
   * box) puts it back; a click takes it out and reopens the card with his pick, to change it.
   */
  import Icon from "./Icon.svelte";
  import MathText from "./MathText.svelte";
  import { noteLabel } from "./passageComments";
  import { tip } from "./tip";
  import { classic } from "./layout.svelte";
  import { readDraft, setDraftAttachments } from "./drafts.svelte";
  import { turnAskFilesKey } from "./answerFiles";
  import { seedAskDraft } from "./TurnAsk.svelte";
  import { hasDroppedStaged, stagedIn, stagedLabel, undoUnstage, unstage, type StagedAnswer } from "./stagedAnswers.svelte";
  import type { Attachment } from "./types";

  let { boxKey }: { boxKey: string } = $props();

  const list = $derived(stagedIn(boxKey));
  const text = $derived(readDraft(boxKey).text);

  /** The card's key for a staged answer (TurnAskHost's `idBase`). */
  const cardKey = (a: StagedAnswer): string => `ta-${a.whose}-${a.index}`;

  /** The answer's files go back from the box to its card (those still in the box). */
  function filesBack(a: StagedAnswer): void {
    if (!a.files.length) return;
    const box = readDraft(boxKey).attachments;
    const mine = box.filter((f) => a.files.includes(f.id));
    if (!mine.length) return;
    setDraftAttachments(
      boxKey,
      box.filter((f) => !a.files.includes(f.id)),
    );
    const fk = turnAskFilesKey(cardKey(a));
    setDraftAttachments(fk, [...readDraft(fk).attachments, ...mine.map((f) => ({ ...f }) as Attachment)]);
  }
  /** ⌘Z: the files go with it into the box again (those still on its card). */
  function filesIn(a: StagedAnswer): void {
    if (!a.files.length) return;
    const fk = turnAskFilesKey(cardKey(a));
    const card = readDraft(fk).attachments;
    const mine = card.filter((f) => a.files.includes(f.id));
    if (!mine.length) return;
    setDraftAttachments(
      fk,
      card.filter((f) => !a.files.includes(f.id)),
    );
    setDraftAttachments(boxKey, [...readDraft(boxKey).attachments, ...mine.map((f) => ({ ...f }) as Attachment)]);
  }

  function drop(a: StagedAnswer): void {
    const gone = unstage(boxKey, a.id);
    if (gone) filesBack(gone);
    // Focus leaves the text boxes so ⌘Z is ours, not a box's own undo (item 1149's rule).
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  }
  function reopen(a: StagedAnswer): void {
    const gone = unstage(boxKey, a.id, false);
    if (!gone) return;
    filesBack(gone);
    seedAskDraft(cardKey(gone), gone);
  }
  function onUndo(e: KeyboardEvent): void {
    if (e.key.toLowerCase() !== "z" || !(e.metaKey || e.ctrlKey) || e.shiftKey || e.altKey) return;
    if (e.defaultPrevented || !hasDroppedStaged(boxKey)) return;
    const el = document.activeElement;
    if (el instanceof HTMLElement && (el.isContentEditable || el.closest(".cm-editor") || /^(TEXTAREA|INPUT|SELECT)$/.test(el.tagName))) return;
    e.preventDefault();
    const back = undoUnstage(boxKey);
    if (back) filesIn(back);
  }

  /** Where in his message it goes, for the hover. */
  function where(a: StagedAnswer): string {
    const at = Math.min(a.at ?? 0, text.length);
    if (!text.trim()) return "as your message";
    if (at >= text.trimEnd().length) return "after your words";
    if (at === 0 || !text.slice(0, at).trim()) return "before your words";
    const before = text.slice(0, at).replace(/\s+/g, " ").trim();
    return `after “${before.length > 24 ? `…${before.slice(-24)}` : before}”`;
  }
</script>

<svelte:window onkeydown={onUndo} />

{#if list.length > 0}
  <div class="ac-wrap" class:plain={classic()} data-answer-chips>
    {#each list as a (a.id)}
      <span class="ac-chip" data-answer-chip={a.id}>
        <i class="ac-br tl" aria-hidden="true"></i><i class="ac-br tr" aria-hidden="true"></i><i class="ac-br bl" aria-hidden="true"></i><i
          class="ac-br br"
          aria-hidden="true"
        ></i>
        <button
          type="button"
          class="ac-open"
          use:tip={`Your answer, added to your reply — goes ${where(a)} when you Send\nClick to change it`}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => reopen(a)}
        >
          <span class="ac-q">{stagedLabel(a.question)}</span>
          <!-- Item 1332: his answer (an Other or a comment he typed) with its maths typeset, as his sent message draws it. -->
          <span class="ac-a"><MathText text={noteLabel(a.answer, 60)} /></span>
        </button>
        <button
          type="button"
          class="ac-x"
          aria-label="Take this answer out of your reply"
          use:tip={"Take it out — the question card comes back\n⌘Z puts it back"}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => drop(a)}><Icon name="x" size={11} /></button
        >
      </span>
    {/each}
  </div>
{/if}

<style>
  .ac-wrap {
    max-width: 760px;
    margin: 0 auto 8px;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .ac-chip {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    min-width: 0;
    padding: 5px 4px 5px 11px;
    border: 1px solid color-mix(in srgb, var(--accent) 34%, var(--line2));
    border-radius: var(--r1, 4px);
    background: linear-gradient(180deg, color-mix(in srgb, var(--accent) 7%, var(--raised)), var(--raised));
    box-shadow: inset 0 1px 0 color-mix(in srgb, var(--accent) 20%, transparent);
    animation: ac-in 260ms cubic-bezier(0.2, 0.8, 0.2, 1) both;
  }
  @keyframes ac-in {
    from {
      opacity: 0;
      transform: translateY(4px) scale(0.96);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .ac-chip {
      animation: none;
    }
  }
  /* The card's corner brackets, small. */
  .ac-br {
    position: absolute;
    width: 6px;
    height: 6px;
    border: 0 solid var(--accent);
    pointer-events: none;
  }
  .ac-br.tl {
    top: -1px;
    left: -1px;
    border-top-width: 1.5px;
    border-left-width: 1.5px;
  }
  .ac-br.tr {
    top: -1px;
    right: -1px;
    border-top-width: 1.5px;
    border-right-width: 1.5px;
  }
  .ac-br.bl {
    bottom: -1px;
    left: -1px;
    border-bottom-width: 1.5px;
    border-left-width: 1.5px;
  }
  .ac-br.br {
    bottom: -1px;
    right: -1px;
    border-bottom-width: 1.5px;
    border-right-width: 1.5px;
  }
  .ac-open {
    all: unset;
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
    cursor: pointer;
    border-radius: 3px;
    padding: 1px 2px;
    transition: background 120ms ease;
  }
  .ac-open:hover {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }
  .ac-open:active {
    transform: translateY(1px);
  }
  .ac-open:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .ac-q {
    font: 500 10px var(--mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--accent-ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ac-a {
    font-size: 12.5px;
    color: var(--ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ac-x {
    all: unset;
    display: inline-grid;
    place-items: center;
    flex: none;
    width: 20px;
    height: 20px;
    border-radius: 4px;
    color: var(--dim);
    cursor: pointer;
    transition:
      background 120ms ease,
      color 120ms ease;
  }
  .ac-x:hover {
    background: var(--well);
    color: var(--ink);
  }
  .ac-x:active {
    transform: translateY(1px);
  }
  .ac-x:focus-visible {
    outline: 2px solid var(--accent);
  }
  /* Classic: a plain bordered chip, no brackets, sentence-case question. */
  .plain .ac-chip {
    background: transparent;
    border-color: var(--line2);
    box-shadow: none;
  }
  .plain .ac-br {
    display: none;
  }
  .plain .ac-q {
    font: 11px var(--sans);
    letter-spacing: 0;
    text-transform: none;
    color: var(--dim);
  }
</style>
