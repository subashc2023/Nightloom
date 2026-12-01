<script lang="ts">
  /** Item 1048 (mock phone 1, B's dock): Home · Chats · Jobs · Search, and the round New chat. Each tab tap ticks
   *  (HapticTap, Keepsake F). The dock hides while a chat or the keyboard is up (Remote decides). */
  import HapticTap from "./HapticTap.svelte";
  import P2Icon from "./P2Icon.svelte";
  import { PHONE_TABS, type PhoneTab } from "./phoneShell";

  interface Props {
    tab: PhoneTab;
    /** Badges: needs-you on Home, failed or waiting jobs on Jobs. */
    badges?: Partial<Record<PhoneTab, number>>;
    /** Item 1065: the drawer is open — the dock leaves with the page (the drawer motion: ride, sink or morph). */
    away?: boolean;
    /** Item 1065 (Lock-on): the drawer has just closed — the dock comes back (a small glint redraws it bottom to top). */
    back?: boolean;
    onpick: (t: PhoneTab) => void;
    onnew: () => void;
  }
  let { tab, badges = {}, away = false, back = false, onpick, onnew }: Props = $props();
</script>

<div class="p2-dockw" class:away class:back={back && !away} data-dock inert={away} aria-hidden={away ? "true" : undefined}>
  <nav class="p2-dock p2-g" aria-label="Places">
    {#each PHONE_TABS as t (t.id)}
      <HapticTap class="p2-dk {tab === t.id ? 'on' : ''}" on={tab === t.id} label={(badges[t.id] ?? 0) > 0 ? `${t.label}, ${badges[t.id]} ${t.id === "home" ? "need you" : "running"}` : t.label} act={`tab-${t.id}`} onpress={() => onpick(t.id)}>
        <P2Icon name={t.id} />
        <span>{t.label}</span>
        {#if (badges[t.id] ?? 0) > 0}<i class="p2-badge b-{t.id}" aria-hidden="true">{badges[t.id]}</i>{/if}
      </HapticTap>
    {/each}
  </nav>
  <i class="p2-rise" aria-hidden="true"></i>
  <HapticTap class="p2-a p2-fab" label="New chat" act="new-chat" onpress={onnew}><P2Icon name="pencil" /></HapticTap>
</div>
