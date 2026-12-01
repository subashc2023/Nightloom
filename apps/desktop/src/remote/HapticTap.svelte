<script lang="ts">
  /**
   * Item 1048: Keepsake's variant F (the only script-free way iOS ticks, his test 2026-09-26): the tap target is a
   * <label> wrapping a visually hidden native switch, so his finger toggles a real switch and iOS plays its haptic.
   * Elsewhere (Android) the switch's change also calls navigator.vibrate(10). The label acts as a button.
   */
  import type { Snippet } from "svelte";
  import { hapticsOn } from "./haptics";

  interface Props {
    onpress: () => void;
    children: Snippet;
    class?: string;
    label?: string;
    disabled?: boolean;
    title?: string;
    on?: boolean;
    act?: string;
  }
  let { onpress, children, class: cls = "", label, disabled = false, title, on = false, act }: Props = $props();

  /** Read once: the Haptics switch in Settings off draws no switch, so iOS has nothing to tick. */
  const haptic = hapticsOn();
  function changed() {
    if (disabled) return;
    navigator.vibrate?.(10);
    onpress();
  }
  function clicked() {
    if (!haptic && !disabled) onpress();
  }
  function key(e: KeyboardEvent) {
    if (disabled) return;
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      onpress();
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
<label
  class="ht {cls}"
  class:on
  class:off={disabled}
  role="button"
  tabindex={disabled ? -1 : 0}
  aria-label={label}
  aria-disabled={disabled}
  aria-pressed={on || undefined}
  {title}
  data-act={act}
  onkeydown={key}
  onclick={clicked}
>
  {#if haptic}<input class="ht-sw" type="checkbox" {...{ switch: true }} tabindex="-1" aria-hidden="true" {disabled} onchange={changed} />{/if}
  {@render children()}
</label>

<style>
  .ht {
    position: relative;
    cursor: pointer;
    -webkit-tap-highlight-color: transparent;
    user-select: none;
    -webkit-user-select: none;
  }
  .ht.off {
    cursor: default;
    opacity: 0.45;
  }
  /* Visually hidden but a real, tappable switch under the finger (opacity 0, 1 px; variant F). */
  .ht-sw {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
    margin: 0;
    pointer-events: none;
    left: 0;
    top: 0;
  }
</style>
