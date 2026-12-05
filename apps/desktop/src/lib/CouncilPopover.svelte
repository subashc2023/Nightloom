<script lang="ts">
  import { hudIn, hudOut } from "./hudMenu";
  import { tip } from "./tip";
  import { floatMenu } from "./floatMenu";
  /**
   * The per-turn council control (nightshift backlog 149, blocker 243):
   * a popover above the composer's *Council* button with the roster and
   * the mode for this turn, seeded from Settings → Council and remembered
   * per chat (`councilFor` / `setCouncilFor`), and *Send to the council*,
   * which sends the message in the box as a council turn. The next turn
   * is ordinary unless the button is used again.
   */
  import { app, councilFor, setCouncilFor } from "./state.svelte";
  import { modelList } from "./modelList.svelte";
  import { councilBudgetLine } from "./budget";
  import { MAX_SEATS, MIN_SEATS, codexSeats, lastCouncil, type CouncilMode, type CouncilPrefs, type Seat } from "./council";
  import { isCodex } from "./engineCaps";
  import { codex } from "./codexState.svelte";
  import { codexModelLabel, codexStateLine, codexStateOf } from "./pickerGroups";
  import { codexChatModel } from "./state.svelte";
  import { geminiChatModel, geminiSeats } from "./council";
  import { isGemini } from "./engineCaps";
  import { gemini, geminiModelLabel } from "./geminiState.svelte";
  import { GEMINI_NOT_INSTALLED } from "./pickerGroups";

  let {
    anchor = null,
    disabled = false,
    onsend,
    onclose,
  }: {
    /** The Council button: the popover is placed by it, under `body`
     *  (backlog 210 — the Welcome page's scrolling column cut it off). */
    anchor?: HTMLElement | null;
    /** Nothing in the box, or no connection: the send button is off. */
    disabled?: boolean;
    onsend: (prefs: CouncilPrefs) => void;
    onclose: () => void;
  } = $props();

  // A copy of the chat's remembered roster, written back on every change
  // so reopening shows what was last set here.
  // Item 1121 wave 2 (c): on a ChatGPT chat the seats are ChatGPT models (`codex_models`); a remembered roster of
  // Claude aliases sits on this chat's model, seat for seat.
  const onCodex = isCodex(app.connection?.engine);
  const codexIds = $derived(codex.models.map((m) => m.id));
  // Item 1181: on a Gemini chat the seats are Gemini models (the list Antigravity's last session offered), the
  // same way.
  const onGemini = isGemini(app.connection?.engine);
  const geminiIds = $derived(gemini.models.map((m) => m.id));
  function opening(): CouncilPrefs {
    const p = structuredClone(councilFor(app.activeSessionId));
    if (onGemini) return { ...p, seats: geminiSeats(p.seats, gemini.models, app.draft.geminiModel) };
    return onCodex ? { ...p, seats: codexSeats(p.seats, codex.models.map((m) => m.id), codexChatModel()) } : p;
  }
  let prefs = $state<CouncilPrefs>(opening());
  function keep(): void {
    setCouncilFor(app.activeSessionId, prefs);
  }
  // Item 272: the list Settings edits (`model-list.json`), not a constant.
  const models = $derived(onCodex ? codexIds : onGemini ? geminiIds : modelList.models);
  /** A seat's name: a ChatGPT or Gemini model by its display name. */
  const nameOf = (m: string): string => (onCodex ? codexModelLabel(codex.models, m) : onGemini ? geminiModelLabel(gemini.models, m) : m);
  /** No ChatGPT list (signed out, not installed): why, and Send is off. */
  const codexOff = $derived.by((): string | null => {
    if (!onCodex || codex.models.length > 0) return null;
    const st = codexStateOf(codex.status, codex.models);
    return st === "ready" ? "ChatGPT's models could not be read" : codexStateLine(st);
  });
  /** Item 1181: no Gemini list (not installed, none cached): why, and Send is off. */
  const geminiOff = $derived.by((): string | null => {
    if (!onGemini || gemini.models.length > 0) return null;
    return gemini.status && !gemini.status.installed ? GEMINI_NOT_INSTALLED : "Gemini's models could not be read";
  });
  function setModel(i: number, model: string): void {
    prefs.seats[i] = { ...prefs.seats[i], model };
    keep();
  }
  function remove(i: number): void {
    if (prefs.seats.length <= MIN_SEATS) return;
    prefs.seats.splice(i, 1);
    keep();
  }
  function add(): void {
    if (prefs.seats.length >= MAX_SEATS) return;
    const last = prefs.seats[prefs.seats.length - 1];
    const seat: Seat = { model: last?.model ?? (onCodex ? codexChatModel() : onGemini ? geminiChatModel(gemini.models, app.draft.geminiModel) : "opus"), engine: "subscription" };
    prefs.seats.push(seat);
    keep();
  }
  function setMode(mode: CouncilMode): void {
    prefs.mode = mode;
    keep();
  }
  // The areas rule (blocker 240): when the last council turn's sources
  // overlapped past the threshold, the next turn assigns the chair's gaps.
  const last = $derived(lastCouncil(app.events));
  const areas = $derived(last?.fired ? last.areas_next : []);

  function onkeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    }
  }
</script>

<div
  class="pick-menu council-menu hud-m"
  role="dialog"
  aria-label="Council"
  tabindex="-1"
  use:floatMenu={{ anchor, align: "right", maxVh: 0.8 }}
  in:hudIn|global={{ anchor }}
  out:hudOut|global
  {onkeydown}
>
  <div class="pick-head"><span>Council</span><span class="pick-sub">this turn · remembered on this chat</span></div>
  <div class="council-rows">
    {#each prefs.seats as seat, i (i)}
      <div class="council-row">
        <span class="council-n">seat {i + 1}</span>
        <select class="council-select" value={seat.model} onchange={(e) => setModel(i, e.currentTarget.value)} aria-label="seat {i + 1} model">
          {#each models as m (m)}
            <option value={m}>{nameOf(m)}</option>
          {/each}
        </select>
        <span class="council-engine">{onCodex ? "ChatGPT" : onGemini ? "Gemini" : "subscription"}</span>
        <button
          class="remove"
          use:tip={prefs.seats.length <= MIN_SEATS ? `A council needs ${MIN_SEATS} seats` : "Remove this seat"}
          aria-label="remove seat {i + 1}"
          disabled={prefs.seats.length <= MIN_SEATS}
          onclick={() => remove(i)}>×</button
        >
      </div>
    {/each}
  </div>
  <div class="council-line">
    <button class="ns-btn ghost small" disabled={prefs.seats.length >= MAX_SEATS} onclick={add}>+ seat</button>
    <span class="council-hint"
      >{onCodex
        ? "the chair is this chat's model; each seat reads a copy of this chat's ChatGPT conversation and only reads files"
        : onGemini
          ? "the chair is this chat's model; each seat starts a new Gemini conversation given this chat as text, and only reads files"
          : "the chair is this chat's model; a seat on it reads the chat's cache, the others start cold"}</span
    >
  </div>
  <div class="council-line council-mode" role="radiogroup" aria-label="Mode">
    <button class="ns-chip" class:on={prefs.mode === "answer"} role="radio" aria-checked={prefs.mode === "answer"} onclick={() => setMode("answer")}
      >answer</button
    >
    <button class="ns-chip" class:on={prefs.mode === "disproof"} role="radio" aria-checked={prefs.mode === "disproof"} onclick={() => setMode("disproof")}
      >disproof</button
    >
    <span class="council-hint">
      {prefs.mode === "answer"
        ? "each seat answers the message with its own searches; the chair writes agreed · disputed · one-member-only · its answer"
        : "each seat searches for what already exists or contradicts the idea and returns a hits table — no verdict, no score"}
    </span>
  </div>
  {#if areas.length > 0}
    <div class="council-line council-areas">
      <span class="council-hint">
        Last time every seat cited {Math.round((last?.overlap.shared_by_all ?? 0) * 100)}% of the same sources, so this turn assigns areas:
        {#each areas as a, i (i)}<span class="council-area">seat {(i % prefs.seats.length) + 1} → {a}</span>{/each}
      </span>
    </div>
  {/if}
  <!-- The budget (nightshift backlog 165, pass 2): a council turn counts
       its seats against the message's share of the window like
       subagents, so the number is here before the send. -->
  <div class="council-line council-budget">
    <span class="council-hint">{onCodex
        ? (codexOff ?? "Each seat is a ChatGPT reply on your ChatGPT plan")
        : onGemini
        ? (geminiOff ?? "Each seat is a Gemini reply on your Google AI Pro plan")
        : app.draft.agentLimits.off.budget_pct
        ? "No per-message budget (switched off)"
        : councilBudgetLine(
            app.draft.agentLimits.budget_pct,
            app.planUsage?.five_hour ?? null,
            app.draft.agentLimits.off.stop_at ? 100 : app.draft.agentLimits.stop_at,
          )}</span>
  </div>
  <div class="council-line council-send">
    <button class="ns-btn ghost small" onclick={onclose}>Cancel</button>
    <span class="spacer"></span>
    <button class="ns-btn accent small" disabled={disabled || codexOff !== null || geminiOff !== null} onclick={() => onsend(prefs)}>Send to the council</button>
  </div>
</div>

<style>
  .council-menu {
    min-width: 360px;
    max-width: 440px;
    gap: 6px;
  }
  .council-rows {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .council-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 6px;
    border-radius: 6px;
  }
  .council-n {
    font-size: 11px;
    color: var(--dim);
    width: 44px;
  }
  .council-select {
    font: inherit;
    font-size: 12px;
    background: var(--bg);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 2px 6px;
  }
  .council-engine {
    font-size: 11px;
    color: var(--dim);
    flex: 1;
  }
  .remove {
    background: none;
    border: none;
    color: var(--dim);
    cursor: pointer;
    font-size: 14px;
    padding: 0 4px;
  }
  .remove:hover:not(:disabled) {
    color: var(--ink);
  }
  .remove:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .council-line {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 2px 6px;
  }
  .council-hint {
    font-size: 11px;
    color: var(--dim);
    line-height: 1.35;
  }
  .council-mode .ns-chip.on {
    color: var(--accent-ink);
    border-color: var(--accent);
  }
  .council-areas {
    border-top: 1px solid var(--line2);
    padding-top: 6px;
  }
  .council-area {
    display: block;
    color: var(--ink2);
  }
  .council-send {
    border-top: 1px solid var(--line2);
    padding-top: 8px;
  }
  .spacer {
    flex: 1;
  }
  /* The composer's menu frame, restated here since the popover is its own
     component: the same sheet, border, shadow and placement (`floatMenu`,
     backlog 210: top, left and max-height set inline). */
  .pick-menu {
    position: fixed;
    z-index: 80;
    overflow-y: auto;
    background: var(--sheet);
    border: 1px solid var(--line2);
    border-radius: 10px;
    box-shadow: 0 12px 28px rgba(0, 0, 0, 0.45);
    padding: 8px;
    display: flex;
    flex-direction: column;
    font-family: var(--sans);
  }
  .pick-head {
    font-size: 10.5px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
    display: flex;
    justify-content: space-between;
    gap: 10px;
    padding: 2px 6px 4px;
  }
  .pick-sub {
    text-transform: none;
    letter-spacing: 0;
  }

  /* Filament IV stage 6 (item 570): the composer's menu card — raised,
     the ruled mono title with the sub after the rule, the seat's select a
     well, the rules between parts in the edge colour. Behind
     `:where(:root:not([data-layout="classic"]))`; Classic's rules above. */
  :global(:where(:root:not([data-layout="classic"]))) .pick-menu {
    background: var(--raised);
    border-radius: var(--r2);
    box-shadow: 0 14px 34px rgba(0, 0, 0, 0.6);
  }
  :global(:where(:root:not([data-layout="classic"]))) .pick-head {
    justify-content: flex-start;
    align-items: center;
    gap: 8px;
    font: 500 10px var(--mono);
    letter-spacing: 0.14em;
    color: var(--ink2);
    padding: 4px 6px 6px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .pick-head::after {
    content: "";
    order: 1;
    flex: 1 1 12px;
    min-width: 12px;
    height: 1px;
    background: var(--line2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .pick-sub {
    order: 2;
    font-weight: 400;
    font-size: 10.5px;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .council-n {
    font-family: var(--mono);
    font-size: 10.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .council-select {
    background: var(--term);
    border-radius: var(--r1);
    padding: 3px 6px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .council-select:focus {
    outline: none;
    border-color: var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .council-engine {
    font-family: var(--mono);
    font-size: 10.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .council-hint {
    font-size: 11.5px;
  }
  @media (prefers-reduced-motion: no-preference) {
    :global(:where(:root:not([data-layout="classic"]))) .pick-menu {
      animation: menu-rise 90ms ease-out;
    }
  }
  @keyframes menu-rise {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }
</style>
