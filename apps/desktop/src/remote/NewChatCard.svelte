<script lang="ts">
  /**
   * Item 1065, New chat 1 (his pick, 1:18 PM Dec 1): round-1 B's lock-on card with round-1 C's decoding headline.
   * The card is the picker — Project, Model, Effort and Mode open in place (the question card's options), Runs on
   * and the plan use are read-only. Opening a row folds the headline away for room; a pick decodes into its row and
   * flies down into its composer chip (`[data-nc-chip=<row>]`, drawn by Remote.svelte in the composer). The chips are
   * a second door: tapping one sets `open` here, which opens its row and locks the card on again.
   * Styles: screens1065.css (§ New chat 1).
   */
  import { onMount, tick } from "svelte";
  import { modelsOr } from "../lib/modelList";
  import type { Rail, RailPatch } from "./client";
  import { EFFORTS, cardRows, decodeInto, flyToChip, glideFrom, measure, modeOf, modePatch, stillNow, type CardRow } from "./screens1065";

  interface Props {
    projects: { id: string; name: string }[];
    /** The project the chat starts in. */
    here: string | null;
    /** Its name when the list does not hold it (no project list from this host). */
    hereName: string;
    /** The dot's class for a project ("p2-h3", "k-dim"). */
    dot: (pid: string) => string;
    rail: Rail | null;
    /** The model as the composer names it ("Opus 5.5", "default"). */
    modelWord: string;
    /** Engine · host · not-ready reason · 5h · week (N11). */
    readout: string;
    /** The readout's dot: ok, run (busy) or bad (offline). */
    tone: "ok" | "run" | "bad";
    /** "the Mac · Claude Code". */
    runsOn: string;
    /** "Your first message starts the chat on the Mac." (N12). */
    note: string;
    /** Which row is open; a composer chip sets it (the second door). */
    open: CardRow | null;
    onproject: (pid: string) => void;
    /** No project list from this host: the project sheet (N7). */
    onprojectsheet: () => void;
    onpatch: (patch: RailPatch) => Promise<boolean>;
  }
  let { projects, here, hereName, dot, rail, modelWord, readout, tone, runsOn, note, open = $bindable(), onproject, onprojectsheet, onpatch }: Props = $props();

  const rows = $derived(cardRows(rail));
  const models = $derived(modelsOr(rail?.models));
  const otherModel = $derived(rail?.model && !models.includes(rail.model) ? rail.model : null);
  const mode = $derived(modeOf(rail));
  const projectName = $derived(projects.find((p) => p.id === here)?.name ?? hereName);
  const LABEL: Record<CardRow, string> = { project: "Project", model: "Model", effort: "Effort", mode: "Mode" };

  let card = $state<HTMLElement | null>(null);
  let head = $state<HTMLElement | null>(null);
  let title = $state<HTMLElement | null>(null);
  /** Bumped to replay the lock-on (the brackets fly in, the scan sweeps, the veil lifts). */
  let lockN = $state(0);
  const still = stillNow();
  /** Item 1065e: the card's motion, short enough that a pick settles in ≤ 250 ms (was 340 / 300). */
  const GLIDE_MS = 200;
  const UNCLIP_MS = 170;

  onMount(() => {
    if (head) decodeInto(head, "START A CHAT", 3);
    if (title) decodeInto(title, "What are we making?", 11);
  });

  /** Everything in the page that moves when a row opens or closes: the card, its rows, its foot. */
  function movers(): Element[] {
    const c = card?.closest("[data-new-chat]");
    return c ? [...c.querySelectorAll("[data-nc-glide]")] : [];
  }

  async function setOpen(k: CardRow | null) {
    const before = measure(movers());
    open = k;
    await tick();
    glideFrom(before, GLIDE_MS);
  }

  // A chip door (Remote sets `open` from outside): lock the card on again, as the mock does.
  let lastOpen: CardRow | null = null;
  $effect(() => {
    const k = open;
    if (k && k !== lastOpen) lockN++;
    lastOpen = k;
  });

  function valueOf(k: CardRow): string {
    if (k === "project") return projectName;
    if (k === "model") return modelWord;
    if (k === "effort") return rail?.effort || "default";
    return mode ?? "Normal";
  }

  // Item 1065e: the row's value is drawn by Svelte (no decode written into it: that left Svelte's text node detached,
  // so a later change or a refused pick never showed); the pick's motion is the flight into its chip.
  function landed(k: CardRow, word: string) {
    const v = card?.querySelector<HTMLElement>(`[data-nc-row="${k}"] [data-val]`);
    flyToChip(v ?? null, document.querySelector(`[data-nc-chip="${k}"]`), word);
  }

  /** A pick registers at once (his 2:08 PM "i click home and have to wait for like 2s"): the row closes and the value
   *  flies in the same frame; the host's answer comes after (Remote's patch takes the pick first, puts it back on a
   *  refusal). */
  async function pick(k: CardRow, value: string) {
    if (k === "project") {
      onproject(value);
      await setOpen(null);
      landed(k, projects.find((p) => p.id === value)?.name ?? value);
      return;
    }
    const patch: RailPatch = k === "model" ? { model: value } : k === "effort" ? { effort: value } : modePatch(value as "Plan" | "Normal", rail);
    const answer = onpatch(patch);
    await setOpen(null);
    landed(k, k === "model" ? value || "default" : k === "effort" ? value || "default" : value);
    await answer;
  }

  /** The options panel opens downward by its clip (transform/opacity/clip-path only). */
  function unclip(_n: Element) {
    return {
      duration: still ? 0 : UNCLIP_MS,
      easing: (t: number) => 1 - Math.pow(1 - t, 3),
      css: (t: number) => `clip-path: inset(0 0 ${((1 - t) * 100).toFixed(1)}% 0); opacity: ${Math.min(1, t * 1.8)};`,
    };
  }
</script>

<div class="nc5" data-nc5>
  <div class="nc5-hello" class:folded={open !== null} aria-hidden={open !== null}>
    <div class="nc5-title" bind:this={title}>What are we making?</div>
    <p class="nc5-read"><span class="dot" class:ok={tone === "ok"} class:run={tone === "run"} class:bad={tone === "bad"}></span>{readout}</p>
  </div>
  <div class="nc5-card p2-g" class:relock={lockN > 0} bind:this={card} data-nc-glide data-nc-card>
    {#key lockN}
      <i class="nc5-br tl"></i><i class="nc5-br tr"></i><i class="nc5-br bl"></i><i class="nc5-br br"></i><i class="nc5-scan"></i><i class="nc5-veil"></i>
    {/key}
    <div class="nc5-h"><span class="nc5-q">›</span><b bind:this={head}>START A CHAT</b></div>
    {#each rows as k (k)}
      <div class="nc5-row" class:open={open === k} data-nc-row={k} data-nc-glide>
        <button
          class="nc5-rh"
          aria-expanded={open === k}
          onclick={() => (k === "project" && projects.length === 0 ? onprojectsheet() : void setOpen(open === k ? null : k))}
        >
          <span class="nc5-l">{LABEL[k]}</span>
          <span class="nc5-v">{#if k === "project"}<span class="p2-pdot {dot(here ?? '')}"></span>{/if}<b data-val>{valueOf(k)}</b></span>
          <svg class="nc5-c" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg>
        </button>
        {#if open === k}
          <div class="nc5-opts" in:unclip role="radiogroup" aria-label={LABEL[k]}>
            {#if k === "project"}
              {#each projects as p, i (p.id)}
                <button class="nc5-opt" class:cur={p.id === here} style:--i={i} role="radio" aria-checked={p.id === here} onclick={() => void pick("project", p.id)}>
                  <i class="nc5-mk"></i><span class="p2-pdot {dot(p.id)}"></span><span>{p.name}</span>{#if p.id === here}<em>now</em>{/if}
                </button>
              {/each}
            {:else if k === "model"}
              {#each ["", ...models] as m, i (m)}
                {@const on = (rail?.model ?? "") === m}
                <button class="nc5-opt" class:cur={on} style:--i={i} role="radio" aria-checked={on} onclick={() => void pick("model", m)}>
                  <i class="nc5-mk"></i><span>{m || "default"}</span>{#if on}<em>now</em>{/if}
                </button>
              {/each}
              {#if otherModel}<button class="nc5-opt cur" disabled><i class="nc5-mk"></i><span>{otherModel}</span><em>now</em></button>{/if}
            {:else if k === "effort"}
              {#each EFFORTS as e, i (e)}
                {@const on = (rail?.effort ?? "") === e}
                <button class="nc5-opt" class:cur={on} style:--i={i} role="radio" aria-checked={on} onclick={() => void pick("effort", e)}>
                  <i class="nc5-mk"></i><span>{e || "default"}</span>{#if on}<em>now</em>{/if}
                </button>
              {/each}
            {:else}
              {#each ["Normal", "Plan"] as m, i (m)}
                {@const on = (mode ?? "Normal") === m}
                <button class="nc5-opt" class:cur={on} style:--i={i} role="radio" aria-checked={on} onclick={() => void pick("mode", m)}>
                  <i class="nc5-mk"></i><span>{m}</span>{#if on}<em>now</em>{/if}
                </button>
              {/each}
            {/if}
          </div>
        {/if}
      </div>
    {/each}
    <div class="nc5-row ro" data-nc-glide>
      <div class="nc5-rh"><span class="nc5-l">Runs on</span><span class="nc5-v"><span class="dot" class:ok={tone === "ok"} class:run={tone === "run"} class:bad={tone === "bad"}></span><b>{runsOn}</b></span></div>
    </div>
    <p class="nc5-foot" data-nc-glide>{note}</p>
  </div>
</div>
