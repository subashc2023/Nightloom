<script lang="ts">
  /**
   * Item 1048: Keepsake's variants E + F — a transparent <label> laid over a control the page already styles (the
   * composer's Send and Stop), wrapping a hidden native switch, so his finger toggles the switch and iOS ticks. The parent must be
   * `position: relative`. The switch takes the tap; `onpress` runs the control's own action. Not drawn when the
   * control is disabled (the tap then reaches the disabled control) or when Haptics is off in Settings.
   */
  import { hapticsOn } from "./haptics";
  let { onpress, disabled = false, label }: { onpress: () => void; disabled?: boolean; label?: string } = $props();
  const haptic = hapticsOn();
  function changed() {
    navigator.vibrate?.(10);
    onpress();
  }
</script>

{#if haptic && !disabled}
  <label class="ho" title={label} aria-hidden="true"><input type="checkbox" {...{ switch: true }} tabindex="-1" onchange={changed} /></label>
{/if}

<style>
  .ho {
    position: absolute;
    inset: 0;
    z-index: 2;
    cursor: pointer;
    border-radius: inherit;
    -webkit-tap-highlight-color: transparent;
  }
  .ho input {
    position: absolute;
    left: 0;
    top: 0;
    width: 1px;
    height: 1px;
    margin: 0;
    opacity: 0;
    pointer-events: none;
  }
</style>
