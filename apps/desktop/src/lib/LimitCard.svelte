<script lang="ts">
  /**
   * Item 1294b (his pick L2 "Lock-on gauge", blocker 2722): the usage-limit card — chat and aside, Mac — in Jarvis, in
   * place of the mono pill + the CLI's raw sentence + a lone Continue. The question card's lock-on (brackets close in,
   * the header decodes) round a ring that fills from the pause to the reset, a big countdown beside it; at the reset
   * the ring closes in blue and the brackets lock on again. It ticks its own clock, so it turns from "resets at" to
   * "has reset" by itself. His ask: "being able to click on it and give the information of like what it actually
   * sends" — a click on the card's words unfolds the CLI's sentence, the pause, the stopped subagents and the exact
   * message Continue sends (the fold kept per pause, as every view keeps its state). Motion is Jarvis-only, none under
   * reduced motion; Classic keeps its own card (Transcript.svelte).
   */
  import { slide } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import AskLock from "./AskLock.svelte";
  import { tip } from "./tip";
  import { RESUME_MARGIN_MS, limitSentence, resetLabel, resumeMessage, untilReset } from "./limit";
  import { clockText } from "./schedule";
  import { keptGet, keptSet } from "./keptFolds.svelte";
  import type { LimitCard } from "./transcriptSource.svelte";
  import "./draftEmailCard.css";

  let { L, where, noCancel = false }: {
    L: LimitCard;
    where: "chat" | "aside";
    /** The phone: a set Resume is held by its host, with no cancel op — the line alone, no dead button. */
    noCancel?: boolean;
  } = $props();

  let now = $state(Date.now());
  $effect(() => {
    const id = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(id);
  });

  const p = $derived(L.pause);
  const asked = $derived(p.window === "asked");
  const which = $derived(p.window === "seven_day" ? "weekly" : p.window === "five_hour" ? "5-hour" : "usage");
  const opensAt = $derived(p.resetsAtMs == null ? null : p.resetsAtMs + (asked ? RESUME_MARGIN_MS : 0));
  // The window counts as open once the resume would go at once (the reset plus the app's 30 s margin).
  const reset = $derived(p.resetsAtMs == null || now >= p.resetsAtMs + RESUME_MARGIN_MS);
  const left = $derived(reset ? "" : untilReset({ resetsAtMs: (p.resetsAtMs ?? now) + RESUME_MARGIN_MS }, now));
  const at = $derived(opensAt == null ? "later" : resetLabel({ resetsAtMs: opensAt }, now));
  const hit = $derived(clockText(p.hitAtMs));
  // Item 1363: a later reply asked another time — said, never a silent restart.
  const movedFrom = $derived(asked && p.movedFromMs != null ? clockText(p.movedFromMs) : null);
  const verb = $derived(L.button.split(" ")[0] || "Continue");
  const goes = $derived(verb === "Resume" ? "Resumes" : "Continues");
  const sched = $derived(L.scheduled !== null ? L.scheduled.replace(/^will (continue|resume) at /, `${goes} at `) : null);
  const agents = $derived(p.agents);
  const stoppedLine = $derived(agents.length === 0 ? "" : `${agents.length === 1 ? "One subagent" : `${agents.length} subagents`} stopped before returning · picked up, not relaunched`);
  const agentsTip = $derived(agents.map((a) => a.description || a.agent_id || a.tool_use_id).join("\n"));
  const goTip = $derived(reset ? `${verb} where the limit stopped it\nIn its own session, at once` : `${verb} when the window resets, at ${at}\nPress now and it goes by itself then`);
  // The ring: how much of the wait from the pause to the reset has passed.
  const frac = $derived.by(() => {
    if (reset || p.resetsAtMs == null) return 1;
    const span = p.resetsAtMs + RESUME_MARGIN_MS - p.hitAtMs;
    return span <= 0 ? 1 : Math.min(1, Math.max(0, (now - p.hitAtMs) / span));
  });
  const R = 15;
  const C = 2 * Math.PI * R;

  // The fold (what Continue sends), kept per pause and place.
  const foldKey = $derived(`limit|${where}|${p.hitAtMs}`);
  const open = $derived(keptGet(foldKey, false));
  const flip = () => keptSet(foldKey, !open, false);
  // Fullreview (mac-ui #1): the message Continue really sends — the source's (`L.sends`); a limit pause's own resume
  // message when it names none. A continue-later card ("asked") sends the chat's continue message, never the limit's:
  // with no `sends` it shows none rather than the wrong one.
  const sends = $derived(L.sends ?? (asked ? null : resumeMessage(p)));
</script>

{#snippet act()}
  {#if sched !== null}
    <span class="lm-sched" use:tip={"It goes by itself at that time\nCancel to keep it here"}><i class="lm-dot" aria-hidden="true"></i>{sched}</span>
    {#if !noCancel}<button type="button" class="ns-btn ghost lm-btn" onclick={L.cancel}>Cancel</button>{/if}
  {:else}
    <button type="button" class="ns-btn accent lm-btn lm-go" class:ready={reset} disabled={!L.can} use:tip={L.tip || goTip} onclick={L.go}>
      <Icon name="play" size={10} />{reset ? verb : `${verb} at ${at}`}
    </button>
  {/if}
{/snippet}

<div class="lm lm2 dcr lk-shell {where}" class:reset class:open role="status" aria-label="Paused by the {which} limit" data-limit-card>
  {#key reset}<AskLock header=".lm2-head" />{/key}
  <div class="lm2-body">
    <span class="lm2-ring" aria-hidden="true">
      <svg viewBox="0 0 36 36">
        <circle class="trk" cx="18" cy="18" r={R} />
        <circle class="arc" cx="18" cy="18" r={R} style:stroke-dasharray="{C * frac} {C}" />
        {#key reset}{#if reset}<circle class="full" cx="18" cy="18" r={R} style:stroke-dasharray="{C} {C}" />{/if}{/key}
      </svg>
      <span class="lm2-core"><Icon name={reset ? "check" : "moon"} size={12} /></span>
    </span>
    <button type="button" class="lm2-text" aria-expanded={open} use:tip={open ? "Hide what it sends" : `What ${verb} sends, and why it stopped`} onclick={flip}>
      <span class="lm2-head">{asked ? (reset ? "Its time has come" : "Asked to be continued") : reset ? "The window has reset" : `Paused by the ${which} limit`}<span class="lm2-chev" aria-hidden="true"><Icon name="chev" size={10} /></span></span>
      <span class="lm2-big" class:ready={reset}>{reset ? "Ready to go on" : left || at}</span>
      <span class="lm2-sub">
        <span class="lm2-seg">{reset ? `reset at ${at}` : `resets at ${at}`}</span><span class="lm2-seg lm2-hit"><i class="lm2-dot" aria-hidden="true">·</i>paused at {hit}</span>{#if movedFrom}<span class="lm2-seg" data-limit-moved><i class="lm2-dot" aria-hidden="true">·</i>moved by its reply from {movedFrom}</span>{/if}{#if stoppedLine}<span class="lm2-seg" use:tip={agentsTip}><i class="lm2-dot" aria-hidden="true">·</i>{agents.length === 1 ? "1 subagent" : `${agents.length} subagents`} waiting</span>{/if}
      </span>
    </button>
    <div class="lm2-acts">{@render act()}</div>
  </div>
  {#if open}
    <div class="lm3-detail" transition:slide={{ duration: 220 }} data-limit-detail>
      <div class="lm3-line"><span class="lm3-k">{asked ? "It asked" : reset ? "The window" : "The CLI said"}</span><span>{limitSentence(p, now)}</span></div>
      <div class="lm3-line"><span class="lm3-k">Paused at</span><span>{hit}</span></div>
      {#if movedFrom}<div class="lm3-line"><span class="lm3-k">Moved</span><span>A later reply asked another time: {movedFrom} → {at}</span></div>{/if}
      {#if stoppedLine}<div class="lm3-line"><span class="lm3-k">Subagents</span><span use:tip={agentsTip}>{stoppedLine}</span></div>{/if}
      {#if sends !== null}
        <div class="lm3-k">What {verb} sends</div>
        <pre class="lm3-msg">{sends}</pre>
      {/if}
    </div>
  {/if}
</div>

<style>
  .lm {
    position: relative;
    box-sizing: border-box;
    container-type: inline-size;
    font-family: var(--sans);
    color: var(--ink);
  }
  .lm-sp {
    flex: 1;
  }
  .lm-clock {
    font: 13px var(--mono);
    font-variant-numeric: tabular-nums;
    color: var(--accent-ink);
    flex: none;
  }
  .lm-sched {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font: 12px var(--mono);
    color: var(--signal-ink);
    flex: none;
  }
  .lm-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--signal);
    box-shadow: 0 0 6px var(--signal);
  }
  .lm-btn {
    flex: none;
    gap: 6px;
    display: inline-flex;
    align-items: center;
  }
  .lm-sub {
    font-size: 11.5px;
    color: var(--dim);
    padding: 6px 0 0 2px;
  }

  /* ---------- l2 · Lock-on gauge ---------- */
  .lm2.dcr {
    max-width: none;
    width: 100%;
    padding: 12px 14px;
  }
  .lm2 {
    --bracket: var(--accent);
  }
  .lm2.reset {
    --bracket: var(--signal);
  }
  .lm2-body {
    display: flex;
    align-items: center;
    gap: 14px;
    min-width: 0;
  }
  .lm2-ring {
    position: relative;
    width: 44px;
    height: 44px;
    flex: none;
  }
  .lm2-ring svg {
    width: 44px;
    height: 44px;
    transform: rotate(-90deg);
  }
  .lm2-ring circle {
    fill: none;
    stroke-width: 2.5;
  }
  .lm2-ring .trk {
    stroke: color-mix(in srgb, var(--accent) 20%, var(--line2));
  }
  .lm2-ring .arc {
    stroke: var(--accent);
    stroke-linecap: round;
    filter: drop-shadow(0 0 3px color-mix(in srgb, var(--accent) 60%, transparent));
    transition: stroke-dasharray 900ms linear;
  }
  .lm2-ring .full {
    stroke: var(--signal);
    filter: drop-shadow(0 0 4px var(--signal));
  }
  .lm2-core {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: var(--accent-ink);
  }
  .lm2.reset .lm2-core {
    color: var(--signal-ink);
  }
  .lm2-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
    /* Item 1294b: the words are a button — a click unfolds what Continue sends. */
    margin: 0;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--r2, 6px);
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition: background 140ms ease;
  }
  .lm2-text:hover {
    background: color-mix(in srgb, var(--accent) 7%, transparent);
  }
  .lm2-text:active {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }
  .lm2-chev {
    display: inline-flex;
    margin-left: 6px;
    vertical-align: middle;
    opacity: 0.7;
    transition: transform 180ms ease;
  }
  .lm2.open .lm2-chev {
    transform: rotate(180deg);
  }
  /* Item 1294c: the reason and the times never ellipsize — they wrap (the aside's column is narrow). */
  .lm2-head {
    font: 500 10px/1.5 var(--mono);
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--ink2, var(--dim));
    overflow-wrap: anywhere;
  }
  .lm2-big {
    font: 20px/1.25 var(--mono);
    font-variant-numeric: tabular-nums;
    color: var(--accent-ink);
    letter-spacing: 0.02em;
  }
  .lm2-big.ready {
    color: var(--signal-ink);
    font-size: 15px;
    line-height: 1.6;
    font-family: var(--sans);
    letter-spacing: 0;
  }
  .lm2-sub {
    display: flex;
    flex-wrap: wrap;
    font-size: 11.5px;
    line-height: 1.5;
    color: var(--dim);
  }
  /* Each piece ("resets at 9:48 PM", "paused at 4:48 PM", "2 subagents waiting") stays whole; pieces wrap. */
  .lm2-seg {
    white-space: nowrap;
  }
  .lm2-dot {
    font-style: normal;
    margin: 0 0.4em;
  }
  .lm2-acts {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }
  .lm2.aside .lm2-big {
    font-size: 17px;
  }
  /* Item 1294c: a narrow card (the Mac aside's column, the phone) stacks — the ring and its words on the first row,
     the button on its own row under the words — and the times go one per line, so nothing is cut. */
  @container (max-width: 480px) {
    .lm2-body {
      flex-wrap: wrap;
      row-gap: 10px;
    }
    .lm2-acts {
      flex: 1 0 100%;
      padding-left: 58px;
      flex-wrap: wrap;
    }
    .lm2-sub {
      flex-direction: column;
    }
    .lm2-sub .lm2-dot {
      display: none;
    }
    .lm3-detail {
      padding-left: 12px;
    }
    .lm3-line {
      flex-direction: column;
      gap: 0;
    }
  }
  /* Item 1294c: the narrowest (a floating aside at its 260 px minimum): the button starts at the card's edge, not under
     the words, so it is never cut. */
  @container (max-width: 300px) {
    .lm2-acts {
      padding-left: 0;
    }
  }

  .lm3-detail {
    padding: 2px 12px 10px 28px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12.5px;
  }
  .lm3-line {
    display: flex;
    gap: 10px;
    color: var(--ink2, var(--ink));
  }
  .lm3-k {
    font: 600 10px/1.9 var(--mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
    flex: none;
    min-width: 92px;
  }
  .lm3-msg {
    margin: 0;
    padding: 8px 10px;
    font: 12px/1.5 var(--mono);
    color: var(--ink);
    background: color-mix(in srgb, var(--bg) 70%, var(--raised));
    border: 1px solid var(--line);
    border-left: 2px solid color-mix(in srgb, var(--accent) 60%, var(--line2));
    border-radius: 6px;
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 140px;
    overflow: auto;
  }
  .lm3-tick {
    display: none;
  }

  /* The buttons: the email card's Glow hover and a press; the ready Continue breathes once in blue. */
  .lm .ns-btn.lm-btn {
    transition:
      border-color 160ms,
      background-color 160ms,
      transform 200ms cubic-bezier(0.2, 0.9, 0.25, 1.35),
      box-shadow 220ms;
  }
  :global(:root:not([data-layout="classic"])) .lm .ns-btn.lm-btn:hover:not(:disabled) {
    transform: translateY(-1px);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.06),
      0 0 0 3px color-mix(in srgb, var(--accent) 16%, transparent),
      0 4px 12px -4px color-mix(in srgb, var(--accent) 45%, transparent);
  }
  .lm .ns-btn.lm-btn:active:not(:disabled) {
    transform: scale(0.97);
  }
  /* Before the reset, the button is a quiet one (it only schedules); at the reset it lights. */
  .lm .ns-btn.lm-go:not(.ready) {
    background: transparent;
    color: var(--accent-ink);
    border-color: color-mix(in srgb, var(--accent) 50%, var(--line2));
  }

  /* ---------- motion (Jarvis only, none under reduced motion) ---------- */
  @media (prefers-reduced-motion: no-preference) {
    :global(:root:not([data-layout="classic"])) .lm-clock {
      animation: lm-tickglow 1s steps(1) infinite;
    }
    :global(:root:not([data-layout="classic"])) .lm .lm-go.ready {
      animation: lm-ready 1400ms 300ms cubic-bezier(0.2, 0.6, 0.3, 1) both;
    }
    /* l2: the ring's core breathes while it waits; at the reset the blue ring closes. */
    :global(:root:not([data-layout="classic"])) .lm2:not(.reset) .lm2-core {
      animation: lm-breathe2 2000ms ease-in-out infinite;
    }
    :global(:root:not([data-layout="classic"])) .lm2 .full {
      animation: lm-close 800ms cubic-bezier(0.3, 0, 0.2, 1) both;
    }
  }

  @keyframes lm-breathe2 {
    50% {
      opacity: 0.55;
    }
  }
  @keyframes lm-tickglow {
    0% {
      text-shadow: 0 0 6px color-mix(in srgb, var(--accent) 60%, transparent);
    }
    50% {
      text-shadow: none;
    }
  }
  @keyframes lm-ready {
    0% {
      box-shadow: 0 0 0 0 color-mix(in srgb, var(--accent) 60%, transparent);
    }
    100% {
      box-shadow: 0 0 0 10px transparent;
    }
  }
  @keyframes lm-close {
    from {
      stroke-dashoffset: 94.2;
    }
    to {
      stroke-dashoffset: 0;
    }
  }
</style>
