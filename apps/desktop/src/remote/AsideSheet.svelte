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
  import { onMount, type Snippet } from "svelte";
  // Item 1201: the answer's calls in order, and code blocks dressed, as the phone's main chat draws a reply.
  import { codeBlocks } from "./codeBlocks";
  import { takeBlockKey } from "../lib/codeBlockKeys";
  import { promptBox } from "./promptBox"; // Item 800: saved prompts after a `/`.
  import { typedMathBox } from "../lib/typedMathBox.svelte"; // Item 1250: typed maths, as the Mac's asides
  import { renderMarkdown } from "../lib/markdown";
  import MathText from "../lib/MathText.svelte";
  import PhoneUserText from "./PhoneUserText.svelte"; // Item 1210: his question drawn as his sent message is.
  // Item 820: pictures an aside's answer names, as under a chat's reply.
  import ReplyMedia from "../lib/ReplyMedia.svelte";
  import { replyMediaInline, stripMedia } from "../lib/replyMediaInline";
  // Item 770: a page an answer wrote, drawn where its block stands (asides mirror the chat).
  import { replyPages } from "../lib/replyPages";
  import { COPIED_MS, copyIconSvg } from "../lib/copyIcon";
  import { asideSegments, loadDraft, saveDraft, type Aside, type JoinedRow, type PastAside, type ToolRow } from "./client";
  import { missingSentence } from "./hosts";
  // Item 1054: the X on the answer's question box, as on the chat's newest reply (1032's phone box).
  import { loadPhoneDismissed, phoneAskX, savePhoneDismissed, toggled } from "./askDismissPhone";
  import { phoneStaged, type PhoneCardActs } from "./phoneAskCard";
  import { answerBlock } from "../lib/stagedAnswers.svelte";
  import { MID_TURN_TIP } from "./asideUpdates";
  import { phoneWhere, startingNote } from "../lib/startingNote";
  import BatchRows from "./BatchRows.svelte";
  import { keptOpen } from "../lib/keptFolds.svelte";
  import type { BatchRun } from "../lib/batchRun";
  // Item 1297c: the main chat's pieces around a reply — its line, sent files, Changes, live head, context dial.
  import { sentOf, shortModel } from "./client";
  import type { SentFile } from "../lib/sentFiles";
  import { turnChanges, type FileChange } from "./turnChanges";
  import { asideContext, asideReplyLine } from "./asideReply";
  import ContextDial from "../lib/ContextDial.svelte";

  interface Props {
    chat: string;
    title: string;
    /** The host serves asides (`features`). */
    available: boolean;
    /** Item 820: the host serves `/api/chats/{id}/media` (`reply_media`). */
    media?: boolean;
    /** `/api/state`'s `host`, for the sentence when it does not. */
    host?: string | null;
    /** Item 1310: the Mac's 1-minute load (`phoneLoad`), or null: the waiting line's "the Mac is busy". */
    load?: number | null;
    /** Item 1310 review: the chat's own host kind for the waiting line's wording ("serve": no "on the Mac");
     *  absent: `host`. */
    waitHost?: string | null;
    /** The aside asked from this page on this chat, if any. */
    aside: Aside | null;
    past: PastAside[] | null;
    problem: string | null;
    /** Item 786: the chat's cache, which the aside reads — its time left
     *  ("41 min"), "cold", or null with no clock. */
    cache?: string | null;
    /** Wave O: the chat chip's price (`next ≈ $0.37 · cold ≈ $4.32`), or null. */
    price?: string | null;
    /** Item 1266: the tokens the next ask re-sends of its own thread (in `price` already); 0 or none for a new one. */
    carry?: number | null;
    /** Item 1265: the tick's label when the thread the next question continues could add main-chat replies
     *  (`+ main chat updates · 5 replies · ≈ $0.04`, `asideUpdates.ts`); null hides the tick. */
    updates?: string | null;
    /** Resolves true when the Mac took the question. `addUpdates`: his tick on this message (item 1265). */
    onask: (text: string, addUpdates: boolean) => Promise<boolean>;
    onstop: () => void;
    /** Item 1278b: the batches this chat's asides started, and their Stop. */
    batches?: BatchRun[];
    onbatchstop?: (id: string) => Promise<void>;
    oncopy: (text: string) => void;
    /** Item 1201: the main chat's own tool box (Remote.svelte's `toolBox` snippet): a run of calls, folded past
     *  three, the chat menu's tool-call view, a subagent's steps under its Agent row. */
    toolBox?: Snippet<[ToolRow[], string, boolean]>;
    /** Item 1217: the card this aside waits on (a secret it asks for), drawn while it answers. */
    waitCard?: Snippet;
    /** Item 1292: what the next question tells the aside changed beside it (Remote.svelte's `PendingPhone`). */
    pending?: Snippet;
    /** Item 1297c: the main chat's sent-file chips (Remote.svelte's `sentChips`, backlog 343). */
    sentChips?: Snippet<[SentFile[]]>;
    /** Item 1308: the main chat's Google Sheet cards (Remote.svelte's `gsheetCards`), from the aside's calls. */
    gsheetCards?: Snippet<[ToolRow[]]>;
    /** Item 1297c: the main chat's Changes row (item 742), keyed `aside:<chat>:<seq>` / `aside-past:<chat>:<i>`. */
    changes?: Snippet<[FileChange[], string]>;
    /** Item 1297c: the main chat's live reply head (item 572), with the model — only in the look that draws it. */
    replyHead?: Snippet<[string | null]>;
    /** Item 1297c: the chat's model, for the head until the answer names its own. */
    model?: string | null;
    /** Item 1297c: the chat's limit card under an answer the usage limit stopped, with Continue (Remote's). */
    limitCard?: Snippet;
    /** Item 1297c: the chat's 85% stop card while a call waits at the line (passed only then; the Mac draws it in an
     *  aside's tab too). */
    budget?: Snippet;
    /** Item 1297c: the chat's context window, for the aside thread's dial. */
    ctxLimit?: number | null;
    /** Item 1297c (1285's open note): the wait card is up with its own Stop — the sheet's Stop would be a second. */
    stopOnCard?: boolean;
  }
  let { chat, title, available, media = false, host = undefined, load = null, waitHost = undefined, aside, past, problem, cache = null, price = null, carry = null, updates = null, onask, onstop, batches = [], onbatchstop = async () => {}, oncopy, toolBox = undefined, waitCard = undefined, pending = undefined, sentChips = undefined, gsheetCards = undefined, changes = undefined, replyHead = undefined, model = null, limitCard = undefined, budget = undefined, ctxLimit = null, stopOnCard = false }: Props = $props();

  // Item 1297c: the thread's context dial — its newest answer's, else the newest earlier one's (the thread it continues).
  const ctx = $derived(asideContext(aside?.figures ?? past?.[0]?.figures, ctxLimit));


  /** Item 1201: an answer's words and calls in the order they happened (the chat's `liveSegments`). Item 1273: and
   *  his messages that joined it, where the model read them. */
  const segsOf = (answer: string, tools: ToolRow[] | undefined, joined?: JoinedRow[]) => asideSegments(answer, tools, joined);

  // Item 1201: the main chat's row under a reply — Copy, and More for the rest. An aside's More: copy his question,
  // put it back in the box to change, or ask it again now. Which exchange's menu is open (`now` or a past index).
  let menuFor = $state<string | null>(null);
  let copiedQ = $state<string | null>(null);
  function copyWith(id: string, q: string): void {
    oncopy(q);
    copiedQ = id;
    setTimeout(() => (copiedQ = copiedQ === id ? null : copiedQ), COPIED_MS);
  }
  function editQuestion(q: string): void {
    // His own words already in the box stay, after the question (nothing typed is lost).
    text = text.trim() ? `${q}\n\n${text}` : q;
    saveDraft(key, text);
    menuFor = null;
    queueMicrotask(() => {
      asBox?.focus();
      asBox?.setSelectionRange(q.length, q.length);
    });
  }
  async function askAgain(q: string): Promise<void> {
    if (sending || asking) return;
    menuFor = null;
    const kept = text;
    text = q;
    await ask();
    // What did not go stays in the box: his own draft comes back.
    if (kept.trim()) text = text.trim() && text !== q ? text : kept;
    saveDraft(key, text);
  }

  const key = $derived(`aside:${chat}`);
  let text = $state("");
  let sending = $state(false);
  // Item 1265: "add main chat updates" — per message, off by default, off again after each send.
  let addUpdates = $state(false);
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
      if (await onask(q, addUpdates && !!updates)) {
        text = "";
        saveDraft(key, "");
        addUpdates = false;
      }
    } finally {
      sending = false;
    }
  }

  const asking = $derived(aside?.state === "asking");
  // Item 1283: when this exchange was first seen asking, and a clock while nothing has come — the starting line.
  let askedAt = $state<{ seq: number; at: number } | null>(null);
  let startTick = $state(Date.now());
  const quietAsk = $derived(!!asking && !!aside && !aside.answer && (aside.tools?.length ?? 0) === 0);
  $effect(() => {
    if (!quietAsk || !aside) return;
    if (askedAt?.seq !== aside.seq) askedAt = { seq: aside.seq, at: Date.now() };
    const id = setInterval(() => (startTick = Date.now()), 1_000);
    return () => clearInterval(id);
  });
  const startLine = $derived(
    quietAsk && askedAt ? startingNote({ since: askedAt.at, now: startTick, started: null, load, on: phoneWhere(waitHost ?? host) }) : null,
  );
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

{#snippet more(id: string, q: string)}
  <!-- Item 1201: the chat's More under a reply; here it opens the exchange's own menu. -->
  <button class="as-btn icon" class:on={menuFor === id} aria-label="More: copy, edit or ask your question again" aria-expanded={menuFor === id} onclick={() => (menuFor = menuFor === id ? null : id)}
    ><svg class="as-ico" viewBox="0 0 24 24" aria-hidden="true"><circle cx="5" cy="12" r="1.3" /><circle cx="12" cy="12" r="1.3" /><circle cx="19" cy="12" r="1.3" /></svg></button
  >
{/snippet}

{#snippet menu(id: string, q: string)}
  <div class="as-menu" role="menu" data-aside-menu={id}>
    <button class="as-mi" role="menuitem" onclick={() => copyWith(`q${id}`, q)}>{copiedQ === `q${id}` ? "Copied" : "Copy your question"}</button>
    <button class="as-mi" role="menuitem" onclick={() => editQuestion(q)}>Edit your question</button>
    <button class="as-mi" role="menuitem" disabled={sending || asking} onclick={() => void askAgain(q)}>Ask again</button>
  </div>
{/snippet}

<div class="as-head">
  <div class="as-title">Ask aside</div>
  {#if available && ctx}
    <!-- Item 1297c: the context dial, as the chat's header's — this aside's thread. -->
    <span class="as-dial" role="img" aria-label={ctx.words} title={ctx.words}>
      <ContextDial size={26} stroke={3} pad={4} minor={40} major={8} share={ctx.share} mark={ctxLimit ? Math.min(1, 300_000 / ctxLimit) : 1} value={ctx.value} label="Aside context" />
    </span>
  {/if}
</div>
<div class="as-sub">Beside “{title}” — the answer stays out of the chat.</div>
<!-- Item 786: the chat's cache, as its header line reads it — the aside reads the same. -->
{#if available && cache}<div class="as-cache" class:cold={cache === "cold"}>cache <b>{cache === "cold" ? "cold" : cache}</b>{cache === "cold" ? " · the ask writes it again" : " left"}{#if price}<span class="as-price">{" · "}{price}</span>{/if}{#if carry && carry > 0}<span class="as-price">{" · incl. this aside's own ~"}{carry >= 1000 ? `${(carry / 1000).toFixed(carry >= 10_000 ? 0 : 1)}k` : carry}{", re-sent each ask"}</span>{/if}</div>{/if}
{#if !available}
  <p class="as-note">{missingSentence(host, "This Mac's Nightloom is older than the phone page: update it to ask asides from here.")}</p>
{:else}
  {#if aside}
    <div class="as-card">
      <div class="as-q"><PhoneUserText text={aside.question} /></div>
      {#if asking && replyHead}{@render replyHead(shortModel(aside.figures?.model) || model)}{/if}
      {#if aside.answer || (aside.tools?.length ?? 0) > 0 || (aside.joined?.length ?? 0) > 0}
        {@const parts = segsOf(aside.answer, aside.tools, aside.joined)}
        {@const lastText = parts.map((x) => x.kind).lastIndexOf("text")}
        {#each parts as s, k (k)}
          {#if s.kind === "tools"}
            {#if toolBox}{@render toolBox(s.tools, `aside${aside.seq}.${k}`, asking)}{/if}
          {:else if s.kind === "joined"}
            <!-- Item 1273: his message that joined the running answer, where the model read it (the Mac draws it so). -->
            <div class="as-q as-joined" data-aside-joined><PhoneUserText text={s.text} /></div>
          {:else}
            <div
              class="as-md"
              use:codeBlocks={oncopy}
              use:replyPages={asking ? { off: true } : { copy: oncopy }}
              use:replyMediaInline={{ chat, off: !media }}
              use:phoneAskX={{ chat: `aside:${chat}`, at: String(aside.seq), last: !asking && k === lastText, keys: dismissedKeys, set: setDismissed, card }}
            >{@html renderMarkdown(s.text, { localImagesAsText: true })}</div>
          {/if}
        {/each}
        {#if media && !asking && aside.answer}<ReplyMedia items={stripMedia(aside.answer, [])} {chat} />{/if}
        {#if sentChips}{@render sentChips(sentOf(aside.tools ?? []))}{/if}
        {#if gsheetCards}{@render gsheetCards(aside.tools ?? [])}{/if}
        {#if changes && !asking}{@render changes(turnChanges(aside.tools ?? []), `aside:${chat}:${aside.seq}`)}{/if}
      {:else if asking}
        <span class="as-thinking"><i></i><i></i><i></i></span>
        <!-- Item 1283: a slow start says what it waits on. -->
        {#if startLine}<p class="as-tip" data-aside-starting>{startLine}</p>{/if}
      {/if}
      {#if asking && waitCard}{@render waitCard()}{/if}
      {#if aside.state === "failed" && aside.signedOut}
        <!-- Item 1296: the chat's signed-out notice, as the phone can give it: Sign in is the Mac's (a terminal there). -->
        <div class="as-signed-out" role="status" data-aside-signed-out>
          <b>Claude Code is signed out</b>
          <span>Sign in on the Mac (its aside shows Sign in), then ask again.</span>
          {#if !asking}<button class="as-btn" disabled={sending} onclick={() => void askAgain(aside!.question)}>Ask again</button>{/if}
          {#if aside.error}<small>{aside.error}</small>{/if}
        </div>
      {:else if aside.state === "failed" && !(aside.limit && limitCard)}<p class="as-problem">{aside.error ?? "The aside failed."}</p>{/if}
      {#if limitCard && aside.limit && !asking}{@render limitCard()}{/if}
      <!-- Item 1320: its stream ended before its result — the Mac aside's and the chat's "cut off · <why>". -->
      {#if aside.cutOff && aside.state === "done" && !asking}<p class="as-cut" data-aside-cut>cut off · {aside.cutOff}</p>{/if}
      <!-- Item 1265: where a pinned aside branched, when it matters. -->
      {#if aside.midTurn}<p class="as-tip" data-aside-tip="mid-turn">{MID_TURN_TIP}</p>{/if}
      {#if aside.notice}<p class="as-tip" data-aside-tip="notice">{aside.notice}</p>{/if}
      {#if aside.compacted !== undefined}
        <!-- Item 1297a (the 1297c report's #20): the model compacted the thread while answering — the chat's notice, and the summary it started from. -->
        <details class="as-tip as-compacted" data-aside-compacted>
          <summary>context compacted — earlier turns replaced by a summary</summary>
          {#if aside.compacted}<div class="as-md">{@html renderMarkdown(aside.compacted, { localImagesAsText: true })}</div>{/if}
        </details>
      {/if}
      <div class="as-actions">
        {#if asking}
          <span class="as-live">answering…</span>
          <span class="as-grow"></span>
          {#if !stopOnCard}<button class="as-btn" data-aside-stop onclick={onstop}>Stop</button>{/if}
        {:else if aside.answer}
          <!-- Item 1297c: the line under a chat's reply — model · tokens · $ · helpers. -->
          {@const line = asideReplyLine(aside.figures)}
          {#if line}<span class="as-line" data-aside-line>{line}</span>{/if}
          <span class="as-grow"></span>
          <button
            class="as-btn icon"
            aria-label={answerCopied ? "Copied" : "Copy the answer"}
            onclick={() => copyAnswer(aside!.answer)}>{@html copyIconSvg(answerCopied, 20)}</button
          >
        {/if}
        {#if !asking}
          {@render more("now", aside.question)}
        {/if}
      </div>
      {#if !asking && menuFor === "now"}{@render menu("now", aside.question)}{/if}
    </div>
  {/if}
  {#if budget}{@render budget()}{/if}
  {#if batches.length > 0}<BatchRows runs={batches} onstop={onbatchstop} />{/if}
  {#if pending}{@render pending()}{/if}
  <textarea
    class="as-box"
    bind:this={asBox}
    data-kept
    use:promptBox
    use:typedMathBox={{ key: `phone-aside:${chat}` }}
    rows="3"
    placeholder={asking ? "Wait for this answer…" : "A quick question, beside the chat…"}
    bind:value={text}
    oninput={() => saveDraft(key, text)}
    onkeydown={(e) => takeBlockKey(e, e.currentTarget)}
  ></textarea>
  {#if problem}<p class="as-problem">{problem}</p>{/if}
  <div class="as-actions">
    <!-- Item 1265: the main chat's replies since this aside's point go in only when he ticks it, per message. -->
    {#if updates && !asking}
      <button class="as-btn as-upd" class:on={addUpdates} role="switch" aria-checked={addUpdates} data-aside-updates onclick={() => (addUpdates = !addUpdates)}>{updates}</button>
    {/if}
    <span class="as-grow"></span>
    <button class="as-btn accent" disabled={!text.trim() || sending || asking} onclick={ask}>Ask</button>
  </div>
  {#if past && past.length > 0}
    <div class="as-label">Earlier asides</div>
    <div class="as-past">
      {#each past as p, i (i)}
        <!-- Full review should-fix 4: an earlier aside's fold is kept (session), so back from its Changes it is still open. -->
        <details use:keptOpen={{ key: `aside-past|${chat}|${past.length - i}|${p.question.slice(0, 80)}` }}>
          <summary><MathText text={p.question} /></summary>
          <small class="as-thread">{p.thread}</small>
          {#each segsOf(p.answer, p.tools, p.joined) as s, k (k)}
            {#if s.kind === "tools"}
              {#if toolBox}{@render toolBox(s.tools, `aside-past${i}.${k}`, false)}{/if}
            {:else if s.kind === "joined"}
              <div class="as-q as-joined" data-aside-joined><PhoneUserText text={s.text} /></div>
            {:else}
              <div class="as-md" use:codeBlocks={oncopy} use:replyPages={{ copy: oncopy }} use:replyMediaInline={{ chat, off: !media }}>{@html renderMarkdown(s.text, { localImagesAsText: true })}</div>
            {/if}
          {/each}
          {#if media}<ReplyMedia items={stripMedia(p.answer, [])} {chat} />{/if}
          {#if sentChips}{@render sentChips(sentOf(p.tools ?? []))}{/if}
          {#if gsheetCards}{@render gsheetCards(p.tools ?? [])}{/if}
          {#if changes}{@render changes(turnChanges(p.tools ?? []), `aside-past:${chat}:${i}`)}{/if}
          {#if p.cutOff}<p class="as-cut" data-aside-cut>cut off · {p.cutOff}</p>{/if}
          <div class="as-actions">
            {#if asideReplyLine(p.figures)}<span class="as-line" data-aside-line>{asideReplyLine(p.figures)}</span>{/if}
            <span class="as-grow"></span>
            <button class="as-btn icon" aria-label={copiedQ === `a${i}` ? "Copied" : "Copy the answer"} onclick={() => copyWith(`a${i}`, p.answer)}
              >{@html copyIconSvg(copiedQ === `a${i}`, 20)}</button
            >
            {@render more(`p${i}`, p.question)}
          </div>
          {#if menuFor === `p${i}`}{@render menu(`p${i}`, p.question)}{/if}
        </details>
      {/each}
    </div>
  {/if}
{/if}

<style>
  /* Item 1297c: the title row holds the thread's context dial at its right, as the chat's header does. */
  .as-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .as-head .as-title {
    flex: 1;
    min-width: 0;
  }
  .as-dial {
    display: inline-grid;
    place-items: center;
  }
  /* Item 1297c: the line under a chat's reply (Remote.svelte's `.reply-line`): small, dim, one line. */
  .as-line {
    font-size: 12px;
    color: var(--dim);
    font-variant-numeric: tabular-nums;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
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
  .as-tip {
    font-size: 12px;
    color: var(--dim);
    margin: 0;
  }
  .as-btn.as-upd {
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    opacity: 0.75;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .as-btn.as-upd.on {
    opacity: 1;
    color: var(--accent);
    border-color: var(--accent);
  }
  /* Item 1296: the Mac's signed-out notice's amber, as a block. */
  .as-signed-out {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    padding: 10px 12px;
    border: 1px solid var(--partial, #d9a441);
    border-left-width: 3px;
    border-radius: 6px;
    font-size: 14px;
  }
  .as-signed-out small {
    font-size: 12px;
    opacity: 0.75;
  }
  .as-problem {
    font-size: 14px;
    color: var(--failed);
    margin: 0;
  }
  /* Item 1320: the chat footer's stop note (.meta.stopped): small, the failed colour, wrapped. */
  .as-cut {
    font-size: 12px;
    color: var(--failed);
    margin: 0;
    overflow-wrap: anywhere;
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
  /* Item 1201: a code block's header (language, Copy) as the main chat's (Remote.svelte's `.md :global(.code-box)`
     rules, 300 A24 / item 402; codeBlocks.ts dresses both). */
  .as-md :global(.code-box) {
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--sheet);
    margin: 0.4em 0;
    overflow: hidden;
  }
  .as-md :global(.code-head) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 4px 0 12px;
    font-size: 12px;
    color: var(--dim);
    border-bottom: 1px solid var(--line);
    background: var(--well);
  }
  .as-md :global(.code-copy) {
    all: unset;
    cursor: pointer;
    display: inline-grid;
    place-items: center;
    width: 36px;
    height: 36px;
    color: var(--accent-ink);
  }
  .as-md :global(.code-body) {
    position: relative;
  }
  .as-md :global(.code-body pre) {
    margin: 0;
    border: 0;
    border-radius: 0;
    overflow-wrap: normal;
    -webkit-overflow-scrolling: touch;
  }
  .as-md :global(.code-body.more)::after {
    content: "";
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    width: 28px;
    pointer-events: none;
    background: linear-gradient(to right, transparent, var(--sheet));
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
  /* Item 1201: the exchange's menu — the sheet's own rows, highlighted on hover and press, opening with a short rise. */
  .as-btn.on {
    background: var(--well);
  }
  .as-btn:not(:disabled):hover {
    background: var(--well);
  }
  .as-btn:not(:disabled):active {
    transform: scale(0.97);
  }
  .as-btn.accent:not(:disabled):hover {
    background: var(--accent);
    filter: brightness(1.08);
  }
  .as-ico {
    width: 20px;
    height: 20px;
    fill: currentColor;
  }
  .as-menu {
    display: flex;
    flex-direction: column;
    background: var(--well);
    border: 1px solid var(--line);
    border-radius: 12px;
    overflow: hidden;
    animation: as-rise 0.16s ease-out;
  }
  .as-mi {
    all: unset;
    cursor: pointer;
    min-height: 44px;
    padding: 0 14px;
    display: flex;
    align-items: center;
    font-size: 15px;
  }
  .as-mi + .as-mi {
    border-top: 1px solid var(--line);
  }
  .as-mi:hover,
  .as-mi:active {
    background: var(--paper);
  }
  .as-mi:disabled {
    opacity: 0.4;
    cursor: default;
  }
  @keyframes as-rise {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .as-menu {
      animation: none;
    }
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
    /* Full review should-fix 4 (measured in WebKit, 390 px): the sheet is a flex column, and a child with overflow
       hidden may shrink to nothing — the list was cut at the sheet's foot and the sheet had nothing to scroll. */
    flex-shrink: 0;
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
