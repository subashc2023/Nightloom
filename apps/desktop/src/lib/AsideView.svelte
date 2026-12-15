<script lang="ts">
  import { asideCarryTokens, carryNote } from "./asideCarry";
  import { asideMidTurnTip } from "./asideUpdates";
  import { chatLabel } from "./chatLabel";
  import { tip } from "./tip";
  import { asideFitRows } from "./asideFit";
  import { renderReply } from "./markdown";
  import { app, asideAsking, asideOf, asideTabThread, type Aside } from "./state.svelte";
  import { holdKey, shownAside, type Held } from "./asideHold";
  import { redrawOnError } from "./errorWatch.svelte";
  import { quoteLabel } from "./asideQuote";
  import Icon from "./Icon.svelte";
  import { untrack } from "svelte";
  // Backlog 283: the chat's composer and message pieces.
  import Composer from "./Composer.svelte";
  import StartCards from "./StartCards.svelte";
  import { isHome } from "./home";
  import { asideScrollKey } from "./scroll.svelte";
  import { asideLabel } from "./asides";
  import { renameAside } from "./asides.svelte";
  import { closeAsideToChat, refillAsideTab, reopenIntoTab } from "./asideSidebar.svelte";
  import { blankDraft } from "./state/asides.svelte";
  import { pastOf } from "./asideHistory.svelte";
  import AsideNameEdit from "./AsideNameEdit.svelte";
  import AsideFoldPanel from "./AsideFoldPanel.svelte";
  import * as tabs from "./tabs";
  import { fmtTokens } from "./tokens";
  // Item 674: the thread is drawn by the chat's transcript; Classic's too
  // since item 856 (it kept `AsideThread` and its own scroller until then).
  import AsideTranscript from "./AsideTranscript.svelte";
  import { classic } from "./layout.svelte";
  // Item 685: the header card folds to one line down the thread.
  import { foldAnimates, keepHead, keptHead, nextFold } from "./asideHeadFold";
  import { reducedMotion } from "./sendMotion";

  /**
   * An aside thread as a tab of its own (nightshift backlog 130 part 2,
   * 2026-09-17; blocker 194): the same thread the transcript's card
   * draws — the open chat's `app.aside`, or a stashed thread of a chat
   * that is not open — read from where it lives, never copied. While
   * this tab exists the transcript hides its card, and closing the tab
   * shows the card again; nothing enters the chat either way.
   *
   * A follow-up is ~~offered~~ sent only while the tab's chat is the open
   * one: the backend forks the *open* chat for an aside, so a follow-up
   * from another chat's tab would be answered from the wrong context.
   * ~~The thread of a chat that is not open reads as it was, with a line
   * saying where to continue it.~~ Since backlog 238 (2026-09-26) the
   * composer at the foot is there regardless — he can type — and its line
   * says to open the chat, with a button that does; only Send waits.
   *
   * Several threads per chat since backlog 176 (2026-09-23): the tab
   * names its `thread`, so two aside tabs show two threads; a tab made
   * without one shows the chat's front (newest) thread, as before. Every
   * action is this thread's.
   */
  let { session, thread = null }: { session: string; thread?: number | null } = $props();

  // Item 1279: the store's thread may read null for a tick (a list swapped mid-flush); the view keeps the last
  // thread it showed until the null outlasts a frame, so a running aside never blanks. Only a null that lasts is
  // the thread gone (704's refill, the hint below).
  const live = $derived(asideOf(session, thread));
  const keptKey = $derived(holdKey(session, thread));
  let kept = $state<Held<Aside>>(null);
  let gone = $state(false);
  $effect(() => {
    const a = live;
    const k = keptKey;
    if (a) {
      untrack(() => {
        kept = { key: k, value: a };
        gone = false;
      });
      return;
    }
    const s = session;
    const t = thread;
    const id = requestAnimationFrame(() => {
      if (!asideOf(s, t)) gone = true;
    });
    return () => cancelAnimationFrame(id);
  });
  const aside = $derived(shownAside(live, kept, keptKey, gone));
  const redrawBody = redrawOnError("aside tab thread");
  const redrawFoot = redrawOnError("aside tab box");
  const open = $derived(session === app.activeSessionId);
  const asking = $derived(asideAsking(aside));
  const last = $derived(aside?.turns[aside.turns.length - 1] ?? null);
  /** Item 1266: its own exchanges, re-sent and written again with every question (the composer's chip prices them). */
  const carryTip = $derived.by(() => {
    const n = asideCarryTokens(aside ?? null);
    return n > 0 ? `\n${carryNote(n).replace("Includes this aside's own", "The next question re-sends its own")}` : "";
  });
  // The tab this view is drawn in, for the Close's way back (item 266).
  const myTab = $derived(
    tabs
      .allTabs(app.tabs)
      .find(
        (t) =>
          t.content.kind === "aside" &&
          t.content.session === session &&
          (asideTabThread(t.content) ?? null) === (thread ?? null),
      )?.id ?? null,
  );
  // Item 704: a tab whose thread is gone (closed by its card's ×, the
  // sidebar or a fold — anything but this tab's Close) drew a blank page:
  // the hint lay under the Jarvis card and there was no box. It now gets an
  // empty aside of its chat at once, box and all, and offers the thread it
  // lost (the one it last showed, by its uid, else the chat's newest past
  // one) back from the Past list.
  let shownUid = $state<string | null>(null);
  $effect(() => {
    const u = aside?.uid ?? null;
    if (u && aside && !blankDraft(aside)) untrack(() => (shownUid = u));
  });
  $effect(() => {
    if (aside || !open || !myTab) return;
    const id = myTab;
    untrack(() => refillAsideTab(id));
  });
  const lost = $derived.by(() => {
    if (!aside || !blankDraft(aside)) return null;
    const past = pastOf(session);
    return past.find((p) => shownUid !== null && p.thread.uid === shownUid) ?? past[past.length - 1] ?? null;
  });
  let naming = $state(false);
  // Item 673 C1: the card's quote, folded to two lines until clicked.
  let quoteOpen = $state(false);
  $effect(() => {
    void (aside?.uid ?? aside?.id);
    untrack(() => (quoteOpen = false));
  });
  const chatName = $derived.by(() => {
    const s = app.sessions.find((x) => x.id === session);
    return chatLabel(s, session.slice(0, 8));
  });

  // ~~The tab's own scroller: kept place (065, 502) and follow (485)~~ —
  // Classic's `AsideThread` view's; since item 856 Classic draws the thread
  // through its transcript too, which keeps both.

  // Item 685 (his "when I scroll down, it automatically has an animation
  // to become like a one-line thing … once I scroll up to the top … re-get
  // into this format"): Jarvis's header card folds to a strip — the title,
  // Fold into thread, Close — past 48 px down the thread and unfolds under
  // 16 px (`asideHeadFold.ts`). The band in the layout is the strip's
  // height and the full card lies over the thread's head, whose room
  // (`room` below, the transcript's `lead`) is the card's extra height, so
  // a fold moves nothing in the thread. The fold is read from the
  // scroller's own place, so on coming back it follows the place put back.
  let folded = $state(false);
  let animate = $state(false);
  // Item 886: from the height this thread's card last had, so the room is
  // there before the transcript puts the place back.
  const headKey = $derived(`${session}:${aside?.uid ?? aside?.id ?? ""}`);
  let headFull = $state(untrack(() => keptHead(headKey)));
  let fullEl = $state<HTMLDivElement | null>(null);
  let bodyEl = $state<HTMLDivElement | null>(null);
  let lastInput = -Infinity;
  let held = false;
  // Renaming keeps the full card, where the name's field is.
  const showFolded = $derived(folded && !naming);
  function readFold(top: number): void {
    const next = nextFold(folded, top);
    if (next === folded) return;
    animate = foldAnimates(reducedMotion(), held, performance.now() - lastInput);
    folded = next;
  }
  function bodyScrolled(e: Event): void {
    const t = e.target;
    if (t instanceof HTMLElement && t.classList.contains("transcript")) readFold(t.scrollTop);
  }
  const touched = () => (lastInput = performance.now());
  // The card's full height, for its room in the thread and its unfold.
  $effect(() => {
    const el = fullEl;
    if (!el) return;
    const key = headKey;
    const read = () => {
      headFull = el.offsetHeight;
      keepHead(key, headFull);
    };
    read();
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  });
  // The place put back (another thread, or the tab shown again): the fold
  // follows it at once, without the animation.
  $effect(() => {
    void (aside?.uid ?? aside?.id);
    const body = bodyEl;
    if (!body) return;
    const id = requestAnimationFrame(() => {
      const t = body.querySelector<HTMLElement>(".transcript");
      if (t) untrack(() => readFold(t.scrollTop));
    });
    return () => cancelAnimationFrame(id);
  });

  // ~~The tab's own box (`AsideBox`, `asideComposer`), `submitAsk` /
  // `submitFollowUp`~~ — the chat's composer since backlog 283 (`Composer`
  // with `aside`): the same box for the first question and every
  // follow-up (238's rule), now with the chat's controls; it types on a
  // chat that is not the open one and says to open it, as before.
  // Item 1055: the tab's size — a short or narrow pane's box takes fewer control rows (`asideFitRows`).
  let viewW = $state(0);
  let viewH = $state(0);
</script>

<svelte:window onpointerup={() => (held = false)} onpointercancel={() => (held = false)} />
<div class="aside-view" role="note" aria-label="aside, not part of the chat" style:--head-full={`${headFull}px`} bind:clientWidth={viewW} bind:clientHeight={viewH}>
  {#if classic()}
    <!-- Classic keeps round 1's Kicker strip as built (item 673 round 2). -->
    <!-- Item 673 (pick A, Kicker): the aside's own strip under the top bar —
         a kicker row (Aside · of ‹chat› · about · cached · Fold · Close), then
         the title, which wraps on whole words and is never cut mid-word. It
         sits outside the scroller, its content on the transcript's column. -->
    <header class="aside-head">
      <div class="aside-head-in">
        <div class="aside-head-row">
          <span class="aside-kick">Aside</span>
          <!-- One line (358): an untitled chat is named by its whole first
               prompt; the tip carries all of it. -->
          <span class="aside-view-of" use:tip={`An aside of “${chatName}”: answered from that chat's context, never part of it${asideMidTurnTip(aside)}`}
            >of <em>{chatName}</em></span
          >
          {#if aside?.parent}
            <!-- Item 1220: an aside asked from inside an aside names the aside it came from. -->
            <span class="aside-view-of" use:tip={`Asked from the aside “${aside.parent.label}”\nStarts from its context: the chat, then that aside`}
              >from <em>{aside.parent.label}</em></span
            >
          {/if}
          {#if aside?.quote}
            <span class="aside-about"><Icon name="reply" size={11} />about {quoteLabel(aside.quote, "card")}</span>
          {/if}
          {#if last && last.answer !== null && last.cacheRead > 0}
            <span class="aside-cache" use:tip={`${last.cacheRead.toLocaleString()} tokens read from cache${carryTip}`}
              >{fmtTokens(last.cacheRead)} cached</span
            >
          {/if}
          <span class="spacer"></span>
          {#if aside}
            <!-- Fold into thread (nightshift backlog 282). -->
            <AsideFoldPanel {aside} part="button" {open} />
          {/if}
          {#if aside}
            <!-- ~~× (only while the chat was open): "Dismiss the aside — the
                 thread ends"~~ — item 266 (2026-09-29, blocker 640): Close, on
                 every aside tab, moves the thread to the chat's Past list (the
                 card's ×) and takes him back to the chat it came from. -->
            <button
              class="ns-btn ghost small aside-view-close"
              use:tip={asking
                ? "Stop the answer, move this aside to the chat's Past list, and go back to the chat"
                : "Close this aside — it moves to the chat's Past list, reopenable — and go back to the chat"}
              onclick={() => closeAsideToChat(session, aside, myTab)}><Icon name="x" size={12} /> Close</button
            >
          {/if}
        </div>
        {#if aside}
          <!-- The thread's name (item 265): his, or its first question until
               he names it; a click renames it, here as in the sidebar and the
               asides list. -->
          {#if naming}
            <AsideNameEdit
              value={aside.name ?? ""}
              placeholder={asideLabel({ ...aside, name: undefined })}
              oncommit={(v) => {
                naming = false;
                renameAside(aside, v);
              }}
              oncancel={() => (naming = false)}
            />
          {:else}
            <button class="aside-view-name" class:unnamed={!aside.name} use:tip={"Rename this aside"} onclick={() => (naming = true)}
              >{asideLabel(aside, 120)}<span class="pen"><Icon name="pencil" size={12} /></span></button
            >
          {/if}
        {/if}
      </div>
    </header>
  {:else}
    <!-- Item 673 round 2 (his pick C1, Twin: "Do twin for the asdies
         thign"): the strip is a card, the composer's own box (fill, edge,
         corners, shadow and the lit brackets), so the aside opens and closes
         on the same object. A cap row (◆ ASIDE · of ‹chat› · rule · cached),
         the title (wraps on whole words), the quoted passage (two lines; a
         click shows all of it), then the composer's row: the about pill,
         Fold into thread with the Ask-aside coil, Close. -->
    <!-- Item 685: folded, the card is one line (the strip below); the band
         keeps the strip's height in the layout either way. -->
    <header class="aside-head twin" class:folded={showFolded} class:instant={!animate}>
      <div
        class="aside-head-in"
        style:height={showFolded ? "var(--strip-h)" : headFull ? `${headFull}px` : null}
      >
       <div class="aside-head-clip">
        <div class="aside-head-full" bind:this={fullEl} inert={showFolded} aria-hidden={showFolded}>
        <div class="aside-head-row">
          <span class="aside-kick">Aside</span>
          <span class="aside-view-of" use:tip={`An aside of “${chatName}”: answered from that chat's context, never part of it${asideMidTurnTip(aside)}`}
            >of <em>{chatName}</em></span
          >
          {#if aside?.parent}
            <!-- Item 1220: an aside asked from inside an aside names the aside it came from. -->
            <span class="aside-view-of" use:tip={`Asked from the aside “${aside.parent.label}”\nStarts from its context: the chat, then that aside`}
              >from <em>{aside.parent.label}</em></span
            >
          {/if}
          <span class="aside-rule" aria-hidden="true"></span>
          {#if last && last.answer !== null && last.cacheRead > 0}
            <span class="aside-cache" use:tip={`${last.cacheRead.toLocaleString()} tokens read from cache${carryTip}`}
              >{fmtTokens(last.cacheRead)} cached</span
            >
          {/if}
        </div>
        {#if aside}
          {#if naming}
            <AsideNameEdit
              value={aside.name ?? ""}
              placeholder={asideLabel({ ...aside, name: undefined })}
              oncommit={(v) => {
                naming = false;
                renameAside(aside, v);
              }}
              oncancel={() => (naming = false)}
            />
          {:else}
            <button class="aside-view-name" class:unnamed={!aside.name} use:tip={"Rename this aside"} onclick={() => (naming = true)}
              >{asideLabel(aside, 120)}<span class="pen"><Icon name="pencil" size={12} /></span></button
            >
          {/if}
        {/if}
        {#if aside?.quote}
          <!-- The passage, in the card (was the thread's lead): the app's
               reply quote, two lines; a click shows all of it. -->
          <div
            class="aside-head-quote"
            class:open={quoteOpen}
            role="button"
            tabindex="0"
            aria-expanded={quoteOpen}
            onkeydown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                quoteOpen = !quoteOpen;
              }
            }}
            use:tip={quoteOpen
              ? "The passage he highlighted, sent with the question exactly as selected — click to fold it to two lines"
              : "The passage he highlighted, sent with the question exactly as selected — click to show all of it"}
            onclick={() => (quoteOpen = !quoteOpen)}
          >
            {@html renderReply(aside.quote.text)}
          </div>
        {/if}
        <div class="aside-head-foot">
          {#if aside?.quote}
            <span class="aside-about"><Icon name="reply" size={11} />about {quoteLabel(aside.quote, "card")}</span>
          {/if}
          <span class="spacer"></span>
          {#if aside}
            <AsideFoldPanel {aside} part="button" {open} twin />
            <button
              class="ns-btn ghost aside-view-close"
              use:tip={asking
                ? "Stop the answer, move this aside to the chat's Past list, and go back to the chat"
                : "Close this aside — it moves to the chat's Past list, reopenable — and go back to the chat"}
              onclick={() => closeAsideToChat(session, aside, myTab)}><Icon name="x" size={12} /> Close</button
            >
          {/if}
        </div>
        </div>
        <!-- Item 685: the one line — the aside's title, then Fold into
             thread and Close as compact buttons. -->
        <div class="aside-head-strip" inert={!showFolded} aria-hidden={!showFolded}>
          <span class="aside-strip-mark" aria-hidden="true"></span>
          {#if aside}
            <span class="aside-strip-title" class:unnamed={!aside.name} use:tip={`${asideLabel(aside, 120)} — an aside of “${chatName}”`}
              >{asideLabel(aside, 120)}</span
            >
          {/if}
          <span class="spacer"></span>
          {#if aside}
            <AsideFoldPanel {aside} part="button" {open} twin />
            <button
              class="ns-btn ghost small aside-view-close"
              use:tip={asking
                ? "Stop the answer, move this aside to the chat's Past list, and go back to the chat"
                : "Close this aside — it moves to the chat's Past list, reopenable — and go back to the chat"}
              onclick={() => closeAsideToChat(session, aside, myTab)}><Icon name="x" size={12} /> Close</button
            >
          {/if}
        </div>
       </div>
      </div>
    </header>
  {/if}
  {#snippet room()}
    <!-- Item 685: the room the full card takes over the thread's head. -->
    <div class="aside-head-room" aria-hidden="true"></div>
  {/snippet}
  {#snippet quoted()}
    {#if aside?.quote}
      <blockquote class="aside-view-quote" use:tip={"The passage he highlighted, sent with the question exactly as selected"}>{@html renderReply(aside.quote.text)}</blockquote>
    {/if}
  {/snippet}
  {#if !aside}
    <!-- Item 704: with the card's room, so the hint is not under it; the
         open chat's tab is given an empty aside at once (the effect above),
         so this shows only for a chat that is not the open one. -->
    <div class="aside-view-scroll">
      <div class="aside-view-col">
        {#if !classic()}{@render room()}{/if}
        <p class="aside-view-hint">
          {#if open}
            No aside on this chat. Ask one from the composer's <em>Ask aside</em>, or highlight a passage in the
            transcript.
          {:else}
            This aside is closed or not open now. Open “{chatName}” to ask a new one here
            {#if pastOf(session).length > 0}, or reopen it from the chat's past asides{/if}.
          {/if}
        </p>
      </div>
    </div>
  {:else}
    <!-- Item 674: the chat's own transcript — its dot ground, rail, ⌄,
         reading place, tools — given this thread; the frame is positioned
         as the chat's `.content` is, for the ground's canvas and the ⌄. -->
    <!-- Item 685: the fold reads the thread's scroller (a scroll does not
         bubble, so it is caught on its way down) and his input, to animate
         only what he moved. -->
    <div
      class="aside-view-body"
      bind:this={bodyEl}
      onscrollcapture={bodyScrolled}
      onwheelcapture={touched}
      ontouchmovecapture={touched}
      onkeydowncapture={touched}
      onpointerdowncapture={() => {
        touched();
        held = true;
      }}
    >
      <!-- Item 673 C1: the quoted passage is in the header card now, so the
           transcript gets no quote as its `lead` (Classic still leads with
           it); since item 685 its lead is the card's room. -->
      <!-- Item 1279: an error in the thread is logged and the thread drawn again next frame, never left blank. -->
      <svelte:boundary onerror={redrawBody}>
        {#key aside?.uid ?? aside?.id}
          {#if aside}
            <AsideTranscript {aside} {open} owner={session} frame="full" scrollKey={asideScrollKey(session, aside.id)} lead={classic() ? quoted : room} />
          {/if}
        {/key}
        <!-- Item 1279b: between a fault and the redraw the body is never blank — one line, plain markup that cannot throw. -->
        {#snippet failed()}
          <p class="aside-view-reloading">Reloading the thread…</p>
        {/snippet}
      </svelte:boundary>
    </div>
  {/if}
  {#if aside}
    <!-- The tab's composer (nightshift backlog 238, 2026-09-26, his words:
         "a similar text box at the bottom of the screen with the send
         button for the aside"): fixed under the thread, always there — on
         first open, between exchanges, while an answer streams, and on a
         chat that is not the open one — where the Follow-up box used to
         sit at the thread's end, drawn only while this tab's chat was the
         open one and no answer ran. The text is the thread's own `unsent`
         (228), so it survives a tab switch and a relaunch; only Send takes
         it. -->
    <div class="aside-view-foot">
      <div class="aside-view-foot-inner">
        {#if lost && myTab}
          <!-- Item 704: the thread this tab lost, a click away. -->
          {@const tabId = myTab}
          {@const key = lost.key}
          <p class="aside-view-lost">
            The aside this tab showed was closed — it is in the chat's past asides.
            <button class="ns-btn aside-view-reopen" onclick={() => reopenIntoTab(tabId, key)}>Reopen it</button>
          </p>
        {/if}
        <!-- Since backlog 283 the chat's composer, in the aside's frame. -->
        <!-- Item 763 H5 (asides mirror the main chat): Home's Start cards over the aside tab's box. -->
        {#if isHome(app.project)}<div class="aside-start-cards"><StartCards /></div>{/if}
        <!-- Item 1279: as the thread's — the box is drawn again next frame; its text is the thread's own `unsent`. -->
        <svelte:boundary onerror={redrawFoot}>
          <Composer {aside} asideChat={session} takeFocus fitRows={asideFitRows({ width: viewW, height: viewH })} />
          {#snippet failed()}
            <p class="aside-view-reloading">Reloading the box…</p>
          {/snippet}
        </svelte:boundary>
      </div>
    </div>
  {/if}
</div>

<style>
  /* Item 1279b: the line a faulted thread or box shows until it is drawn again (next frame, else with back-off). */
  .aside-view-reloading {
    margin: 0;
    padding: 12px 16px;
    color: var(--dim);
    font-size: 13px;
  }
  /* The tab: the thread scrolls, the composer stays at the foot (238). */
  .aside-view {
    /* The aside's face (backlog 283), as the card's: the page tinted
       toward the accent and a dashed accent rule over the composer, so a
       tab of an aside never reads as a chat now their controls match. */
    --aside-tint: color-mix(in srgb, var(--paper) 89%, var(--accent));
    --aside-edge: color-mix(in srgb, var(--accent) 50%, var(--line2));
    --aside-well: color-mix(in srgb, var(--sheet) 94%, var(--accent));
    --user-bubble-bg: color-mix(in srgb, var(--aside-tint) 86%, var(--ink));
    /* Item 685: the folded header's one line (inside its border). */
    --strip-h: 38px;
    background: var(--aside-tint);
    box-shadow: inset 3px 0 0 var(--aside-edge);
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    font-family: var(--transcript-font, var(--sans));
    font-size: var(--transcript-size, 14px);
    color: var(--ink);
  }
  /* The chat's frame (backlog 358, his "the normal page looks fine"):
     the transcript's padding and its centred 760 px column, the composer
     the chat's width and place under it — ~~left-aligned with 24 px
     sides, the head running the pane's full width~~. */
  .aside-view-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 18px 20px 20px;
  }
  .aside-view-col {
    max-width: 760px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .aside-view-foot {
    flex: none;
    /* ~~2 px 20 px 18 px~~ — item 886: the box at the chat's height (the
       chat's composer: 12 px over, 22 px under; `.composer.aside` adds its
       8 px over). */
    padding: 4px 20px 22px;
    border-top: 1px dashed var(--aside-edge);
    background: var(--aside-tint);
  }
  .aside-view-foot-inner {
    max-width: 760px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  /* The composer's line under the box (358): one line, cut, as in the
     card — it named the chat by his whole prompt a second time; the
     chat's name inside it cut short, the format chip never giving way. */
  .aside-view :global(.composer.aside .aside-line) {
    /* Its text is its basis, shrunk to the row: a 0 basis split the row
       with the spacer and cut the chat's name whole. */
    flex: 1 1 auto;
    min-width: 0;
    /* ~~white-space: nowrap; overflow: hidden; text-overflow: ellipsis~~
       (struck 2026-11-18, item 833: in a narrow card it read "nothing …",
       his shots). It wraps now — its own row once the chips do not fit
       beside it, a second line under ~330 px; the chat's name inside stays
       capped (the em below), so 358's fifteen lines cannot come back. */
    white-space: normal;
  }
  .aside-view :global(.composer.aside .aside-line em) {
    display: inline-block;
    max-width: 14em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    vertical-align: bottom;
  }
  .aside-view :global(.composer.aside .bottom-toggle) {
    flex-shrink: 0;
  }
  /* Item 673, pick A (Kicker). */
  .aside-head {
    flex: none;
    background: var(--aside-tint);
    box-shadow: inset 3px 0 0 var(--aside-edge);
    border-bottom: 1px dashed var(--aside-edge);
    padding: 12px 20px;
  }
  .aside-head-in {
    max-width: 760px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .aside-head-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    min-height: 26px;
  }
  .aside-head-row > :global(*) {
    flex-shrink: 0;
  }
  .aside-head-row > .aside-view-of {
    flex: 0 1 auto;
  }
  /* Item 833 (Classic's tab head, measured at 320 px: Close ran 43 px past
     the tab's edge — nothing but "of ‹chat›" could shrink). It wraps, the
     buttons to the right of a second line; "of ‹chat›" asks only ~4em
     before it is cut, so the row wraps only once that is spent. */
  .aside-head:not(.twin) .aside-head-row {
    flex-wrap: wrap;
    row-gap: 4px;
    justify-content: flex-end;
  }
  .aside-head:not(.twin) .aside-head-row > .aside-view-of {
    flex: 1 1 4em;
    max-width: max-content;
  }
  .aside-head-row .spacer {
    flex: 1 1 0;
    min-width: 4px;
  }
  .aside-kick {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font: 500 10px var(--mono);
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--accent);
  }
  .aside-kick::before {
    content: "";
    width: 6px;
    height: 6px;
    transform: rotate(45deg);
    background: var(--accent);
    box-shadow: var(--glow-accent, none); /* none under Calm and Classic */
  }
  .aside-view-of {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-size: 12.5px;
    color: var(--ink2, var(--dim));
  }
  .aside-view-of em {
    font-style: normal;
    font-weight: 600;
    color: var(--ink);
  }
  .aside-about {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    white-space: nowrap;
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--accent-ink, var(--accent));
    background: var(--accent-soft, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 35%, transparent);
    border-radius: 999px;
    padding: 2px 9px 2px 7px;
  }
  .aside-cache {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
    white-space: nowrap;
  }
  .aside-view-name {
    align-self: flex-start;
    max-width: 100%;
    padding: 2px 6px;
    margin-left: -6px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--ink);
    font: inherit;
    font-size: 18px;
    font-weight: 600;
    line-height: 1.35;
    text-align: left;
    cursor: text;
    white-space: normal;
    overflow-wrap: break-word;
    /* Three lines at most, as a height: the label is 120 characters at
       most, so this only guards a very narrow pane. */
    display: block;
    max-height: calc(1.35em * 3 + 4px);
    overflow: hidden;
  }
  .aside-view-name.unnamed {
    color: var(--ink2);
    font-weight: 500;
  }
  .aside-view-name .pen {
    opacity: 0;
    margin-left: 6px;
    color: var(--dim);
    vertical-align: -1px;
    transition: opacity 120ms;
  }
  .aside-view-name:hover {
    background: var(--well);
  }
  .aside-view-name:hover .pen,
  .aside-view-name:focus-visible .pen {
    opacity: 1;
  }
  @media (prefers-reduced-motion: reduce) {
    .aside-view-name .pen {
      transition: none;
    }
  }
  .aside-view-close {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  /* Item 673 round 2, C1 Twin (his pick): on Filament the strip above is
     a card — the composer's own box (Composer.svelte's `.card`: the raised
     fill, the control edge, 8 px corners, one dark shadow, the lit level's
     brackets), on the aside's ground. The rules above stay Classic's
     (round 1's Kicker strip, kept as built). */
  .aside-head.twin {
    background: transparent;
    box-shadow: none;
    border-bottom: none;
    /* ~~12 px under the card: room for the brackets (7 px outside it).
       `padding: 18px 20px 12px`~~ — item 685: the band in the layout is
       the folded strip's (8 px over and under it, room for the brackets);
       the full card lies over the thread's head from 18 px down, 12 px
       above the thread's room's end (`.aside-head-room`). */
    padding: 0;
    position: relative;
    z-index: 3;
    height: calc(var(--strip-h) + 18px);
  }
  /* What the card covers: the aside's ground, so the thread scrolling
     under the card's margins never shows through. Clear of the accent edge
     (left) and of the scrollbar (right). */
  .aside-head.twin::after {
    content: "";
    position: absolute;
    z-index: -1;
    top: 0;
    left: 3px;
    right: 12px;
    height: calc(var(--head-full) + 32px);
    background: var(--aside-tint);
    pointer-events: none;
    transition: height 240ms cubic-bezier(0.2, 0.7, 0.2, 1);
  }
  .aside-head.twin.folded::after {
    height: 100%;
  }
  .twin .aside-head-in {
    position: absolute;
    top: 18px;
    left: 20px;
    right: 20px;
    margin: 0 auto;
    gap: 0;
    background: var(--raised);
    border: 1px solid var(--line2);
    border-radius: var(--r2);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
    transition:
      top 240ms cubic-bezier(0.2, 0.7, 0.2, 1),
      height 240ms cubic-bezier(0.2, 0.7, 0.2, 1);
  }
  .twin.folded .aside-head-in {
    top: 8px;
  }
  .aside-head-clip {
    position: relative;
    height: 100%;
    overflow: hidden;
    border-radius: inherit;
  }
  /* The full card's content (673's padding, 13/14/12). */
  .aside-head-full {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 13px 14px 12px;
    transition: opacity 160ms ease 80ms;
  }
  .twin.folded .aside-head-full {
    opacity: 0;
    transition-delay: 0ms;
  }
  /* Item 685: the one line, over the card's top; it fades in as the card
     closes on it, and out before the card opens again. */
  .aside-head-strip {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: var(--strip-h);
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 6px 0 14px;
    opacity: 0;
    transition: opacity 140ms ease;
  }
  .twin.folded .aside-head-strip {
    opacity: 1;
    transition-delay: 90ms;
  }
  .aside-strip-mark {
    flex: none;
    width: 6px;
    height: 6px;
    margin-right: 2px;
    transform: rotate(45deg);
    background: var(--accent);
    box-shadow: var(--glow-accent, none);
  }
  .aside-strip-title {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-size: 14px;
    font-weight: 600;
    color: var(--ink);
  }
  .aside-strip-title.unnamed {
    color: var(--ink2);
    font-weight: 500;
  }
  .aside-head-strip .spacer {
    flex: 1 1 0;
    min-width: 4px;
  }
  .aside-head-strip > :global(.ns-btn) {
    flex-shrink: 0;
  }
  /* Fold, compact: the full card's button (below) a size down. */
  .aside-head-strip :global(.ns-btn.aside-fold) {
    min-height: 26px;
    padding: 0 9px;
    gap: 5px;
    font-size: 12px;
    background: var(--well);
    border-color: var(--line2);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
    color: var(--ink);
  }
  .aside-head-strip :global(.ns-btn.aside-fold:hover:not(:disabled)) {
    background: var(--well2);
    border-color: var(--dim);
  }
  /* The room the full card takes over the thread's head: the card's extra
     height over the strip's band (full band = card + 32 px; the strip's =
     strip + 18 px), less the column's gap after it — so the thread starts
     where it did under 673's card, and a fold moves none of it. */
  .aside-head-room {
    flex: none;
    height: max(0px, calc(var(--head-full) - var(--strip-h) + 14px));
    margin-bottom: -26px;
  }
  /* A place put back swaps at once; so does all of it under Reduce motion. */
  .aside-head.instant::after,
  .aside-head.instant .aside-head-in,
  .aside-head.instant .aside-head-full,
  .aside-head.instant .aside-head-strip {
    transition: none;
  }
  @media (prefers-reduced-motion: reduce) {
    .aside-head.twin::after,
    .twin .aside-head-in,
    .aside-head-full,
    .aside-head-strip {
      transition: none;
    }
  }
  /* The composer card's brackets, verbatim (Composer.svelte ~4657):
     transparent in Calm (`--bracket`). */
  .twin .aside-head-in::before {
    content: "";
    position: absolute;
    inset: -7px;
    pointer-events: none;
    --tk: var(--bracket, transparent);
    background:
      linear-gradient(var(--tk), var(--tk)) 0 0 / 12px 1.5px no-repeat,
      linear-gradient(var(--tk), var(--tk)) 0 0 / 1.5px 12px no-repeat,
      linear-gradient(var(--tk), var(--tk)) 100% 0 / 12px 1.5px no-repeat,
      linear-gradient(var(--tk), var(--tk)) 100% 0 / 1.5px 12px no-repeat,
      linear-gradient(var(--tk), var(--tk)) 0 100% / 12px 1.5px no-repeat,
      linear-gradient(var(--tk), var(--tk)) 0 100% / 1.5px 12px no-repeat,
      linear-gradient(var(--tk), var(--tk)) 100% 100% / 12px 1.5px no-repeat,
      linear-gradient(var(--tk), var(--tk)) 100% 100% / 1.5px 12px no-repeat;
  }
  .twin .aside-head-row {
    min-height: 0;
  }
  /* The group heading's rule (app.css `.ns-cap::after`), running right. */
  .twin .aside-head-row > .aside-rule {
    flex: 1 1 24px;
    min-width: 12px;
    height: 1px;
    background: var(--line2);
  }
  .twin .aside-view-name {
    font-size: 17px;
  }
  /* The app's reply quote (app.css `.markdown blockquote`), two lines. */
  .aside-head-quote {
    margin: 0;
    padding: 0.1em 0 0.1em 0.9em;
    border-left: 3px solid var(--accent);
    color: var(--dim);
    font-size: 13px;
    line-height: 1.5;
    cursor: pointer;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
  }
  .aside-head-quote:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: 2px;
  }
  .aside-head-quote.open {
    display: block;
    -webkit-line-clamp: unset;
    line-clamp: none;
    max-height: 40vh;
    overflow-y: auto;
  }
  .aside-head-quote :global(p) {
    margin: 0;
    display: inline;
  }
  .aside-head-quote.open :global(p) {
    display: block;
  }
  .aside-head-quote.open :global(p + p) {
    margin-top: 0.5em;
  }
  /* The composer's row (Composer.svelte `.row`). */
  .aside-head-foot {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 8px;
    padding-top: 2px;
  }
  .aside-head-foot .spacer {
    flex: 1 1 0;
    min-width: 4px;
  }
  .aside-head-foot > :global(*) {
    flex-shrink: 0;
  }
  /* Fold: a composer row button (Composer.svelte ~4680), the coil lit by
     FilamentMark's own `.fil-ghost:hover` rule. */
  .aside-head-foot :global(.ns-btn.aside-fold) {
    min-height: 28px;
    padding: 0 11px;
    gap: 6px;
    font-size: 12.5px;
    background: var(--well);
    border-color: var(--line2);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
    color: var(--ink);
  }
  .aside-head-foot :global(.ns-btn.aside-fold:hover:not(:disabled)) {
    background: var(--well2);
    border-color: var(--dim);
  }
  /* Item 674: the shared transcript's frame, as App's `.content`. */
  .aside-view-body {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  /* Item 704: the lost thread's line above the box. */
  .aside-view-lost {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    margin: 0 0 8px;
    color: var(--dim);
    font-size: 12.5px;
  }
  .aside-view-hint {
    margin: 0;
    color: var(--dim);
    font-size: 13px;
  }
  .aside-view-quote {
    margin: 0;
    padding: 6px 10px;
    border-left: 3px solid var(--line2);
    color: var(--ink2);
    font-size: 13px;
  }
  /* The passage is rendered like the reply it came from (item 451): maths
     and formatting, not its raw source. */
  .aside-view-quote :global(p) {
    margin: 0;
  }
  /* Item 1142: the passage he highlighted, at the aside's head and over its thread, in Jarvis wears his sent quote's look (UserBubble's `.user-quote`): the lock-on bracket
     on the accent wash, drawn by backgrounds and a shadow only (fixed to the box, so a scrolling quote's ticks stay
     put; no text added). */
  :global(:where(:root:not([data-layout="classic"]))) .aside-head-quote,
  :global(:where(:root:not([data-layout="classic"]))) .aside-view-quote {
    border-left: 0;
    border-radius: 0 var(--r1) var(--r1) 0;
    background:
      linear-gradient(var(--accent), var(--accent)) top left / 7px 1.5px no-repeat,
      linear-gradient(var(--accent), var(--accent)) bottom left / 7px 1.5px no-repeat,
      linear-gradient(90deg, color-mix(in srgb, var(--accent) 10%, transparent), color-mix(in srgb, var(--accent) 2%, transparent) 75%);
    box-shadow: inset 2px 0 0 var(--accent);
    color: var(--ink2);
  }
  /* ~~`.aside-view-q` / `-a` / `-wait`~~ — `AsideThread.svelte` since
     backlog 283 (Classic only since item 674); the box is the chat's composer. */
  /* Item 763 H5: Home's Start cards in an aside — at most a third of the card, scrolling inside. */
  .aside-start-cards {
    flex: 0 1 auto;
    min-height: 0;
    max-height: 34vh;
    overflow-y: auto;
    padding: 0 10px;
  }
</style>
