<script lang="ts">
  /**
   * The chat on screen's turn-end question (nightshift item 753), under its transcript where a waiting
   * call's card sits: drawn while the chat's last word is a reply holding an `<ask>` block and no turn runs
   * in it; gone once he answers (the card, the Needs-you view, the phone, or simply writing in the chat).
   */
  import TurnAsk from "./TurnAsk.svelte";
  import { app } from "./state.svelte";
  import { answerAsk, hereTarget, queuedAnswerOf } from "./needsBoard.svelte";
  import { chatRuns } from "./state.svelte";
  import { pendingAsk } from "./askTag";
  // Item 983: files on the answer, kept in the drafts store per card; they go with the answer's message.
  import { readDraft, removeAttachment, setDraftAttachments } from "./drafts.svelte";
  import { acceptFiles } from "./attachFiles.svelte";
  import { addToast } from "./state/toasts.svelte";
  import { chipsReady, turnAskFilesKey } from "./answerFiles";
  // Item 1032: the card's X — hidden in this chat (across a reload) until Show, Undo, or his next message.
  import { dismissAsk, isDismissed, reopenAsk } from "./askDismiss.svelte";
  import { tip } from "./tip";
  // Item 1151: Add to reply — the answer staged into the box as a chip, sent with his next message.
  import { stageAnswer, stagedFor, unstage } from "./stagedAnswers.svelte";
  import { seedAskDraft } from "./TurnAsk.svelte";

  import type { TurnAskSource } from "./transcriptSource.svelte";

  // Item 1054: an aside hands its own question here (`of`), so its card is this one — the X, "dismissed · show",
  // Undo and the kept half-typed answer — keyed to the aside; without `of`, the open chat's (the app's state).
  let { of = undefined }: { of?: TurnAskSource } = $props();

  // Item 922: an answer queued while the chat runs keeps its card (the pick shown, "queued") until the row goes.
  const queued = $derived(of ? null : queuedAnswerOf(app.activeSessionId));
  // Item 1116: ~~`hereAsk()`~~ — it also asks `app.view === "chat"`, a question about the window, not this
  // card: the host is drawn only inside the open chat's transcript, so with `app.view` left elsewhere (say "note")
  // while the chat is drawn, the card vanished and the reply's box was left with no X and no Other. Drawn ⇒ the chat
  // is on screen; only a running turn holds the card back.
  const here = $derived.by(() => {
    const id = app.activeSessionId;
    return !id || chatRuns(id) ? null : pendingAsk(app.events);
  });
  const pending = $derived(of ? of.pending : (here ?? (queued ? { ask: queued.ask, index: queued.index } : null)));
  /** Whose question it is: the chat's id, or the aside's key. */
  const whose = $derived(of ? of.key : app.activeSessionId);
  let sending = $state(false);
  const idBase = $derived(pending && whose ? `ta-${whose}-${pending.index}` : "");
  const filesKey = $derived(turnAskFilesKey(idBase));
  const chips = $derived(idBase ? readDraft(filesKey).attachments : []);
  const dismissed = $derived(!!pending && !queued && isDismissed(whose, pending.ask));
  /** Item 1151: the box its answer is staged into — the aside's, or the open chat's. */
  const boxKey = $derived(of ? (of.box ?? null) : app.activeSessionId);
  const stagedHere = $derived(pending && whose && !queued ? stagedFor(whose, pending.index, pending.ask.question) : null);
  function stage(answer: string, held: { picks: string[]; other: string; notes: Record<string, string> }): void {
    const key = boxKey;
    if (!pending || !whose || !key) return;
    const ask = pending.ask;
    const files = readDraft(filesKey).attachments;
    if (!chipsReady(files)) {
      addToast("A file is still converting — add it when it is ready");
      return;
    }
    // An answer to a question he had dismissed is an answer: its message carries no "dismissed" note.
    if (isDismissed(whose, ask)) reopenAsk(whose);
    // The card's files go into the box with it (they go with the message, as the card's Send sends them).
    const moved = files.map((f) => ({ ...f }));
    if (moved.length) {
      setDraftAttachments(key, [...readDraft(key).attachments, ...moved]);
      setDraftAttachments(filesKey, []);
    }
    // Its place: the box's remembered caret (the end of a selection), else the end of his text.
    const d = readDraft(key);
    const at = d.sel ? Math.min(d.sel.end, d.text.length) : d.text.length;
    const t = of ? null : hereTarget();
    stageAnswer(key, {
      whose,
      index: pending.index,
      question: ask.question,
      options: [...ask.options],
      answer,
      picks: held.picks,
      other: held.other,
      notes: held.notes,
      files: moved.map((f) => f.id),
      at,
      file: t && t.project ? { chat: t.chat, name: t.name, project: t.project, projectName: t.projectName } : null,
    });
  }
  /** "change" on the staged line: the chip leaves the box and the card is back with his pick. */
  function unstageHere(): void {
    const s = stagedHere;
    if (!s) return;
    const a = unstage(s.key, s.a.id, false);
    if (!a) return;
    const box = readDraft(s.key).attachments;
    const mine = box.filter((f) => a.files.includes(f.id));
    if (mine.length) {
      setDraftAttachments(
        s.key,
        box.filter((f) => !a.files.includes(f.id)),
      );
      setDraftAttachments(filesKey, [...readDraft(filesKey).attachments, ...mine]);
    }
    seedAskDraft(idBase, a);
  }
  function dismiss() {
    const chat = whose;
    if (!chat || !pending) return;
    const ask = pending.ask;
    dismissAsk(chat, ask, pending.index);
    // Item 923's stay for a toast with an action (12 s; hovering holds it), not a shorter one.
    addToast(`Question dismissed — your next message tells Claude${of ? " in this aside" : ""} you skipped it.`, {
      label: "Undo",
      run: () => {
        if (isDismissed(chat, ask)) reopenAsk(chat);
      },
    });
  }
  const note = $derived(
    of
      ? of.note
      : app.project
        ? "Your answer is sent as your next message, and filed as an answered blocker where this project keeps them."
        : "Your answer is sent as your next message.",
  );
  async function send(answer: string): Promise<void> {
    if (!pending) return;
    const ask = pending.ask;
    const key = filesKey;
    const files = readDraft(key).attachments;
    if (!chipsReady(files)) {
      addToast("A file is still converting — answer when it is ready");
      return;
    }
    sending = true;
    try {
      if (of) {
        // An answer to a question he had dismissed is an answer: its message carries no "dismissed" note.
        if (isDismissed(of.key, ask)) reopenAsk(of.key);
        if (await of.send(answer, [...files])) setDraftAttachments(key, []);
      } else if (await answerAsk(hereTarget(), ask, answer, [...files])) setDraftAttachments(key, []);
    } finally {
      sending = false;
    }
  }
</script>

{#if pending && whose && stagedHere}
  <!-- Item 1151: staged with Add to reply — in the card's place one quiet line; the chip is over the message box.
       It carries data-turn-ask so the reply's own <ask> box stays hidden, as the dismissed line's does. -->
  <div class="ta-dismissed" data-turn-ask={idBase} data-staged="1">
    <span class="ta-d-words">Answer added to your reply</span>
    <span class="ta-d-dot" aria-hidden="true">·</span>
    <button type="button" class="ta-d-show" use:tip={"Change the answer\nIt leaves your reply until you add it again"} onclick={unstageHere}>change</button>
  </div>
{:else if pending && whose && dismissed}
  <!-- Item 1032: in the card's place, one quiet line that brings it back (with any half-typed answer). It
       carries data-turn-ask so the reply's own <ask> box stays hidden (askSettled's "live"), never shown again. -->
  <div class="ta-dismissed" data-turn-ask={idBase} data-dismissed="1">
    <span class="ta-d-words">1 question dismissed</span>
    <span class="ta-d-dot" aria-hidden="true">·</span>
    <button type="button" class="ta-d-show" use:tip={"Show the question again\nNothing was sent"} onclick={() => reopenAsk(whose)}>show</button>
  </div>
{:else if pending && whose}
  {#key `${whose}:${pending.index}`}
    <TurnAsk
      ask={pending.ask}
      {idBase}
      {sending}
      queued={queued?.answer ?? null}
      {note}
      files={chips}
      onfiles={(list) => void acceptFiles(filesKey, list)}
      onunfile={(id) => removeAttachment(filesKey, id)}
      ondismiss={dismiss}
      onstage={boxKey ? stage : undefined}
      onsend={(answer) => void send(answer)}
    />
  {/key}
{/if}

<style>
  /* Item 1032: the dismissed card's line — small, dim, right where the card was; "show" is a quiet link-button
     that highlights on hover and press. */
  .ta-dismissed {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 10px 0 4px;
    font-size: 12px;
    color: var(--dim);
  }
  .ta-d-show {
    font: inherit;
    padding: 2px 8px;
    border: 1px solid var(--line2);
    border-radius: 999px;
    background: transparent;
    color: var(--ink2);
    cursor: pointer;
    transition:
      background 120ms ease,
      border-color 120ms ease,
      color 120ms ease;
  }
  .ta-d-show:hover {
    background: var(--well);
    color: var(--ink);
  }
  .ta-d-show:active {
    transform: translateY(1px);
  }
  .ta-d-show:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-dismissed {
    font: 11px var(--mono);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-d-show:hover {
    color: var(--accent-ink);
    border-color: color-mix(in srgb, var(--accent) 50%, var(--line2));
  }
</style>
