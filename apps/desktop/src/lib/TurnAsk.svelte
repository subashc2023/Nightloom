<script lang="ts" module>
  // What he has picked and typed on a card not yet sent, by card (chat + reply): the card is redrawn on a
  // tab switch or a return to the chat, and half-typed words must still be there (practices §7).
  interface AskDraft {
    picks: Record<number, string[]>;
    others: Record<number, string>;
    notes: Record<number, Record<string, string>>;
  }
  const drafts = new Map<string, AskDraft>();

  /** Item 1151: a staged answer's chip clicked — its card comes back with his pick, comment and Other words. */
  export function seedAskDraft(idBase: string, d: { picks: string[]; other: string; notes: Record<string, string> }): void {
    drafts.set(idBase, { picks: { 0: [...d.picks] }, others: { 0: d.other }, notes: { 0: { ...d.notes } } });
  }
</script>

<script lang="ts">
  /**
   * The turn-end question card (nightshift item 753): one question, one or two answers, kept under the chat
   * until he answers. It is the model's question card (354) with 712's comment on each option — the same
   * `AskQuestions`, handed `onquick`. Item 1081 (his words: "I clicked one of the answer choice and it
   * immediately just sent it"): a click or a number key only picks an answer; Send ↵ (or Enter with one
   * picked) sends its words; a comment typed on an option goes with it (`Label (note: …)`); Other is typed
   * and sent with Enter or Send. The host decides what
   * "send" does (the desktop: his next message + an answered blocker; the phone: his next message).
   */
  import AskQuestions from "./AskQuestions.svelte";
  import AskLock from "./AskLock.svelte";
  import Icon from "./Icon.svelte";
  import { tip } from "./tip";
  import { flyAnswer } from "./askMotion";
  import { answerText, isAnswered } from "./askQuestions";
  import type { Ask } from "./askTag";
  import { askStacks, pickedOption } from "./askSettled";
  import type { AskQuestion } from "./types";

  let {
    ask,
    idBase,
    onsend,
    sending = false,
    note = "",
    queued = null,
    files = [],
    onfiles,
    onunfile,
    ondismiss,
    onstage,
  }: {
    ask: Ask;
    /** Unique per card (chat + reply): element ids, and the key his unsent words are kept under. */
    idBase: string;
    onsend: (answer: string) => void;
    /** The answer is on its way: the card greys and takes no second click. */
    sending?: boolean;
    /** A line under the card: where the answer is filed. */
    note?: string;
    /** Item 922: his answer is held in the chat's queue (the chat is running): the card shows the pick as
     *  chosen and "queued", and takes no second answer until the row is sent or removed. */
    queued?: string | null;
    /** Item 983: files on the answer (the host's chips) — dropped or pasted on Other; without `onfiles` none attach. */
    files?: { id: number; name: string; pending?: boolean }[];
    onfiles?: (list: File[]) => void;
    onunfile?: (id: number) => void;
    /** Item 1032: the X at the card's top right — hide it without answering (the host keeps the dismissal and
     *  offers it back). Without it, no X. */
    ondismiss?: () => void;
    /** Item 1151: *Add to reply* (Shift+Enter) — the answer goes into his next message as a chip, not sent now.
     *  Given what the card holds, to reopen it as it was. Without it, no button. */
    onstage?: (answer: string, held: { picks: string[]; other: string; notes: Record<string, string> }) => void;
  } = $props();

  // (Read once, at mount: a function, so the prop is not captured as a stale value.)
  const keptDraft = (): AskDraft | undefined => drafts.get(idBase);
  const kept = keptDraft();
  let picks = $state<Record<number, string[]>>(kept?.picks ?? {});
  let others = $state<Record<number, string>>(kept?.others ?? {});
  let notes = $state<Record<number, Record<string, string>>>(kept?.notes ?? {});
  $effect(() => {
    drafts.set(idBase, { picks: $state.snapshot(picks), others: $state.snapshot(others), notes: $state.snapshot(notes) });
  });

  const questions = $derived<AskQuestion[]>([
    { question: ask.question, header: "needs you", options: ask.options.map((label) => ({ label })), multiSelect: false },
  ]);
  // A queued answer is shown as picked (a redrawn card starts from it); words that are none of the options
  // fill Other.
  $effect(() => {
    if (queued === null) return;
    const i = pickedOption(ask.options, queued);
    if (i >= 0) {
      picks[0] = [ask.options[i]];
      others[0] = "";
    } else {
      picks[0] = [];
      others[0] = queued;
    }
  });
  const ready = $derived(isAnswered(picks[0], others[0]));
  // Item 884 (option A, the stack rule): any answer past 40 characters stacks every answer full width.
  const stack = $derived(askStacks(ask.options));
  // Item 884b: Send ↵ sits at the card's foot, muted until an answer is picked or typed. Item 1081: in every
  // look (Rows, Buttons, Classic) — a click on an answer only picks it, so Send is always there.

  function toggle(i: number, label: string) {
    picks[i] = picks[i]?.[0] === label ? [] : [label];
    if (picks[i].length) others[i] = "";
  }
  function other(i: number, value: string) {
    others[i] = value;
    if (value.trim()) picks[i] = [];
  }
  let shell = $state<HTMLDivElement | null>(null);

  /** The picked answer's row, by its label (the click that picked it has not redrawn the card yet). */
  function pickedRow(): HTMLElement | null {
    const label = picks[0]?.[0];
    if (!label || !shell) return null;
    return [...shell.querySelectorAll<HTMLElement>(".aq-opt")].find((o) => o.querySelector(".aq-ol")?.textContent === label) ?? null;
  }

  function onquick() {
    if (sending) return;
    const answer = answerText(picks[0], others[0], notes[0]);
    if (!answer) return;
    drafts.delete(idBase);
    // Wave K (his pick, blocker 2031): the answer is carried down a thread into the message box and the card
    // folds to a receipt — a copy over the page; the real card goes as it always did.
    flyAnswer(shell, pickedRow(), answer);
    onsend(answer);
  }

  /** Item 1151: *Add to reply* — the card folds and shrinks into the message box, where its chip lands. */
  function onstageClick() {
    if (sending || !onstage) return;
    const answer = answerText(picks[0], others[0], notes[0]);
    if (!answer) return;
    const held = { picks: [...(picks[0] ?? [])], other: others[0] ?? "", notes: { ...(notes[0] ?? {}) } };
    drafts.delete(idBase);
    flyAnswer(shell, pickedRow(), answer, { stamp: "Added to reply", land: true });
    onstage(answer, held);
  }
  /** Shift+Enter anywhere on the card: Add to reply (Enter alone still sends). Item 1187 (his "the shift enter
   *  situation thing" does not work): ~~not in an option's comment~~ — there too; the comment's Shift+Enter typed
   *  nothing (its Enter never types a newline), so it was a dead key. */
  function onShiftEnter(e: KeyboardEvent) {
    if (!onstage || e.key !== "Enter" || !e.shiftKey || e.isComposing || e.keyCode === 229 || e.metaKey || e.ctrlKey || e.altKey) return;
    e.preventDefault();
    e.stopPropagation();
    if (ready && queued === null) onstageClick();
  }
  /** Item 1187: Enter with the focus on the card but outside a question (its text, its foot, the card itself after
   *  a click on it) sends, as Send ↵ says — the question's own keys (AskQuestions) have taken theirs first. */
  function onCardEnter(e: KeyboardEvent) {
    if (e.defaultPrevented || e.key !== "Enter" || e.shiftKey || e.isComposing || e.keyCode === 229 || e.metaKey || e.ctrlKey || e.altKey) return;
    const t = e.target as HTMLElement | null;
    if (t?.closest("button, textarea, input, a[href]")) return;
    e.preventDefault();
    if (ready && queued === null) onquick();
  }
  /** Item 1187: a click on the card's text keeps the keys on the card — WebKit leaves the focus on the page then,
   *  where Enter went to the message box (item 387) and Shift+Enter to nothing. */
  function holdFocus(e: MouseEvent) {
    const t = e.target as HTMLElement | null;
    if (!shell || t?.closest("button, textarea, input, label, a[href], [contenteditable]")) return;
    if (window.getSelection()?.toString()) return;
    shell.focus({ preventScroll: true });
  }
</script>

{#snippet dismissX()}
  <button type="button" class="ta-x" aria-label="Dismiss this question without answering" use:tip={"Dismiss — no answer sent\nShow brings it back"} onclick={() => ondismiss?.()}><Icon name="x" size={12} /></button>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="turn-ask lk-shell" class:sending={sending || queued !== null} data-queued={queued !== null ? "1" : undefined} data-turn-ask={idBase} data-stack={stack ? "1" : undefined} aria-busy={sending || queued !== null} bind:this={shell} tabindex="-1" data-keycard onkeydowncapture={onShiftEnter} onkeydown={onCardEnter} onclick={holdFocus}>
  <AskLock />
  <AskQuestions
    {questions}
    {idBase}
    {picks}
    {others}
    ontoggle={(i, label) => toggle(i, label)}
    onother={other}
    {notes}
    onnote={(i, label, value) => (notes[i] = { ...(notes[i] ?? {}), [label]: value })}
    {onquick}
    files={{ 0: files }}
    onfiles={onfiles ? (_i, list) => onfiles(list) : undefined}
    onunfile={(_i, id) => onunfile?.(id)}
    tail={ondismiss && queued === null && !sending ? dismissX : undefined}
  />
  {#if queued !== null}
    <div class="ta-foot"><div class="ta-note">Queued — it goes when the running work allows. Remove it from the queue under the message box to answer differently.</div></div>
  {:else}
    <div class="ta-foot">
      {#if note}<div class="ta-note">{note}</div>{/if}
      {#if onstage}
        <button
          type="button"
          class="ta-stage"
          disabled={!ready || sending}
          use:tip={"Add to reply — goes into your message, not sent yet\nShift+Enter"}
          onclick={onstageClick}>Add to reply <span class="ta-k">⇧↵</span></button
        >
      {/if}
      <button type="button" class="ta-send" disabled={!ready || sending} onclick={onquick}>{sending ? "Sending…" : "Send ↵"}</button>
    </div>
  {/if}
</div>

<style>
  /* Item 1187: focused by a click on its text (so its keys stay its own); no ring for that. */
  .turn-ask:focus {
    outline: none;
  }
  .turn-ask {
    margin: 14px 0 6px;
    padding: 14px 16px;
    border: 1px solid var(--line2);
    border-radius: 12px;
    background: var(--sheet);
    container-type: inline-size;
  }
  /* A narrow column (390): Jarvis's tracked uppercase header clipped to "NEEDS YO" beside the button;
     tighter tracking keeps it whole on one line (Classic's header is sentence case and already fits). */
  /* Item 1151: a narrow card (an aside's 390) drops the key hint from Add to reply, so both buttons fit beside the note. */
  @container (max-width: 440px) {
    .ta-k {
      display: none;
    }
  }
  @container (max-width: 400px) {
    :global(:where(:root:not([data-layout="classic"]))) .turn-ask :global(.aq-one) {
      letter-spacing: 0.04em;
    }
  }
  /* Item 1032: the X at the strip's right — quiet until hovered, highlighted on hover and press. */
  .ta-x {
    flex: none;
    display: inline-grid;
    place-items: center;
    width: 24px;
    height: 24px;
    margin-right: -4px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: var(--dim);
    cursor: pointer;
    transition:
      background 120ms ease,
      border-color 120ms ease,
      color 120ms ease;
  }
  .ta-x:hover {
    color: var(--ink);
    background: var(--well2, var(--well));
    border-color: var(--line2);
  }
  .ta-x:active {
    transform: translateY(1px);
    background: var(--well);
  }
  .ta-x:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-x:hover {
    color: var(--accent-ink);
    border-color: color-mix(in srgb, var(--accent) 50%, var(--line2));
    box-shadow: var(--glow-main, none);
  }
  .turn-ask.sending {
    opacity: 0.6;
    pointer-events: none;
  }
  .ta-send {
    font: inherit;
    font-size: 12.5px;
    padding: 4px 12px;
    border-radius: 999px;
    border: 1px solid var(--accent-ink);
    background: var(--accent-soft);
    color: var(--accent-ink);
    cursor: pointer;
    white-space: nowrap;
    flex: none;
  }
  .ta-send:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .ta-note {
    font-size: 12px;
    color: var(--dim);
  }
  /* Item 884b: the card's foot — the hint line, and Send ↵ right-aligned beside it. */
  .ta-foot {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 10px;
  }
  .ta-foot .ta-send {
    margin-left: auto;
  }
  /* Item 1151: Add to reply sits left of Send (Send stays the primary): the pair right-aligned together. */
  .ta-foot .ta-stage + .ta-send {
    margin-left: 0;
  }
  .ta-stage {
    margin-left: auto;
    font: inherit;
    font-size: 12.5px;
    padding: 4px 12px;
    border-radius: 999px;
    border: 1px solid var(--line2);
    background: transparent;
    color: var(--ink2);
    cursor: pointer;
    white-space: nowrap;
    flex: none;
    transition:
      background 140ms ease,
      border-color 140ms ease,
      color 140ms ease,
      box-shadow 180ms ease;
  }
  .ta-stage:hover:not(:disabled) {
    background: var(--well);
    color: var(--ink);
  }
  .ta-stage:active:not(:disabled) {
    transform: translateY(1px);
  }
  .ta-stage:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .ta-stage:disabled {
    opacity: 0.45;
    cursor: default;
  }
  /* Jarvis: Send's outline twin — same 32 px, corner and type; an amber edge and amber words on the dark
     glass; a faint amber wash and glow on hover. */
  :global(:where(:root:not([data-layout="classic"]))) .ta-stage {
    min-height: 32px;
    padding: 0 14px;
    border-radius: var(--r1);
    border: 1px solid color-mix(in srgb, var(--accent) 70%, var(--line2));
    background: transparent;
    color: var(--accent-ink);
    font: 600 13px var(--sans);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-stage:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    border-color: var(--accent);
    color: var(--accent-ink);
    box-shadow: var(--glow-main, none);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-stage:disabled {
    border-color: color-mix(in srgb, var(--accent) 22%, var(--line2));
    color: color-mix(in srgb, var(--accent-ink) 45%, var(--dim));
  }
  /* Item 884, both looks (884b: Settings → Appearance → Question cards, askCardLook.svelte.ts): in Jarvis the
     card is the question box's and the hand-off card's glass — the amber-tinted top and thin amber edge.
     Rows (the default) keeps AskQuestions' rows. Buttons (`data-askcard="buttons"`, the rules at the end)
     makes the answers the box's buttons (src/askLook.css): the number key first, no radio dot (a click
     picks; item 1081: Send ↵ sends), side by side while short; once any answer passes 40 characters (`data-stack`), all stack full
     width. Other and an option's comment field always take a full row. Classic keeps the rules above. */
  :global(:where(:root:not([data-layout="classic"]))) .turn-ask {
    border: 1px solid color-mix(in srgb, var(--accent) 38%, var(--line2));
    border-radius: var(--r2);
    background: linear-gradient(180deg, color-mix(in srgb, var(--accent) 6%, var(--raised)), var(--raised) 64%);
    box-shadow:
      inset 0 1px 0 color-mix(in srgb, var(--accent) 24%, transparent),
      0 10px 28px -8px rgba(0, 0, 0, 0.5);
    /* The sticky header strip's fill: the glass's tinted top, so no band shows under it. */
    --aq-bg: color-mix(in srgb, var(--accent) 6%, var(--raised));
  }
  /* Item 884b (his "The one thing i dont like is the send answer button"; blocker 2247): Send ↵ at the foot,
     right of the hint line, drawn like the composer's Send — 32 px, its corner, 13 px type — filled amber
     with dark text once an answer is picked or typed; muted (the dark bulb, a dim edge) until then. */
  :global(:where(:root:not([data-layout="classic"]))) .ta-send {
    min-height: 32px;
    padding: 0 16px;
    border-radius: var(--r1);
    border: 1px solid var(--accent);
    background: var(--accent);
    color: var(--on-accent);
    font: 600 13px var(--sans);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.22),
      var(--glow-main, none);
    transition:
      background 140ms ease,
      border-color 140ms ease,
      box-shadow 180ms ease;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-send:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 86%, #fff);
    border-color: color-mix(in srgb, var(--accent) 86%, #fff);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-send:active:not(:disabled) {
    transform: translateY(1px);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-send:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-send:disabled {
    background: var(--term);
    border-color: color-mix(in srgb, var(--accent) 22%, var(--line2));
    color: color-mix(in srgb, var(--accent-ink) 45%, var(--dim));
    box-shadow: none;
    opacity: 1;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ta-note {
    font: 11px var(--mono);
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opts) {
    flex-direction: row;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 8px;
    margin-left: 0;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick) {
    align-items: flex-start;
    gap: 9px;
    max-width: 100%;
    min-height: 30px;
    box-sizing: border-box;
    margin: 0;
    padding: 5px 8px 5px 7px;
    border: 1px solid var(--line2);
    border-radius: var(--r1);
    background: var(--well);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick .aq-mk) {
    display: none;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick .aq-ot) {
    flex: 0 1 auto;
    padding-right: 4px;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick .aq-ol) {
    font-size: 13.5px;
    font-weight: 500;
    line-height: 18px;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick .aq-k) {
    order: -1;
    display: inline-grid;
    place-items: center;
    min-width: 18px;
    height: 18px;
    box-sizing: border-box;
    margin: 0;
    padding: 0 4px;
    border: 1px solid var(--line2);
    border-radius: 3px;
    background: var(--term);
    line-height: 1;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick .aq-cb) {
    height: 18px;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick:hover),
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick:has(.aq-in:focus-visible)) {
    outline: none;
    border-color: color-mix(in srgb, var(--accent) 70%, var(--line2));
    background: var(--well2);
    box-shadow:
      inset 0 0 10px color-mix(in srgb, var(--accent) 12%, transparent),
      var(--glow-main, none);
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick:hover .aq-ol),
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick:has(.aq-in:focus-visible) .aq-ol) {
    color: var(--accent-ink);
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick:hover .aq-k) {
    border-color: color-mix(in srgb, var(--accent) 60%, var(--line2));
    color: var(--accent-ink);
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-opt.quick.on) {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent-soft) 70%, var(--well));
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-other),
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask :global(.aq-cm) {
    flex: 1 0 100%;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask[data-stack] :global(.aq-opts) {
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask[data-stack] :global(.aq-opt.quick) {
    width: 100%;
    padding-top: 6px;
    padding-bottom: 6px;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .turn-ask[data-stack] :global(.aq-opt.quick .aq-ot) {
    flex: 1 1 auto;
  }
</style>
