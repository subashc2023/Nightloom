<script lang="ts">
  /**
   * An aside from the phone (item 246, wave 2C): a question asked beside
   * the chat — the Mac's aside card — whose answer streams in here and
   * never enters the chat's log. The answer arrives as `aside-event`s on
   * the page's stream (patch note 2C→2A); the page folds them into `aside`.
   *
   * The question box keeps his text per chat (`aside:<chat>` in the
   * composer's drafts) until the Mac takes it, so closing the sheet or a
   * refused ask loses nothing.
   */
  import { onMount } from "svelte";
  import { takeBlockKey } from "../lib/codeBlockKeys";
  import { promptBox } from "./promptBox"; // Item 800: saved prompts after a `/`.
  import { renderMarkdown } from "../lib/markdown";
  import MathText from "../lib/MathText.svelte";
  import PhoneUserText from "./PhoneUserText.svelte"; // Item 1210: his question drawn as his sent message is.
  // Item 820: pictures an aside's answer names, as under a chat's reply.
  import ReplyMedia from "../lib/ReplyMedia.svelte";
  import { replyMediaInline, stripMedia } from "../lib/replyMediaInline";
  // Item 770: a page an answer wrote, drawn where its block stands (asides mirror the chat).
  import { replyPages } from "../lib/replyPages";
  import { COPIED_MS, copyIconSvg } from "../lib/copyIcon";
  import { loadDraft, saveDraft, type Aside, type PastAside } from "./client";
  import { missingSentence } from "./hosts";
  // Item 1054: the X on the answer's question box, as on the chat's newest reply (1032's phone box).
  import { loadPhoneDismissed, phoneAskX, savePhoneDismissed, toggled } from "./askDismissPhone";
  import { phoneStaged, type PhoneCardActs } from "./phoneAskCard";
  import { answerBlock } from "../lib/stagedAnswers.svelte";

  interface Props {
    chat: string;
    title: string;
    /** The host serves asides (`features`). */
    available: boolean;
    /** Item 820: the host serves `/api/chats/{id}/media` (`reply_media`). */
    media?: boolean;
    /** `/api/state`'s `host`, for the sentence when it does not. */
    host?: string | null;
    /** The aside asked from this page on this chat, if any. */
    aside: Aside | null;
    past: PastAside[] | null;
    problem: string | null;
    /** Item 786: the chat's cache, which the aside reads — its time left
     *  ("41 min"), "cold", or null with no clock. */
    cache?: string | null;
    /** Wave O: the chat chip's price (`next ≈ $0.37 · cold ≈ $4.32`), or null. */
    price?: string | null;
    /** Resolves true when the Mac took the question. */
    onask: (text: string) => Promise<boolean>;
    onstop: () => void;
    oncopy: (text: string) => void;
  }
  let { chat, title, available, media = false, host = undefined, aside, past, problem, cache = null, price = null, onask, onstop, oncopy }: Props = $props();

  const key = $derived(`aside:${chat}`);
  let text = $state("");
  let sending = $state(false);
  // Copy is the copy icon (item 402), a check for COPIED_MS after a tap.
  let answerCopied = $state(false);
  function copyAnswer(answer: string): void {
    oncopy(answer);
    answerCopied = true;
    setTimeout(() => (answerCopied = false), COPIED_MS);
  }

  onMount(() => {
    text = loadDraft(key);
  });

  async function ask() {
    const q = text.trim();
    if (!q || sending) return;
    sending = true;
    try {
      if (await onask(q)) {
        text = "";
        saveDraft(key, "");
      }
    } finally {
      sending = false;
    }
  }

  const asking = $derived(aside?.state === "asking");

  // Item 1054: a question this aside's answer ends on folds to "1 question dismissed · show" with its X, kept in
  // this page's store under `aside:<chat>` + the exchange. A phone aside is one exchange — the next Ask is a new
  // aside — so no model waits to be told; the fold is his view alone.
  const store = () => (typeof localStorage === "undefined" ? null : localStorage);
  let dismissedKeys = $state<string[]>(loadPhoneDismissed(store()));
  function setDismissed(key: string, on: boolean) {
    dismissedKeys = toggled(dismissedKeys, key, on);
    savePhoneDismissed(dismissedKeys, store());
  }
  // Item 1154 on the phone: the aside's question is the one Jarvis card too. A phone aside is one exchange, so
  // its Send asks the next aside with the question quoted and his answer (the model sees what it answers); Add
  // to reply (item 1151) puts that into this box, where he can add to it before Ask.
  let asBox = $state<HTMLTextAreaElement | null>(null);
  const card: PhoneCardActs = {
    send: (q, answer) => {
      if (sending || asking) return;
      const kept = text;
      text = answerBlock({ question: q.question, answer });
      void ask().then(() => {
        // What did not go stays in the box, after his own words: nothing typed is lost.
        if (kept.trim()) text = text.trim() ? `${kept.trimEnd()}\n\n${text}` : kept;
        saveDraft(key, text);
      });
    },
    stage: (q, answer) => {
      const next = phoneStaged(text, asBox ? asBox.selectionEnd : null, q, answer);
      text = next.text;
      saveDraft(key, text);
      asBox?.setSelectionRange(next.caret, next.caret);
    },
  };
</script>

<div class="as-title">Ask aside</div>
<div class="as-sub">Beside “{title}” — the answer stays out of the chat.</div>
<!-- Item 786: the chat's cache, as its header line reads it — the aside reads the same. -->
{#if available && cache}<div class="as-cache" class:cold={cache === "cold"}>cache <b>{cache === "cold" ? "cold" : cache}</b>{cache === "cold" ? " · the ask writes it again" : " left"}{#if price}<span class="as-price">{" · "}{price}</span>{/if}</div>{/if}
{#if !available}
  <p class="as-note">{missingSentence(host, "This Mac's Nightloom is older than the phone page: update it to ask asides from here.")}</p>
{:else}
  {#if aside}
    <div class="as-card">
      <div class="as-q"><PhoneUserText text={aside.question} /></div>
      {#if aside.answer}
        <div
          class="as-md"
          use:replyPages={asking ? { off: true } : { copy: oncopy }}
          use:replyMediaInline={{ chat, off: !media }}
          use:phoneAskX={{ chat: `aside:${chat}`, at: String(aside.seq), last: !asking, keys: dismissedKeys, set: setDismissed, card }}
        >{@html renderMarkdown(aside.answer, { localImagesAsText: true })}</div>
        {#if media && !asking}<ReplyMedia items={stripMedia(aside.answer, [])} {chat} />{/if}
      {:else if asking}
        <span class="as-thinking"><i></i><i></i><i></i></span>
      {/if}
      {#if aside.state === "failed"}<p class="as-problem">{aside.error ?? "The aside failed."}</p>{/if}
      <div class="as-actions">
        {#if asking}
          <span class="as-live">answering…</span>
          <span class="as-grow"></span>
          <button class="as-btn" onclick={onstop}>Stop</button>
        {:else if aside.answer}
          <span class="as-grow"></span>
          <button
            class="as-btn icon"
            aria-label={answerCopied ? "Copied" : "Copy the answer"}
            onclick={() => copyAnswer(aside!.answer)}>{@html copyIconSvg(answerCopied, 20)}</button
          >
        {/if}
      </div>
    </div>
  {/if}
  <textarea
    class="as-box"
    bind:this={asBox}
    data-kept
    use:promptBox
    rows="3"
    placeholder={asking ? "Wait for this answer…" : "A quick question, beside the chat…"}
    bind:value={text}
    oninput={() => saveDraft(key, text)}
    onkeydown={(e) => takeBlockKey(e, e.currentTarget)}
  ></textarea>
  {#if problem}<p class="as-problem">{problem}</p>{/if}
  <div class="as-actions">
    <span class="as-grow"></span>
    <button class="as-btn accent" disabled={!text.trim() || sending || asking} onclick={ask}>Ask</button>
  </div>
  {#if past && past.length > 0}
    <div class="as-label">Earlier asides</div>
    <div class="as-past">
      {#each past as p, i (i)}
        <details>
          <summary><MathText text={p.question} /></summary>
          <small class="as-thread">{p.thread}</small>
          <div class="as-md" use:replyPages={{ copy: oncopy }} use:replyMediaInline={{ chat, off: !media }}>{@html renderMarkdown(p.answer, { localImagesAsText: true })}</div>
          {#if media}<ReplyMedia items={stripMedia(p.answer, [])} {chat} />{/if}
        </details>
      {/each}
    </div>
  {/if}
{/if}

<style>
  .as-cache {
    font-size: 12px;
    color: var(--dim);
    font-variant-numeric: tabular-nums;
  }
  .as-cache b {
    color: var(--accent);
    font-weight: 600;
  }
  .as-cache.cold b {
    color: var(--dim);
  }
  .as-title {
    font-weight: 600;
    font-size: 17px;
  }
  .as-sub,
  .as-note {
    font-size: 13px;
    color: var(--dim);
    margin: -6px 0 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .as-note {
    margin: 0;
    white-space: normal;
  }
  .as-problem {
    font-size: 14px;
    color: var(--failed);
    margin: 0;
  }
  .as-card {
    background: var(--paper);
    border-radius: 16px;
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    border-left: 3px solid var(--accent);
  }
  .as-q {
    font-size: 14px;
    color: var(--ink2);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .as-md {
    font-size: 15px;
    line-height: 1.5;
    overflow-wrap: anywhere;
    min-width: 0;
  }
  .as-md :global(p) {
    margin: 0.4em 0;
  }
  .as-md :global(pre) {
    overflow-x: auto;
    /* Item 1209: wraps as the main chat's code does (Remote.svelte `.md pre`). */
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    text-indent: 2ch each-line hanging;
    background: var(--well);
    border-radius: 10px;
    padding: 8px 10px;
    font-size: 13px;
  }
  .as-md :global(code) {
    font-family: var(--mono);
    font-size: 0.9em;
  }
  .as-live {
    font-size: 13px;
    color: var(--live);
  }
  .as-thinking {
    display: inline-flex;
    gap: 4px;
  }
  .as-thinking i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--dim);
    animation: as-blink 1.2s infinite;
  }
  .as-thinking i:nth-child(2) {
    animation-delay: 0.2s;
  }
  .as-thinking i:nth-child(3) {
    animation-delay: 0.4s;
  }
  @keyframes as-blink {
    50% {
      opacity: 0.25;
    }
  }
  .as-box {
    width: 100%;
    box-sizing: border-box;
    background: var(--well);
    color: inherit;
    border: 1px solid var(--line);
    border-radius: 12px;
    padding: 10px 12px;
    font: inherit;
    font-size: 16px;
    outline: none;
    resize: none;
  }
  .as-actions {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .as-grow {
    flex: 1;
  }
  .as-btn {
    all: unset;
    cursor: pointer;
    min-height: 44px;
    padding: 0 16px;
    display: inline-flex;
    align-items: center;
    border-radius: 12px;
    border: 1px solid var(--line2);
    font-size: 15px;
    box-sizing: border-box;
  }
  /* Item 402: an icon button is a square at the row's 44px tap height. */
  .as-btn.icon {
    width: 44px;
    padding: 0;
    justify-content: center;
  }
  .as-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .as-btn.accent {
    background: var(--accent);
    color: var(--on-accent);
    border-color: var(--accent);
    font-weight: 600;
  }
  .as-label {
    font-size: 13px;
    color: var(--dim);
    margin: 4px 0 -4px;
  }
  .as-past {
    background: var(--paper);
    border-radius: 16px;
    overflow: hidden;
  }
  .as-past details {
    padding: 10px 16px;
  }
  .as-past details + details {
    border-top: 1px solid var(--line);
  }
  .as-thread {
    font-size: 12px;
    color: var(--dim);
  }
  .as-past summary {
    cursor: pointer;
    font-size: 15px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
