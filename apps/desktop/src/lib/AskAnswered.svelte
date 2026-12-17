<script lang="ts">
  // The answered question (backlog 354, his pick: "I like how the tabs view of the answered portion looks
  // visually"): look B's quiet card under the AskUserQuestion call — an "Answered" chip, then each question's
  // header beside its answer. The answers are the ones he gave here (recorded by call id); a call answered on
  // the phone, or before 354, reads them back out of the CLI's result. Nothing readable → nothing drawn.
  import { app, type ToolCallView } from "./state.svelte";
  import type { AskQuestion } from "./types";
  import { answeredRows, answerParts, answersFromResult } from "./askQuestions";
  import { recordedAnswers } from "./askAnswers.svelte";
  import { tip } from "./tip";
  import MathText from "./MathText.svelte";

  import { askStacks, closedAskReason, closedPickText, numberKey, sendAskAnswer } from "./askSettled";
  // Item 859: `ended` — the reply this call is in is not streaming (its turn is over, or it is from the log).
  let { call, ended = false }: { call: ToolCallView; ended?: boolean } = $props();

  const questions = $derived.by<AskQuestion[]>(() => {
    const q = (call.input as { questions?: unknown } | null)?.questions;
    return Array.isArray(q) ? (q as AskQuestion[]) : [];
  });
  const labelsOf = (question: string): string[] =>
    questions.find((q) => q.question === question)?.options.map((o) => o.label) ?? [];
  const rows = $derived.by(() => {
    // Still waiting (its card may be drawn at the transcript's foot rather than under this row): no table yet.
    if (call.denied || app.pendingApprovals.some((a) => a.id === call.id)) return [];
    const mine = recordedAnswers(call.id)?.rows;
    if (mine && mine.length) return mine;
    return answeredRows(questions, answersFromResult(call.result?.content));
  });
  // Item 859: closed without his answer — the card says so and why, and its options still send.
  const waiting = $derived(app.pendingApprovals.some((a) => a.id === call.id));
  const closed = $derived(questions.length ? closedAskReason(call, rows.length > 0, waiting, ended) : null);
  let sent = $state(false);
  let card = $state<HTMLDivElement | null>(null);
  // Item 1081 (his words: "I clicked one of the answer choice and it immediately just sent it"): a click or a
  // number key only chooses an answer, per question; Send ↵ (or Enter with one chosen) sends the chosen words.
  let chosen = $state<Record<number, string>>({});
  const anyChosen = $derived(Object.keys(chosen).length > 0);
  function pick(i: number, label: string) {
    if (sent) return;
    chosen = { ...chosen, [i]: label };
  }
  function send() {
    if (sent || !card || !anyChosen) return;
    const several = questions.length > 1;
    const parts = questions.flatMap((q, i) => (chosen[i] ? [closedPickText(q.header || "Answer", chosen[i], several)] : []));
    const first = questions.findIndex((_q, i) => chosen[i]);
    const q = questions[first];
    if (sendAskAnswer(card, { answer: parts.join("\n"), ask: { question: q.question, options: q.options.map((o) => o.label) } })) sent = true;
  }
</script>

{#if closed}
  <div class="aa aa-closed" role="group" aria-label="a question that closed without your answer" bind:this={card}>
    <div class="aa-head">
      <span class="aa-chip aa-chip-closed">Closed — not answered</span>
      <span class="aa-sub">{questions.length === 1 ? "1 question" : `${questions.length} questions`}</span>
    </div>
    {#each questions as q, i (i)}
      <div class="aa-q">
        <div class="aa-qt">{q.question}</div>
        <!-- Item 884: 1–9 on a focused answer chooses that numbered answer (each shows its key); item 1081:
             choosing never sends — Enter with one chosen, or Send ↵, does. -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="aa-opts"
          data-stack={askStacks(q.options.map((o) => o.label)) ? "1" : undefined}
          onkeydown={(e) => {
            if (e.key === "Enter" && !e.isComposing && !e.metaKey && !e.ctrlKey && !e.altKey && anyChosen) {
              e.preventDefault();
              send();
              return;
            }
            const n = numberKey(e);
            const o = n ? q.options[n - 1] : undefined;
            if (!o) return;
            e.preventDefault();
            pick(i, o.label);
            (e.currentTarget as HTMLElement).querySelectorAll<HTMLButtonElement>(".aa-pick")[n - 1]?.focus();
          }}
        >
          {#each q.options as o (o.label)}
            <button
              type="button"
              class="aa-pick"
              class:on={chosen[i] === o.label}
              aria-pressed={chosen[i] === o.label}
              disabled={sent}
              onclick={(e) => {
                // A click (or Space / Enter on an answer not yet chosen) chooses; Enter on a chosen one sends.
                e.preventDefault();
                pick(i, o.label);
              }}>{o.label}</button
            >
          {/each}
        </div>
      </div>
    {/each}
    <div class="aa-foot">
      <div class="aa-why">{closed} {sent ? "Your pick was sent." : "Pick one, then Send ↵ sends it as your next message."}</div>
      {#if !sent}<button type="button" class="aa-send" disabled={!anyChosen} onclick={send}>Send ↵</button>{/if}
    </div>
  </div>
{:else if rows.length}
  <div class="aa" role="group" aria-label="your answers">
    <div class="aa-head">
      <span class="aa-chip"
        ><svg viewBox="0 0 16 16" width="11" height="11" aria-hidden="true"
          ><path
            d="M3.5 8.5l3 3 6-7"
            fill="none"
            stroke="currentColor"
            stroke-width="2.2"
            stroke-linecap="round"
            stroke-linejoin="round"
          /></svg
        > Answered</span
      >
      <span class="aa-sub">{rows.length === 1 ? "1 question" : `${rows.length} questions`}</span>
    </div>
    <table class="aa-table">
      <tbody>
        {#each rows as r, i (i)}
          <tr>
            <th scope="row" use:tip={r.question}>{r.header}</th>
            <td
              >{#each answerParts(r.answer, labelsOf(r.question)) as a, k (k)}<span class="aa-ans"><MathText text={a} /></span>{/each}</td
            >
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<style>
  .aa {
    margin: 6px 0 4px;
    border: 1px solid var(--line);
    border-radius: 12px;
    overflow: hidden;
    max-width: 100%;
    /* Item 859: settled cards are 851's filled look — no dot ground through them. */
    background: var(--raised);
    box-shadow:
      0 1px 2px rgba(0, 0, 0, 0.16),
      0 8px 22px -12px rgba(0, 0, 0, 0.45);
  }
  /* Item 884: two classes, so it beats `.aa-chip` below (the closed chip drew in the answered green). */
  .aa-chip.aa-chip-closed {
    background: var(--well);
    color: var(--dim);
  }
  .aa-q {
    padding: 8px 12px 2px;
    font-family: var(--sans);
    font-size: 13px;
  }
  .aa-qt {
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  .aa-opts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 6px;
  }
  .aa-pick {
    font: inherit;
    font-size: 12.5px;
    /* Item 884: a long answer that wraps reads left-aligned, not centred. */
    text-align: left;
    padding: 3px 12px;
    border-radius: 999px;
    border: 1px solid var(--accent-ink);
    background: var(--accent-soft);
    color: var(--accent-ink);
    cursor: pointer;
  }
  .aa-pick:disabled {
    opacity: 0.5;
    cursor: default;
  }
  /* Item 1081: the chosen answer (Classic: a filled pill) and the foot's Send ↵. */
  .aa-pick.on {
    background: var(--accent-ink);
    color: var(--raised);
  }
  .aa-foot {
    display: flex;
    align-items: center;
    gap: 12px;
    padding-right: 12px;
  }
  .aa-foot .aa-why {
    flex: 1;
    min-width: 0;
  }
  .aa-send {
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
  .aa-send:disabled {
    opacity: 0.45;
    cursor: default;
  }
  :global(:where(:root:not([data-layout="classic"]))) .aa-send {
    min-height: 28px;
    padding: 0 14px;
    border-radius: var(--r1);
    border: 1px solid var(--accent);
    background: var(--accent);
    color: var(--on-accent);
    font: 600 12.5px var(--sans);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.22),
      var(--glow-main, none);
    transition:
      background 140ms ease,
      border-color 140ms ease,
      box-shadow 180ms ease;
  }
  :global(:where(:root:not([data-layout="classic"]))) .aa-send:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 86%, #fff);
    border-color: color-mix(in srgb, var(--accent) 86%, #fff);
  }
  :global(:where(:root:not([data-layout="classic"]))) .aa-send:active:not(:disabled) {
    transform: translateY(1px);
  }
  :global(:where(:root:not([data-layout="classic"]))) .aa-send:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .aa-send:disabled {
    background: var(--term);
    border-color: color-mix(in srgb, var(--accent) 22%, var(--line2));
    color: color-mix(in srgb, var(--accent-ink) 45%, var(--dim));
    box-shadow: none;
    opacity: 1;
  }
  /* Item 884, Rows (option B, Console rows; the default — 884b, Settings → Appearance → Question cards): in Jarvis a closed card's answers are the question box's rows — a
     number, the answer, hairline rules; hover or focus draws the lock-on's amber edge and wash; item 1081: the chosen row says PICKED, Send ↵ sits at the foot —
     not tan pills. Classic keeps the pills above. */
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-closed .aa-opts {
    display: block;
    margin: 10px -12px 0;
    border-top: 1px solid var(--line);
    counter-reset: aa-pick;
  }
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-pick {
    counter-increment: aa-pick;
    position: relative;
    display: block;
    width: 100%;
    text-align: left;
    margin: 0;
    padding: 9px 80px 9px 44px;
    border: 0;
    border-bottom: 1px solid var(--line);
    border-radius: 0;
    background: none;
    color: var(--ink);
    font: 13.5px/1.4 var(--sans);
    overflow-wrap: anywhere;
  }
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-pick:last-child {
    border-bottom: 0;
  }
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-pick::before {
    content: counter(aa-pick);
    position: absolute;
    left: 12px;
    top: 10px;
    padding: 0 5px;
    border: 1px solid var(--line2);
    border-radius: 4px;
    font: 10.5px/16px var(--mono);
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-pick::after {
    /* Item 1081: a click only picks — the chosen row says so; Send ↵ is the foot's own button. */
    content: "Picked";
    position: absolute;
    right: 12px;
    top: 11px;
    font: 10px var(--mono);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--accent-ink);
    opacity: 0;
  }
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-pick:is(:hover, :focus-visible):not(:disabled) {
    outline: none;
    background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 11%, transparent), transparent 75%);
    box-shadow: inset 2px 0 0 var(--accent);
    color: var(--accent-ink);
  }
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-pick:is(:hover, :focus-visible):not(:disabled)::before {
    border-color: color-mix(in srgb, var(--accent) 60%, var(--line2));
    color: var(--accent-ink);
  }
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-pick.on::after {
    opacity: 1;
  }
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-pick.on {
    background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 16%, transparent), transparent 80%);
    box-shadow: inset 2px 0 0 var(--accent);
    color: var(--accent-ink);
  }
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-pick.on::before {
    border-color: var(--accent);
    color: var(--accent-ink);
  }
  :global(:where(:root:not([data-layout="classic"]):not([data-askcard="buttons"]))) .aa-closed .aa-foot {
    border-top: 1px solid var(--line);
  }
  /* Item 884, Buttons (option A, Control row, with the stack rule; `data-askcard="buttons"`): in Jarvis a closed card's answers are the
     question box's buttons (src/askLook.css) — a number key first, side by side while short; once any
     answer of a question passes 40 characters (`data-stack`), that question's answers stack full width.
     Hover or focus lights the edge amber; 1–9 on a focused answer sends that one. Classic keeps the pills. */
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .aa-closed .aa-opts {
    align-items: flex-start;
    gap: 8px;
    margin-top: 10px;
    counter-reset: aa-pick;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .aa-closed .aa-opts[data-stack] {
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .aa-pick {
    counter-increment: aa-pick;
    display: inline-flex;
    align-items: flex-start;
    gap: 9px;
    max-width: 100%;
    min-height: 30px;
    box-sizing: border-box;
    margin: 0;
    padding: 5px 12px 5px 7px;
    border: 1px solid var(--line2);
    border-radius: var(--r1);
    background: var(--well);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
    color: var(--ink);
    font: 500 13.5px/18px var(--sans);
    text-align: left;
    overflow-wrap: anywhere;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .aa-opts[data-stack] .aa-pick {
    display: flex;
    width: 100%;
    padding-top: 6px;
    padding-bottom: 6px;
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .aa-pick::before {
    content: counter(aa-pick);
    flex: none;
    display: inline-grid;
    place-items: center;
    min-width: 18px;
    height: 18px;
    box-sizing: border-box;
    padding: 0 4px;
    border: 1px solid var(--line2);
    border-radius: 3px;
    background: var(--term);
    font: 10.5px/1 var(--mono);
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .aa-pick:is(:hover, :focus-visible):not(:disabled) {
    outline: none;
    border-color: color-mix(in srgb, var(--accent) 70%, var(--line2));
    background: var(--well2);
    box-shadow:
      inset 0 0 10px color-mix(in srgb, var(--accent) 12%, transparent),
      var(--glow-main, none);
    color: var(--accent-ink);
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .aa-pick.on {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent-soft) 70%, var(--well));
    color: var(--accent-ink);
  }
  :global(:where(:root:not([data-layout="classic"])[data-askcard="buttons"])) .aa-pick:is(:hover, :focus-visible):not(:disabled)::before {
    border-color: color-mix(in srgb, var(--accent) 60%, var(--line2));
    color: var(--accent-ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .aa-closed .aa-why {
    font: 11px var(--mono);
  }
  .aa-why {
    padding: 8px 12px 10px;
    font-family: var(--sans);
    font-size: 12px;
    color: var(--dim);
  }
  .aa-head {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line);
  }
  .aa-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-family: var(--sans);
    font-size: 12px;
    border-radius: 999px;
    padding: 2px 9px;
    background: var(--done-soft);
    color: var(--done);
  }
  .aa-sub {
    font-family: var(--sans);
    font-size: 12px;
    color: var(--dim);
  }
  .aa-table {
    border-collapse: collapse;
    width: 100%;
    font-family: var(--sans);
    font-size: 13px;
  }
  .aa-table th {
    text-align: left;
    font-weight: 400;
    color: var(--dim);
    padding: 7px 12px;
    width: 1%;
    white-space: nowrap;
    vertical-align: top;
    font-size: 12.5px;
  }
  .aa-table td {
    padding: 4px 12px 4px 0;
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  .aa-ans {
    display: inline-block;
    background: var(--well);
    border-radius: 6px;
    padding: 1px 8px;
    margin: 2px 5px 2px 0;
  }
</style>
