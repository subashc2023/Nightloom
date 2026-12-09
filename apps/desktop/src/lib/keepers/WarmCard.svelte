<script lang="ts">
  /*
   * Item 1234, option C: "Kept warm" as a panel on Home's Watching view (the stage's Panel: ruled mono heading,
   * the live dot while any chat is warm), holding the same list as Settings (KeepersList, item 913): name,
   * cold-at, next ping, hold, spend, Extend and Stop. Not drawn while nothing is warm (Home grows, item 944).
   */
  import { onMount } from "svelte";
  import Panel from "../homeStage/Panel.svelte";
  import KeepersList from "../KeepersList.svelte";
  import { keepWarm, loadAllKeepWarm } from "../keepWarm.svelte";
  import { keeperRows } from "../keepWarm";

  let now = $state(Date.now());
  onMount(() => {
    void loadAllKeepWarm();
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });
  const n = $derived(keeperRows(keepWarm.byChat, now).length);
</script>

{#if n > 0}
  <div class="warm-card">
    <Panel title="Kept warm" sub={`${n} chat${n === 1 ? "" : "s"}`} live>
      <KeepersList />
    </Panel>
  </div>
{/if}

<style>
  .warm-card {
    flex: none;
    display: flex;
    flex-direction: column;
    width: 100%;
    max-width: 720px;
    max-height: 46%;
    min-height: 0;
  }
  .warm-card > :global(.h9-panel) {
    flex: 0 1 auto;
    min-height: 0;
  }
</style>
