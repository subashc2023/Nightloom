<script lang="ts">
  import { fitToText } from "./boxGrow";
  import { pasteLinks } from "./linkPaste";
  // The model's questions (`AskUserQuestion`), backlog 354 — his pick of 2026-10-13: "have the tabs at the top
  // and after each question there should be a next button, but then you can also just scroll and once you scroll
  // to like the next question, then it just goes to the next tab. I like the structure of inline in terms of how
  // the questions are asked." So: a tab strip on top (one tab per question, a check once answered), every
  // question inline below it in one scroll (look A's rows), a Next under each but the last, and the lit tab
  // follows the scroll. Drawn by the desktop card (ApprovalPrompt) and the phone's card (Remote); each host
  // keeps its own note, Answer and Skip, and owns `picks`/`others`.
  import type { Snippet } from "svelte";
  import { tip } from "./tip";
  import type { AskQuestion } from "./types";
  import { hasPreviews, isAnswered, keyPick, previewOption, spyIndex, type OptionNotes } from "./askQuestions";

  let {
    questions,
    idBase,
    picks,
    others,
    ontoggle,
    onother,
    notes = {},
    onnote,
    onquick,
    onenter,
    folded = false,
    tail,
    files = {},
    onfiles,
    onunfile,
  }: {
    questions: AskQuestion[];
    idBase: string;
    picks: Record<number, string[]>;
    others: Record<number, string>;
    ontoggle: (i: number, label: string, multi: boolean) => void;
    onother: (i: number, value: string) => void;
    /** Item 712: his comment on each option, question → label → text; the host owns it and sends it with
     *  the answer. Without `onnote` the options have no comment control. */
    notes?: Record<number, OptionNotes>;
    onnote?: (i: number, label: string, value: string) => void;
    /** Item 753: the turn-end card's send. Item 1081 (his words: "I clicked one of the answer choice and it
     *  immediately just sent it"): a click or a number key only picks an option; Enter with an answer picked
     *  (on an option or in Other) sends, as the host's Send ↵ does. */
    onquick?: (i: number) => void;
    /** Item 974: Enter with the focus on the card (not in Other or a comment) — the host sends if it can. */
    onenter?: () => void;
    folded?: boolean;
    tail?: Snippet;
    /** Item 975: files on each question's free-text answer (the host's chips); without `onfiles` none attach. */
    files?: Record<number, { id: number; name: string; pending?: boolean }[]>;
    onfiles?: (i: number, list: File[]) => void;
    onunfile?: (i: number, id: number) => void;
  } = $props();

  /** Item 975: files dropped or pasted on Other go to the host; text pastes stay text. */
  function takeFiles(i: number, list: FileList | null | undefined, e: Event): void {
    const got = Array.from(list ?? []);
    // Item 1338: a text paste with hyperlinks keeps them, as Markdown.
    if (got.length === 0 && e.type === "paste") pasteLinks(e as ClipboardEvent);
    if (!onfiles || got.length === 0) return;
    e.preventDefault();
    onfiles(i, got);
  }

  const many = $derived(questions.length > 1);
  let active = $state(0);
  let hover = $state<Record<number, string | null>>({});
  let root = $state<HTMLDivElement | null>(null);
  let strip = $state<HTMLDivElement | null>(null);
  const secs: (HTMLElement | null)[] = $state([]);
  const otherEls: (HTMLTextAreaElement | null)[] = $state([]);
  // Item 712: which options' comment fields are open (`i:label`); one with text in it stays open.
  let noteOpen = $state<Record<string, boolean>>({});
  const noteKey = (i: number, label: string) => `${i}:${label}`;
  const noteOf = (i: number, label: string) => notes[i]?.[label] ?? "";

  function toggleNote(i: number, label: string) {
    const k = noteKey(i, label);
    const open = !(noteOpen[k] || noteOf(i, label).trim() !== "");
    noteOpen[k] = open;
    if (open) queueMicrotask(() => document.getElementById(`${idBase}-q${i}-n-${label}`)?.focus());
  }

  /** Typing a comment picks its option: the comment is about that answer. */
  function typeNote(i: number, label: string, multi: boolean, el: HTMLTextAreaElement) {
    fitToText(el);
    if (el.value.trim() !== "" && !(picks[i] ?? []).includes(label)) ontoggle(i, label, multi);
    onnote?.(i, label, el.value);
  }

  // The box that scrolls the questions: the desktop card once it reaches its cap, else the transcript (or
  // the phone's page) — the nearest ancestor that scrolls.
  function scroller(): HTMLElement | null {
    let el = root?.parentElement ?? null;
    while (el) {
      const oy = getComputedStyle(el).overflowY;
      if ((oy === "auto" || oy === "scroll") && el.scrollHeight > el.clientHeight + 1) return el;
      el = el.parentElement;
    }
    return (document.scrollingElement as HTMLElement | null) ?? null;
  }

  const LINE = 28; // px under the strip at which a question counts as reached

  function spy() {
    const box = scroller();
    if (!box || !many) return;
    const top = box === document.scrollingElement ? 0 : box.getBoundingClientRect().top;
    const sh = strip?.getBoundingClientRect().height ?? 0;
    const tops = secs.slice(0, questions.length).map((s) => (s ? s.getBoundingClientRect().top - top - sh : 0));
    const atEnd = box.scrollTop + box.clientHeight >= box.scrollHeight - 2;
    active = spyIndex(tops, LINE, atEnd);
  }

  $effect(() => {
    if (!root || folded) return;
    // Scroll events do not bubble; listen in the capture phase on the document, which every scroller reaches.
    const on = () => spy();
    document.addEventListener("scroll", on, { capture: true, passive: true });
    return () => document.removeEventListener("scroll", on, { capture: true });
  });

  function reduced(): boolean {
    return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  }

  /** Bring question `j` up under the strip and put the keyboard on it. */
  function go(j: number) {
    if (j < 0 || j >= questions.length) return;
    active = j;
    const sec = secs[j];
    const box = scroller();
    if (sec && box) {
      const top = box === document.scrollingElement ? 0 : box.getBoundingClientRect().top;
      const sh = strip?.getBoundingClientRect().height ?? 0;
      const y = box.scrollTop + sec.getBoundingClientRect().top - top - sh - 6;
      box.scrollTo({ top: Math.max(0, y), behavior: reduced() ? "auto" : "smooth" });
    }
    const first = sec?.querySelector<HTMLInputElement | HTMLTextAreaElement>("input.aq-in, textarea.aq-otherin");
    first?.focus({ preventScroll: true });
  }

  function onKey(e: KeyboardEvent, i: number) {
    const q = questions[i];
    const t = e.target as HTMLElement;
    // Item 711: Other is a wrapping textarea now; Enter still never types a newline.
    const typing = t instanceof HTMLTextAreaElement || (t instanceof HTMLInputElement && t.type === "text");
    if (typing) {
      // Enter in Other moves on, as Next does; it never answers (the card's Answer is a deliberate click).
      if (e.key === "Enter" && !e.isComposing) {
        e.preventDefault();
        if (many && i < questions.length - 1) go(i + 1);
        else if (onquick && !e.shiftKey && isAnswered(picks[i], others[i])) onquick(i);
      }
      return;
    }
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (onquick && e.key === "Enter" && isAnswered(picks[i], others[i])) {
      e.preventDefault();
      onquick(i);
      return;
    }
    // Item 974: Enter on the card answers it, when the host says it can (every question answered).
    if (!onquick && onenter && e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      onenter();
      return;
    }
    const p = keyPick(e.key, q.options.length);
    if (!p) return;
    e.preventDefault();
    if ("option" in p) {
      const o = q.options[p.option];
      ontoggle(i, o.label, !!q.multiSelect);
      secs[i]?.querySelectorAll<HTMLInputElement>("input.aq-in")[p.option]?.focus();
    } else {
      otherEls[i]?.focus();
    }
  }

  /**
   * Item 974: a key that reached the host's box (the card focused on arrival, no question focused yet) is
   * the active question's — a digit picks its option, Enter sends. Returns whether it was taken.
   */
  export function hostKey(e: KeyboardEvent): boolean {
    if (folded || questions.length === 0) return false;
    if (e.key !== "Enter" && keyPick(e.key, questions[active]?.options.length ?? 0) === null) return false;
    onKey(e, Math.min(active, questions.length - 1));
    return e.defaultPrevented;
  }
</script>

{#snippet tick()}
  <svg viewBox="0 0 16 16" width="11" height="11" aria-hidden="true"
    ><path
      d="M3.5 8.5l3 3 6-7"
      fill="none"
      stroke="currentColor"
      stroke-width="2.2"
      stroke-linecap="round"
      stroke-linejoin="round"
    /></svg
  >
{/snippet}

<div class="aq" class:folded bind:this={root} data-keycard>
  <div class="aq-strip" bind:this={strip}>
    {#if many}
      <div class="aq-tabs" role="tablist" aria-label="the model's questions">
        {#each questions as q, i (i)}
          {@const ok = isAnswered(picks[i], others[i])}
          <button
            type="button"
            role="tab"
            class="aq-tab"
            class:on={!folded && i === active}
            class:ok
            aria-selected={!folded && i === active}
            aria-controls="{idBase}-q{i}"
            onclick={() => go(i)}
            ><span class="aq-tm">{#if ok}{@render tick()}{:else}{i + 1}{/if}</span>{q.header || `Question ${i + 1}`}</button
          >
        {/each}
      </div>
    {:else}
      <span class="aq-one"
        ><span class="aq-qm" aria-hidden="true">?</span>Claude asks{questions[0]?.header
          ? ` · ${questions[0].header}`
          : ""}</span
      >
    {/if}
    <span class="aq-sp"></span>
    {@render tail?.()}
  </div>

  {#if !folded}
    {#each questions as q, i (i)}
      {@const multi = !!q.multiSelect}
      {@const prev = hasPreviews(q)}
      {@const typed = (others[i] ?? "").trim() !== ""}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <section
        class="aq-q"
        id="{idBase}-q{i}"
        role="group"
        aria-labelledby="{idBase}-q{i}-t"
        bind:this={secs[i]}
        onfocusin={() => (active = i)}
        onkeydown={(e) => onKey(e, i)}
      >
        {#if many || multi}
          <div class="aq-h">
            {#if many}{i + 1} · {q.header || `Question ${i + 1}`}{/if}{#if multi}<span class="aq-any">pick any</span>{/if}
          </div>
        {/if}
        <div class="aq-text" id="{idBase}-q{i}-t">{q.question}</div>
        <div class="aq-body" class:split={prev}>
          <div class="aq-opts" role={multi ? "group" : "radiogroup"} aria-labelledby="{idBase}-q{i}-t">
            {#each q.options as o, k (o.label)}
              {@const on = (picks[i] ?? []).includes(o.label)}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
              <label
                class="aq-opt"
                class:on
                class:quick={!!onquick}
                onclick={(e) => {
                  // Item 1081: on the turn-end card a click only picks (never sends); the focus goes to the
                  // option so Enter then sends. The comment button is its own control.
                  if (!onquick || (e.target as HTMLElement).closest(".aq-cb")) return;
                  e.preventDefault();
                  if (!on) ontoggle(i, o.label, multi);
                  (e.currentTarget as HTMLElement).querySelector<HTMLInputElement>("input.aq-in")?.focus({ preventScroll: true });
                }}
                onmouseenter={() => (hover[i] = o.label)}
                onmouseleave={() => (hover[i] = null)}
              >
                <input
                  class="aq-in"
                  type={multi ? "checkbox" : "radio"}
                  name="{idBase}-q{i}"
                  checked={on}
                  onchange={() => ontoggle(i, o.label, multi)}
                  onfocus={() => (hover[i] = o.label)}
                  onblur={() => (hover[i] = null)}
                />
                <span class="aq-mk" class:sq={multi} aria-hidden="true"
                  >{#if on}{#if multi}{@render tick()}{:else}<i></i>{/if}{/if}</span
                >
                <span class="aq-ot">
                  <span class="aq-ol">{o.label}</span>
                  {#if o.description}<span class="aq-od">{o.description}</span>{/if}
                </span>
                {#if onnote}
                  {@const has = noteOf(i, o.label).trim() !== ""}
                  <button
                    type="button"
                    class="aq-cb"
                    class:has
                    aria-label="comment on {o.label}"
                    aria-expanded={!!noteOpen[noteKey(i, o.label)] || has}
                    use:tip={has ? "Your comment goes with this answer" : "Add a comment to this option — it goes with the answer"}
                    onclick={(e) => {
                      e.preventDefault();
                      toggleNote(i, o.label);
                    }}
                    ><svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true"
                      ><path
                        d="M2.5 3.5h11v7h-6l-3 2.5v-2.5h-2z"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.4"
                        stroke-linejoin="round"
                      /></svg
                    ></button
                  >
                {/if}
                <kbd class="aq-k" aria-hidden="true">{k + 1}</kbd>
              </label>
              {#if onnote && (noteOpen[noteKey(i, o.label)] || noteOf(i, o.label).trim() !== "")}
                <div class="aq-cm" class:on>
                  <textarea
                    class="aq-cmin"
                    id="{idBase}-q{i}-n-{o.label}"
                    rows="1"
                    value={noteOf(i, o.label)}
                    oninput={(e) => typeNote(i, o.label, multi, e.currentTarget)}
                    placeholder="A comment on “{o.label}” — goes with the answer"
                    aria-label="comment on {o.label}"
                    autocomplete="off"
                  ></textarea>
                </div>
              {/if}
            {/each}
            <label class="aq-opt aq-other" class:on={typed}>
              <span class="aq-mk" class:sq={multi} aria-hidden="true"
                >{#if typed}{#if multi}{@render tick()}{:else}<i></i>{/if}{/if}</span
              >
              <span class="aq-ot">
                {#if typed}<span class="aq-od">Other</span>{/if}
                <!-- Item 711 (his bug, 2026-11-15): wraps line by line and grows, ~~one line scrolling sideways~~. -->
                <textarea
                  class="aq-otherin"
                  rows="1"
                  value={others[i] ?? ""}
                  oninput={(e) => {
                    const el = e.currentTarget;
                    fitToText(el);
                    onother(i, el.value);
                  }}
                  bind:this={otherEls[i]}
                  ondragover={(e) => onfiles && e.dataTransfer?.types.includes("Files") && e.preventDefault()}
                  ondrop={(e) => takeFiles(i, e.dataTransfer?.files, e)}
                  onpaste={(e) => takeFiles(i, e.clipboardData?.files, e)}
                  placeholder={onfiles ? "Other — type an answer, or drop files" : "Other — type an answer"}
                  aria-label="other answer"
                  autocomplete="off"
                ></textarea>
              </span>
              <kbd class="aq-k" aria-hidden="true">{q.options.length + 1}</kbd>
            </label>
            {#if (files[i]?.length ?? 0) > 0}
              <div class="aq-files" aria-label="files on this answer">
                {#each files[i] as f (f.id)}
                  <span class="aq-file" class:pending={f.pending}
                    >{f.name}{#if f.pending}<span class="aq-fdim">(converting)</span>{/if}<button
                      type="button"
                      class="aq-fx"
                      aria-label="remove {f.name}"
                      onclick={() => onunfile?.(i, f.id)}>×</button
                    ></span
                  >
                {/each}
              </div>
            {/if}
          </div>
          {#if prev}
            {@const p = previewOption(q, picks[i] ?? [], hover[i] ?? null)}
            <div class="aq-prev" aria-label="preview of {p.label}">
              <div class="aq-prev-h">Preview · {p.label}</div>
              <pre>{p.preview ?? ""}</pre>
            </div>
          {/if}
        </div>
        {#if many && i < questions.length - 1}
          <div class="aq-nextrow">
            <button type="button" class="aq-next" onclick={() => go(i + 1)}
              >Next · {questions[i + 1].header || `question ${i + 2}`} <span aria-hidden="true">↓</span></button
            >
          </div>
        {/if}
      </section>
    {/each}
  {/if}
</div>

<style>
  .aq {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: 18px;
    min-width: 0;
  }
  .aq.folded {
    gap: 0;
  }
  /* The strip: B's tabs, held at the top of whatever scrolls the questions. */
  .aq-strip {
    position: sticky;
    top: var(--aq-stick, 0px);
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 30px;
    background: var(--aq-bg, var(--sheet));
    border-bottom: 1px solid var(--line);
    margin: var(--aq-strip-margin, 0);
    padding: var(--aq-strip-pad, 0);
  }
  .aq.folded .aq-strip {
    border-bottom-color: transparent;
  }
  .aq-tabs {
    display: flex;
    gap: 2px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .aq-tabs::-webkit-scrollbar {
    display: none;
  }
  .aq-tab {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    background: none;
    border: 0;
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
    color: var(--dim);
    font-family: var(--sans);
    font-size: 13px;
    padding: 7px 9px 8px;
    cursor: pointer;
    white-space: nowrap;
  }
  .aq-tab:hover {
    color: var(--ink2);
  }
  .aq-tab.on {
    color: var(--ink);
    border-bottom-color: var(--accent);
  }
  .aq-tab:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    border-radius: 4px;
  }
  .aq-tm {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    display: inline-grid;
    place-items: center;
    font-size: 10.5px;
    font-weight: 600;
    background: var(--well);
    color: var(--ink2);
    flex: none;
  }
  .aq-tab.ok .aq-tm {
    background: var(--done-soft);
    color: var(--done);
  }
  .aq-tab.on .aq-tm {
    background: var(--accent);
    color: var(--paper);
  }
  .aq-one {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-family: var(--sans);
    font-size: 13px;
    color: var(--ink2);
    padding: 5px 0 7px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .aq-qm {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--accent);
    color: var(--paper);
    display: inline-grid;
    place-items: center;
    font-size: 11px;
    font-weight: 700;
    flex: none;
  }
  .aq-sp {
    flex: 1;
  }

  /* A question: A's inline layout — a small header, the question in the transcript's face, light rows. */
  .aq-q {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
    scroll-margin-top: 48px;
  }
  .aq-h {
    font-family: var(--sans);
    font-size: 11px;
    letter-spacing: 0.07em;
    text-transform: uppercase;
    color: var(--dim);
    font-weight: 500;
  }
  .aq-any {
    text-transform: none;
    letter-spacing: 0;
    color: var(--accent-ink);
    margin-left: 6px;
  }
  .aq-text {
    font-family: var(--transcript-font, var(--sans));
    font-size: var(--transcript-size, 16px);
    line-height: 1.5;
    color: var(--ink);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .aq-body {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }
  @container (min-width: 560px) {
    .aq-body.split {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.1fr);
      align-items: start;
      gap: 12px;
    }
  }
  .aq-opts {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin-left: -8px;
    min-width: 0;
  }
  .aq-opt {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 11px;
    padding: 7px 8px;
    border-radius: 8px;
    cursor: pointer;
    min-width: 0;
    transition: background 0.12s;
  }
  /* Item 753: on the turn-end card an option is a button — a click picks it (item 1081: Send ↵ sends). */
  .aq-opt.quick {
    border: 1px solid var(--line2);
    margin-bottom: 5px;
  }
  .aq-opt.quick:hover {
    border-color: var(--accent-ink);
  }
  .aq-opt:hover {
    background: var(--well);
  }
  .aq-opt.on {
    background: color-mix(in srgb, var(--accent-soft) 70%, transparent);
  }
  .aq-opt:has(.aq-in:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  /* The real radio/checkbox stays for the keyboard and screen readers; the mark draws it. */
  .aq-in {
    position: absolute;
    opacity: 0;
    width: 1px;
    height: 1px;
    margin: 0;
    pointer-events: none;
  }
  .aq-mk {
    flex: none;
    width: 16px;
    height: 16px;
    margin-top: 2px;
    border: 1.5px solid var(--line2);
    border-radius: 50%;
    box-sizing: border-box;
    display: grid;
    place-items: center;
    color: var(--paper);
  }
  .aq-mk.sq {
    border-radius: 4px;
  }
  .aq-opt.on .aq-mk {
    border-color: var(--accent);
    background: var(--accent);
  }
  .aq-mk i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--paper);
  }
  .aq-ot {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .aq-ol {
    font-family: var(--sans);
    font-size: 14.5px;
    line-height: 1.4;
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  .aq-opt.on .aq-ol {
    color: var(--accent-ink);
  }
  .aq-od {
    font-family: var(--sans);
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--dim);
    overflow-wrap: anywhere;
  }
  .aq-k {
    flex: none;
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--dim);
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 0 5px;
    margin-top: 2px;
  }
  /* Item 712: a comment on an option — a quiet bubble beside its number key, lit when it holds a comment;
     the field opens under the option, indented to its text. */
  .aq-cb {
    flex: none;
    display: inline-grid;
    place-items: center;
    width: 22px;
    height: 20px;
    margin-top: 0;
    padding: 0;
    background: none;
    border: 1px solid transparent;
    border-radius: 4px;
    color: var(--dim);
    opacity: 0.55;
    cursor: pointer;
  }
  .aq-opt:hover .aq-cb,
  .aq-cb:focus-visible,
  .aq-cb[aria-expanded="true"] {
    opacity: 1;
  }
  .aq-cb:hover {
    color: var(--ink);
    border-color: var(--line);
  }
  .aq-cb.has {
    color: var(--accent);
    opacity: 1;
  }
  .aq-cb:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 0;
  }
  .aq-cm {
    padding: 0 8px 6px 37px;
    margin-top: -4px;
  }
  .aq-cmin {
    display: block;
    resize: none;
    overflow: hidden;
    width: 100%;
    box-sizing: border-box;
    background: transparent;
    border: 0;
    border-left: 2px solid var(--line2);
    border-radius: 0;
    padding: 2px 0 2px 8px;
    font-family: var(--sans);
    font-size: 13px;
    line-height: 1.4;
    color: var(--ink2, var(--ink));
  }
  .aq-cm.on .aq-cmin {
    border-left-color: var(--accent);
  }
  .aq-cmin::placeholder {
    color: var(--dim);
  }
  .aq-cmin:focus {
    outline: none;
    border-left-color: var(--accent);
  }
  .aq-other {
    cursor: text;
  }
  .aq-otherin {
    display: block;
    resize: none;
    overflow: hidden;
    width: 100%;
    box-sizing: border-box;
    background: transparent;
    border: 0;
    border-bottom: 1px solid var(--line2);
    border-radius: 0;
    padding: 0 0 2px;
    font-family: var(--sans);
    font-size: 14.5px;
    line-height: 1.4;
    color: var(--ink);
  }
  .aq-otherin::placeholder {
    color: var(--dim);
  }
  .aq-otherin:focus {
    outline: none;
    border-bottom-color: var(--accent);
  }
  .aq-prev {
    background: var(--term, var(--paper));
    border: 1px solid var(--line);
    border-radius: 8px;
    overflow: hidden;
    min-width: 0;
  }
  .aq-prev-h {
    font-family: var(--sans);
    font-size: 11px;
    color: var(--dim);
    padding: 6px 11px;
    border-bottom: 1px solid var(--line);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .aq-prev pre {
    margin: 0;
    padding: 9px 12px;
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.6;
    color: var(--ink2);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 22em;
    overflow: auto;
  }
  .aq-nextrow {
    display: flex;
    margin-top: 2px;
  }
  .aq-next {
    background: none;
    border: 1px solid var(--line2);
    border-radius: 999px;
    color: var(--ink2);
    font-family: var(--sans);
    font-size: 12.5px;
    padding: 4px 12px;
    cursor: pointer;
  }
  .aq-next:hover {
    border-color: var(--accent);
    color: var(--ink);
  }
  .aq-next:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  /* A phone: no number keys worth showing, and rows tall enough for a thumb (44 px). */
  @media (pointer: coarse) {
    .aq-k {
      display: none;
    }
    .aq-opt {
      min-height: 44px;
      box-sizing: border-box;
      align-items: center;
    }
    .aq-mk {
      margin-top: 0;
    }
  }
  /* Item 713: Jarvis's face for the questions — mono capital heads (tabs, the
     "1 · STORE" line, "Claude asks"), the lit tab's amber underline with the
     accent glow, the Next a Jarvis control. Classic keeps the rules above. */
  :global(:where(:root:not([data-layout="classic"]))) .aq-tab {
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-tab.on {
    color: var(--accent-ink, var(--ink));
    box-shadow: 0 1px 0 0 var(--accent), 0 3px 6px -3px var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-h,
  :global(:where(:root:not([data-layout="classic"]))) .aq-one {
    font-family: var(--mono);
    font-size: 10.5px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-any {
    font-family: var(--mono);
    letter-spacing: 0.08em;
    color: var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt.on {
    box-shadow: inset 2px 0 0 var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-next {
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    min-height: 28px;
    border-radius: var(--r1);
    border: 1px solid var(--line2);
    background: var(--well);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-next:hover {
    border-color: var(--accent);
  }

  /* Wave K, Lock-on (his pick, blocker 2031): an answer under the pointer is bracketed — two corner ticks
     in `--bracket` (none under calm) and an amber wash; the picked one keeps its ticks, and its mark locks
     in with a short pulse. Jarvis only; the ticks slide in only with motion allowed. */
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt::before,
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt::after {
    content: "";
    position: absolute;
    width: 7px;
    height: 7px;
    box-sizing: border-box;
    border: 1.5px solid var(--bracket, transparent);
    opacity: 0;
    pointer-events: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt::before {
    left: -3px;
    top: -3px;
    border-right: 0;
    border-bottom: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt::after {
    right: -3px;
    bottom: -3px;
    border-left: 0;
    border-top: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt:not(.aq-other):hover::before,
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt:not(.aq-other):hover::after,
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt.on:not(.aq-other)::before,
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt.on:not(.aq-other)::after {
    opacity: 1;
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt:not(.aq-other):hover {
    background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 9%, transparent), transparent 70%);
  }
  :global(:where(:root:not([data-layout="classic"]))) .aq-opt.quick:hover {
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  }
  @media (prefers-reduced-motion: no-preference) {
    :global(:where(:root:not([data-layout="classic"]))) .aq-opt::before {
      transform: translate(-5px, -5px);
      transition:
        opacity 0.15s,
        transform 0.25s cubic-bezier(0.2, 0.9, 0.25, 1.3);
    }
    :global(:where(:root:not([data-layout="classic"]))) .aq-opt::after {
      transform: translate(5px, 5px);
      transition:
        opacity 0.15s,
        transform 0.25s cubic-bezier(0.2, 0.9, 0.25, 1.3);
    }
    :global(:where(:root:not([data-layout="classic"]))) .aq-opt:not(.aq-other):hover::before,
    :global(:where(:root:not([data-layout="classic"]))) .aq-opt:not(.aq-other):hover::after,
    :global(:where(:root:not([data-layout="classic"]))) .aq-opt.on:not(.aq-other)::before,
    :global(:where(:root:not([data-layout="classic"]))) .aq-opt.on:not(.aq-other)::after {
      transform: none;
    }
    :global(:where(:root:not([data-layout="classic"]))) .aq-opt.on .aq-mk {
      animation: aq-lock 0.4s cubic-bezier(0.2, 0.9, 0.3, 1);
    }
  }
  @keyframes aq-lock {
    0% {
      transform: scale(1.7);
      box-shadow: 0 0 0 0 var(--accent);
    }
    60% {
      transform: scale(0.92);
    }
    100% {
      transform: none;
      box-shadow: 0 0 0 8px transparent;
    }
  }
  /* Item 975: files on a free-text answer, as small chips under Other. */
  .aq-files {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 4px 0 2px 28px;
  }
  .aq-file {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    padding: 2px 4px 2px 8px;
    border: 1px solid var(--line2, var(--line));
    border-radius: 6px;
    max-width: 22rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .aq-file.pending,
  .aq-fdim {
    color: var(--dim);
  }
  .aq-fx {
    border: none;
    background: none;
    color: var(--dim);
    cursor: pointer;
    padding: 0 4px;
    font: inherit;
  }
  .aq-fx:hover {
    color: var(--ink);
  }
</style>
