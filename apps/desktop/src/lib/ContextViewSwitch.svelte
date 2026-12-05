<script lang="ts">
  /**
   * Item 1173: the switch between the model's context and the whole history. Home's glass buttons (.jb,
   * homeStage/Btn.svelte) in one rail; the view shown is locked on with the question card's corner ticks
   * (AskQuestions.svelte `.aq-opt.on`), so the lit half never reads as a hovered one.
   */
  import Btn from "./homeStage/Btn.svelte";
  let {
    view,
    tipM = "",
    tipW = "",
    wholeLabel = "Whole chat",
    onpick,
  }: { view: "model" | "whole"; tipM?: string; tipW?: string; wholeLabel?: string; onpick: (v: "model" | "whole") => void } = $props();
</script>

<div class="fh-lock" role="radiogroup" aria-label="Which view of the chat" data-fh-switch>
  <Btn small icon="think" on={view === "model"} tip={tipM} onclick={(e) => (e.preventDefault(), onpick("model"))}
    ><i class="fh-tk a" aria-hidden="true"></i><i class="fh-tk b" aria-hidden="true"></i>Model's view</Btn
  >
  <Btn small icon="full" on={view === "whole"} tip={tipW} onclick={(e) => (e.preventDefault(), onpick("whole"))}
    ><i class="fh-tk a" aria-hidden="true"></i><i class="fh-tk b" aria-hidden="true"></i>{wholeLabel}</Btn
  >
</div>

<style>
  /* Home's .jb pair (stage.css:157–169: fill, hover glow, filament underline, press sink), full width. */
  .fh-lock {
    display: flex;
    gap: 6px;
    margin-top: 8px;
  }
  .fh-lock :global(.jb) {
    flex: 1 1 0;
    min-width: 0;
    padding: 0 6px;
  }
  /* The lit half: the question card's lock-on (AskQuestions.svelte ~860–918): two 7 px corner ticks in the
     accent that slide in on hover and stay on the picked one, its text in accent-ink. */
  .fh-lock :global(.fh-tk) {
    position: absolute;
    width: 7px;
    height: 7px;
    box-sizing: border-box;
    border: 1.5px solid var(--bracket, var(--accent));
    opacity: 0;
    pointer-events: none;
    transition:
      opacity 0.15s,
      transform 0.25s cubic-bezier(0.2, 0.9, 0.25, 1.3);
  }
  .fh-lock :global(.fh-tk.a) {
    left: -3px;
    top: -3px;
    border-right: 0;
    border-bottom: 0;
    transform: translate(-5px, -5px);
  }
  .fh-lock :global(.fh-tk.b) {
    right: -3px;
    bottom: -3px;
    border-left: 0;
    border-top: 0;
    transform: translate(5px, 5px);
  }
  .fh-lock :global(.jb:hover .fh-tk),
  .fh-lock :global(.jb.on .fh-tk) {
    opacity: 1;
    transform: none;
  }
  .fh-lock :global(.jb:not(.on)) {
    color: var(--dim);
  }
  @media (prefers-reduced-motion: reduce) {
    .fh-lock :global(.fh-tk) {
      transition: none;
    }
  }
</style>
