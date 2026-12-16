<script lang="ts">
  /**
   * Item 1285 (his pick, blocker 2707, 2026-12-15): a reply waiting on a background step, in place of the plain grey
   * "waiting on … · in the background · N min" line and its bare Stop. Design round A "Lit edge" — the email card's
   * lit-edge ground as a slim card, a light running its top edge, a mono BACKGROUND tag, the step, a red Stop — with
   * B "Bus"'s line going across inside it: Reply → the step with its amber clock → Goes on, a packet running from
   * Reply into the step. His changes: full width (its edges are the thinking block's; ~~the email card's 680 px cap
   * and a 12 px inset~~ made it stop short on a wide page), and B's line. One component for the Mac's chat and aside
   * and the phone's chat and aside (asides mirror the main chat). Motion is Jarvis-only and none under reduced motion.
   * Item 1285b (his review: the phone's card "looks kind of packed … way too much stuff going on in that small ass
   * box"): `compact` (the phone) is one line — the lit top edge, the step's name (no mark, no BACKGROUND tag), the amber clock, Stop as an icon —
   * and B's stations become one thin line along the bottom edge with the packet running along it.
   */
  import Icon from "./Icon.svelte";
  import { tip } from "./tip";
  import { runFor, type CommandWait } from "./commandWait";
  import "./draftEmailCard.css";

  let {
    w,
    now = undefined,
    where = "chat",
    compact = false,
    onstop,
  }: {
    w: CommandWait;
    /** The caller's clock (ms); without one the card ticks its own, each second. */
    now?: number;
    where?: "chat" | "aside";
    /** The phone's one-line form (item 1285b). */
    compact?: boolean;
    onstop?: () => void;
  } = $props();

  let own = $state(Date.now());
  $effect(() => {
    if (now !== undefined) return;
    own = Date.now();
    const t = setInterval(() => (own = Date.now()), 1000);
    return () => clearInterval(t);
  });
  const at = $derived(now ?? own);
  const clock = $derived.by(() => {
    const s = Math.max(0, Math.floor((at - w.since) / 1000));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const ss = String(s % 60).padStart(2, "0");
    return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
  });
  const started = $derived(new Date(w.since).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" }));
  const more = $derived(w.more ? ` and ${w.more} more` : "");
  const tipText = $derived(`${runFor(at - w.since)} on this background command\nThe reply goes on when it ends`);
  const stopTip = $derived(where === "aside" ? "Stop this exchange\nWhat arrived stays" : "Stop the reply and the step\nWhat arrived stays");

  // The packet runs from Reply's node into the step's, measured (the step's width follows its clock).
  let busEl = $state<HTMLElement | null>(null);
  let replyEl = $state<HTMLElement | null>(null);
  let stepEl = $state<HTMLElement | null>(null);
  let from = $state(0);
  let to = $state(120);
  $effect(() => {
    void clock.length;
    if (!busEl || !replyEl || !stepEl) return;
    const measure = () => {
      if (!busEl || !replyEl || !stepEl) return;
      const b = busEl.getBoundingClientRect();
      const r = replyEl.getBoundingClientRect();
      const s = stepEl.getBoundingClientRect();
      from = r.left + r.width / 2 - b.left;
      to = Math.max(from + 20, s.left + s.width / 2 - b.left - 14);
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(busEl);
    return () => ro.disconnect();
  });

  // Out: it folds up and fades as the reply moves on (no jump in the thread).
  function leave(node: HTMLElement) {
    const h = node.offsetHeight;
    return {
      duration: 320,
      css: (t: number) => `opacity:${t};transform:translateY(${(1 - t) * -4}px);max-height:${t * h}px;overflow:hidden`,
    };
  }
</script>

{#if compact}
  <div class="bw dcr {where} compact" role="status" aria-label="Waiting on {w.label}{more} in the background" data-bg-wait out:leave>
    <i class="bw-run" aria-hidden="true"></i>
    <div class="bw-row">
      <span class="bw-label">{w.label}{more}</span>
      <span class="bw-clock" use:tip={tipText}>{clock}</span>
      <button type="button" class="bw-stop icon" aria-label="Stop" use:tip={stopTip} onclick={() => onstop?.()}><Icon name="stop" size={11} /></button>
    </div>
    <i class="bw-track" aria-hidden="true"></i>
  </div>
{:else}
  <div class="bw dcr {where}" role="status" aria-label="Waiting on {w.label}{more} in the background" data-bg-wait out:leave>
    <i class="bw-run" aria-hidden="true"></i>
    <div class="bw-row">
      <span class="dcr-mark bw-mark"><Icon name="term" size={11} /></span>
      <span class="bw-k">Background</span>
      <span class="bw-label" use:tip={w.command || w.label}>{w.label}{more}</span>
      <button type="button" class="bw-stop" use:tip={stopTip} onclick={() => onstop?.()}><Icon name="stop" size={10} />Stop</button>
    </div>
    <div class="bw-bus" bind:this={busEl} style:--from="{from}px" style:--to="{to}px">
      <i class="bw-line" aria-hidden="true"></i>
      <i class="bw-packet" aria-hidden="true"></i>
      <span class="bw-stn done" bind:this={replyEl}><span class="bw-lab"><b>1</b>Reply</span><i class="bw-node" aria-hidden="true"></i></span>
      <span class="bw-arrow" aria-hidden="true">→</span>
      <span class="bw-stn step" bind:this={stepEl} use:tip={tipText}
        ><span class="bw-lab"><b>2</b>Running<em class="bw-clock">{clock}</em></span><i class="bw-node" aria-hidden="true"></i></span
      >
      <span class="bw-arrow" aria-hidden="true">→</span>
      <span class="bw-stn next"><span class="bw-lab"><b>3</b>Goes on</span><i class="bw-node" aria-hidden="true"></i></span>
      <span class="bw-since">since {started}</span>
    </div>
  </div>
{/if}

<style>
  /* The card: the email card's lit-edge ground (`.dcr`), slim, and full width — no 680 px cap, no inset, so its
     left and right edges are the thinking block's (his note: A "stops early" on the big screen). */
  .bw.dcr {
    --sig: var(--signal, var(--live));
    --sig-ink: var(--signal-ink, color-mix(in srgb, var(--sig) 65%, var(--ink)));
    --sig-soft: var(--signal-soft, color-mix(in srgb, var(--sig) 12%, var(--paper)));
    max-width: none;
    width: 100%;
    margin: 6px 0;
    padding: 4px 10px 6px 12px;
    gap: 0;
    animation: none;
    min-width: 0;
  }
  .bw-row {
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: 30px;
    font-size: 13px;
    min-width: 0;
  }
  .bw-mark {
    width: 18px;
    height: 18px;
  }
  .bw-k {
    font: 600 10px var(--mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--accent);
    flex: none;
  }
  .bw-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font: 12.5px var(--mono);
    color: var(--ink2, var(--ink));
  }

  /* Stop: the app's small danger button (app.css `.ns-btn.small.danger`, written out so the phone page, which does
     not load app.css, draws it the same), with the email card's Glow hover in red and the press's give. */
  .bw-stop {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
    min-height: 24px;
    padding: 2px 9px;
    border-radius: var(--r1, 5px);
    border: 1px solid color-mix(in srgb, var(--failed) 50%, var(--line2));
    background: var(--well);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
    color: var(--failed);
    font: 500 12px var(--sans);
    line-height: 1.3;
    cursor: pointer;
    white-space: nowrap;
    transition:
      border-color 160ms,
      background-color 160ms,
      transform 200ms cubic-bezier(0.2, 0.9, 0.25, 1.35),
      box-shadow 220ms;
  }
  .bw-stop:hover,
  .bw-stop:focus-visible {
    border-color: var(--failed);
    background: var(--well2, var(--well));
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.06),
      0 0 0 3px color-mix(in srgb, var(--failed) 14%, transparent),
      0 4px 12px -4px color-mix(in srgb, var(--failed) 45%, transparent);
    outline: none;
  }

  /* The line going across (design round B): Reply → the step with its clock → Goes on, on the reticle's dashed
     data line, the step's node lit amber. */
  .bw-bus {
    position: relative;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 0 9px 18px;
    min-width: 0;
  }
  .bw-line {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 3px;
    height: 1px;
    background: repeating-linear-gradient(90deg, color-mix(in srgb, var(--sig) 35%, transparent) 0 6px, transparent 6px 12px);
  }
  .bw-packet {
    display: none;
  }
  .bw-stn {
    position: relative;
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    padding: 2px 8px 0;
    color: var(--dim);
    font: 11px var(--mono);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    white-space: nowrap;
    flex: none;
  }
  .bw-lab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding-bottom: 4px;
  }
  .bw-lab b {
    width: 14px;
    height: 14px;
    border-radius: 3px;
    display: inline-grid;
    place-items: center;
    font: 600 9.5px var(--mono);
    background: var(--well);
    color: var(--ink2, var(--ink));
  }
  .bw-node {
    position: absolute;
    left: 50%;
    bottom: -9px;
    width: 7px;
    height: 7px;
    margin-left: -3.5px;
    transform: rotate(45deg);
    background: var(--raised, var(--sheet));
    border: 1px solid color-mix(in srgb, var(--sig) 45%, transparent);
    box-sizing: border-box;
  }
  .bw-stn.done .bw-node {
    background: var(--sig-soft);
    border-color: var(--sig);
  }
  .bw-stn.step {
    color: var(--accent-ink);
  }
  .bw-stn.step .bw-lab b {
    background: color-mix(in srgb, var(--accent) 22%, var(--well));
    color: var(--accent-ink);
  }
  .bw-stn.step .bw-node {
    background: var(--accent);
    border-color: var(--accent-ink);
    box-shadow: 0 0 8px var(--accent);
  }
  .bw-stn.next .bw-node {
    border-style: dashed;
  }
  .bw-clock {
    font: normal 12px var(--mono);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0;
    color: var(--accent-ink);
    margin-left: 2px;
  }
  .bw-arrow {
    color: color-mix(in srgb, var(--sig) 45%, var(--dim));
    font: 11px var(--mono);
    padding-bottom: 4px;
    flex: none;
  }
  .bw-since {
    margin-left: auto;
    padding: 0 2px 4px 8px;
    font-size: 11px;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  .bw-run {
    display: none;
  }
  /* A narrow column (the phone): the stations keep their numbers and the clock; "since" goes. */
  @media (max-width: 420px) {
    .bw-since {
      display: none;
    }
    .bw-stn {
      padding: 2px 5px 0;
    }
  }

  /* ---------- compact: the phone's one line (item 1285b) ---------- */
  .bw.dcr.compact {
    padding: 3px 6px 6px 10px;
  }
  .compact .bw-row {
    gap: 8px;
    min-height: 32px;
  }
  .compact .bw-label {
    font-size: 12.5px;
  }
  .compact .bw-clock {
    font-size: 12.5px;
    margin: 0;
  }
  /* Stop as an icon: a 30 px square, the same danger edge, for a thumb. */
  .bw-stop.icon {
    width: 30px;
    height: 30px;
    min-height: 0;
    padding: 0;
    justify-content: center;
    gap: 0;
  }
  /* B's line, reduced: one thin dashed line along the bottom edge; the packet runs along all of it. */
  .bw-track {
    position: absolute;
    left: 10px;
    right: 10px;
    bottom: 3px;
    height: 1px;
    background: repeating-linear-gradient(90deg, color-mix(in srgb, var(--sig) 35%, transparent) 0 6px, transparent 6px 12px);
    overflow: hidden;
  }

  /* In an aside the card shows once, under the answer beside the aside's own Stop (AsideTranscript), not also in
     the answer's trace (today showed the wait twice). */
  /* Full review (mac-ui nit 6): ~~`.of-aside .bw.chat { display: none }`~~ — the reply no longer draws a card in an
     aside (`bgWait`); its working row says the wait until the aside's own card is up, then gives way to it. */
  :global(.of-aside:has(.bw.aside) .working) {
    display: none;
  }

  /* ---------- motion: Jarvis only, none under reduced motion ---------- */
  @media (prefers-reduced-motion: no-preference) {
    :global(:root:not([data-layout="classic"])) .bw {
      animation: bw-rise 380ms cubic-bezier(0.2, 0.9, 0.25, 1.1) both;
    }
    /* A's light running the top edge while it waits. */
    :global(:root:not([data-layout="classic"])) .bw .bw-run {
      display: block;
      position: absolute;
      left: 0;
      top: 0;
      width: 30%;
      height: 2px;
      background: linear-gradient(90deg, transparent, var(--accent-ink));
      box-shadow: 0 0 8px var(--accent);
      pointer-events: none;
      z-index: 3;
      animation: bw-runloop 2600ms cubic-bezier(0.45, 0, 0.25, 1) infinite;
    }
    /* B's packet running from Reply into the step; the step's node breathes; the clock ticks a glow. */
    :global(:root:not([data-layout="classic"])) .bw .bw-packet {
      display: block;
      position: absolute;
      left: 0;
      bottom: 2px;
      width: 28px;
      height: 3px;
      border-radius: 2px;
      background: linear-gradient(90deg, transparent, var(--accent-ink));
      box-shadow: 0 0 8px var(--accent);
      pointer-events: none;
      animation: bw-busloop 1800ms cubic-bezier(0.5, 0, 0.5, 1) infinite;
    }
    :global(:root:not([data-layout="classic"])) .bw .bw-track::after {
      content: "";
      position: absolute;
      top: -1px;
      left: 0;
      width: 28px;
      height: 3px;
      border-radius: 2px;
      background: linear-gradient(90deg, transparent, var(--accent-ink));
      box-shadow: 0 0 8px var(--accent);
      animation: bw-trackloop 2200ms cubic-bezier(0.5, 0, 0.5, 1) infinite;
    }
    :global(:root:not([data-layout="classic"])) .bw .bw-stn.step .bw-node {
      animation: bw-breathe 1800ms ease-in-out infinite;
    }
    :global(:root:not([data-layout="classic"])) .bw .bw-clock {
      animation: bw-tickglow 1s steps(1) infinite;
    }
    .bw-stop:active {
      transform: translateY(0.5px) scale(0.97);
      transition-duration: 40ms;
    }
    .bw-stop:hover {
      transform: translateY(-1px);
    }
  }

  @keyframes bw-rise {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }
  @keyframes bw-runloop {
    0% {
      transform: translateX(-100%);
      opacity: 0;
    }
    15% {
      opacity: 1;
    }
    70% {
      opacity: 1;
    }
    100% {
      transform: translateX(340%);
      opacity: 0;
    }
  }
  @keyframes bw-busloop {
    0% {
      left: var(--from, 0px);
      opacity: 0;
    }
    15% {
      opacity: 1;
    }
    85% {
      opacity: 1;
    }
    100% {
      left: var(--to, 34%);
      opacity: 0;
    }
  }
  @keyframes bw-trackloop {
    0% {
      left: -28px;
      opacity: 0;
    }
    15% {
      opacity: 1;
    }
    85% {
      opacity: 1;
    }
    100% {
      left: 100%;
      opacity: 0;
    }
  }
  @keyframes bw-breathe {
    50% {
      box-shadow: 0 0 2px var(--accent);
      opacity: 0.65;
    }
  }
  @keyframes bw-tickglow {
    0% {
      text-shadow: 0 0 6px color-mix(in srgb, var(--accent) 60%, transparent);
    }
    50% {
      text-shadow: none;
    }
  }
</style>
