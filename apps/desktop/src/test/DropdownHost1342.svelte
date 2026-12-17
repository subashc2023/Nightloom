<script lang="ts">
  // Item 1342 review: a test host shaped as Settings uses the dropdown — a window Escape that closes the "modal"
  // (SettingsModal.svelte's `<svelte:window {onkeydown} />`) and the dropdown inside a <label> with its own text.
  import Dropdown from "../lib/Dropdown.svelte";

  let { onchange }: { onchange?: (v: string) => void } = $props();
  let modal = $state(true);
  let value = $state("a");
  function onkeydown(e: KeyboardEvent) {
    if (e.key === "Escape") modal = false;
  }
</script>

<svelte:window {onkeydown} />
<div class="host" data-modal={modal ? "open" : "closed"}>
  <label class="lab"
    ><span class="lab-text">Rule:</span>
    <Dropdown
      label="Rule"
      bind:value
      {onchange}
      options={[
        { value: "a", label: "Alpha" },
        { value: "b", label: "Bravo" },
      ]}
    /></label
  >
</div>
