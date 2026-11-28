<script lang="ts">
  /**
   * The chat on screen's turn-end question (nightshift item 753), under its transcript where a waiting
   * call's card sits: drawn while the chat's last word is a reply holding an `<ask>` block and no turn runs
   * in it; gone once he answers (the card, the Needs-you view, the phone, or simply writing in the chat).
   */
  import TurnAsk from "./TurnAsk.svelte";
  import { app } from "./state.svelte";
  import { answerAsk, hereAsk, hereTarget, queuedAnswerOf } from "./needsBoard.svelte";
  // Item 983: files on the answer, kept in the drafts store per card; they go with the answer's message.
  import { readDraft, removeAttachment, setDraftAttachments } from "./drafts.svelte";
  import { acceptFiles } from "./attachFiles.svelte";
  import { addToast } from "./state/toasts.svelte";
  import { chipsReady, turnAskFilesKey } from "./answerFiles";
  // Item 1032: the card's X — hidden in this chat (across a reload) until Show, Undo, or his next message.
  import { dismissAsk, isDismissed, reopenAsk } from "./askDismiss.svelte";
  import { tip } from "./tip";

  // Item 922: an answer queued while the chat runs keeps its card (the pick shown, "queued") until the row goes.
  const queued = $derived(queuedAnswerOf(app.activeSessionId));
  const pending = $derived(hereAsk() ?? (queued ? { ask: queued.ask, index: queued.index } : null));
  let sending = $state(false);
  const idBase = $derived(pending && app.activeSessionId ? `ta-${app.activeSessionId}-${pending.index}` : "");
  const filesKey = $derived(turnAskFilesKey(idBase));
  const chips = $derived(idBase ? readDraft(filesKey).attachments : []);
  const dismissed = $derived(!!pending && !queued && isDismissed(app.activeSessionId, pending.ask));
  function dismiss() {
    const chat = app.activeSessionId;
    if (!chat || !pending) return;
    const ask = pending.ask;
    dismissAsk(chat, ask, pending.index);
    // Item 923's stay for a toast with an action (12 s; hovering holds it), not a shorter one.
    addToast("Question dismissed — your next message tells Claude you skipped it.", {
      label: "Undo",
      run: () => {
        if (isDismissed(chat, ask)) reopenAsk(chat);
      },
    });
  }
  const note = $derived(
    app.project ? "Your answer is sent as your next message, and filed as an answered blocker where this project keeps them." : "Your answer is sent as your next message.",
  );
</script>

{#if pending && app.activeSessionId && dismissed}
  <!-- Item 1032: in the card's place, one quiet line that brings it back (with any half-typed answer). It
       carries data-turn-ask so the reply's own <ask> box stays hidden (askSettled's "live"), never shown again. -->
  <div class="ta-dismissed" data-turn-ask={idBase} data-dismissed="1">
    <span class="ta-d-words">1 question dismissed</span>
    <span class="ta-d-dot" aria-hidden="true">·</span>
    <button type="button" class="ta-d-show" use:tip={"Show the question again\nNothing was sent"} onclick={() => reopenAsk(app.activeSessionId)}>show</button>
  </div>
{:else if pending && app.activeSessionId}
  {#key `${app.activeSessionId}:${pending.index}`}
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
      onsend={async (answer) => {
        const ask = pending.ask;
        const key = filesKey;
        const files = readDraft(key).attachments;
        if (!chipsReady(files)) {
          addToast("A file is still converting — answer when it is ready");
          return;
        }
        sending = true;
        try {
          if (await answerAsk(hereTarget(), ask, answer, [...files])) setDraftAttachments(key, []);
        } finally {
          sending = false;
        }
      }}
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
