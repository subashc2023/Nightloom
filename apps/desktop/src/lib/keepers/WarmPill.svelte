<script lang="ts">
  /*
   * Item 1234 (his pick of option A, blocker 2603: "the one where it's like above the terminal"): "N warm" in the sidebar's foot while any chat's cache is kept warm (hidden at 0), the
   * Jarvis read-out (`.j-read`, item 1140). A click opens "Chats kept warm now" (KeepersList, item 913) as the
   * app's HUD menu (item 620: brackets spring out of the read-out); Esc or a click away closes it.
   */
  import { onMount } from "svelte";
  import KeepersList from "../KeepersList.svelte";
  import { keepWarm, loadAllKeepWarm, sleepAll } from "../keepWarm.svelte";
  import { keeperRows } from "../keepWarm";
  import { hudIn, hudOut } from "../hudMenu";
  import { tip } from "../tip";

  let now = $state(Date.now());
  let open = $state(false);
  let btn = $state<HTMLButtonElement | null>(null);
  let at = $state({ left: 0, bottom: 0 });
  onMount(() => {
    void loadAllKeepWarm();
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });
  const n = $derived(keeperRows(keepWarm.byChat, now).length);
  $effect(() => {
    if (n === 0) open = false;
  });
  let sleeping = $state(false);
  async function sleep() {
    sleeping = true;
    await sleepAll();
    sleeping = false;
    open = false;
  }
  function toggle() {
    if (!open && btn) {
      const r = btn.getBoundingClientRect();
      at = { left: Math.max(8, r.left), bottom: innerHeight - r.top + 6 };
    }
    open = !open;
  }
</script>

<svelte:window onkeydown={(e) => open && e.key === "Escape" && (open = false)} />

{#if n > 0}
  <button class="warm-pill" bind:this={btn} aria-expanded={open} onclick={toggle} use:tip={open ? null : `${n} chat${n === 1 ? "" : "s"} kept warm\nExtend or stop each here`}>
    {#key n}<span class="j-read" aria-label="{n} warm"
        ><i class="jr-dot" aria-hidden="true"></i><span class="jr-n">{n}</span> <span class="jr-w">warm</span><i class="jr-bk l" aria-hidden="true"></i><i
          class="jr-bk r"
          aria-hidden="true"
        ></i></span
      >{/key}
    <span class="what">caches kept warm</span>
  </button>
{/if}
{#if open}
  <button class="away" aria-label="Close the list" onclick={() => (open = false)}></button>
  <div class="warm-pop hud-m" role="dialog" aria-label="Chats kept warm now" style:left="{at.left}px" style:bottom="{at.bottom}px" in:hudIn|global={{ anchor: btn }} out:hudOut|global>
    <div class="head-row">
      <div class="hud-head">Chats kept warm now</div>
      <!-- Item 1240 (his "a sleep button … whenever i go to bed"): every keeper stops until its next message, the
           away server's too; no confirm (nothing is lost), Undo in the toast. -->
      <button class="ns-btn small sleep" disabled={sleeping} use:tip={"Going to bed? Stop every chat's keep-warm\nUntil its next message · Undo in the toast"} onclick={() => void sleep()}>☾ Sleep</button>
    </div>
    <div class="body"><KeepersList opens onopen={() => (open = false)} /></div>
  </div>
{/if}

<style>
  .warm-pill {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 9px 16px 7px;
    background: transparent;
    border: none;
    color: var(--ink2);
    font: 12.5px var(--sans);
    cursor: pointer;
    text-align: left;
  }
  .warm-pill:hover {
    color: var(--ink);
  }
  .warm-pill:hover .j-read {
    background: linear-gradient(90deg, color-mix(in srgb, var(--jr) 26%, transparent), color-mix(in srgb, var(--jr) 6%, transparent));
  }
  .warm-pill:active .j-read {
    transform: scale(0.97);
  }
  .warm-pill[aria-expanded="true"] .j-read {
    background: linear-gradient(90deg, color-mix(in srgb, var(--jr) 30%, transparent), color-mix(in srgb, var(--jr) 8%, transparent));
  }
  .what {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .away {
    position: fixed;
    inset: 0;
    z-index: 60;
    background: transparent;
    border: none;
    cursor: default;
  }
  .warm-pop {
    position: fixed;
    z-index: 61;
    width: 480px;
    max-width: calc(100vw - 16px);
    max-height: min(60vh, 460px);
    overflow-y: auto;
    border: 1px solid var(--line2);
    border-radius: 8px;
    background: var(--raised);
    padding: 6px 8px 8px;
    box-sizing: border-box;
  }
  .head-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 0 4px;
  }
  .hud-head {
    flex: 1;
    padding: 4px 4px 8px;
  }
  .sleep {
    flex: none;
  }
</style>
