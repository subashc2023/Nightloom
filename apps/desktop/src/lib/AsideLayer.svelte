<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import { app, asideInTab, unfoldAside } from "./state.svelte";
  import type { Aside } from "./state.svelte";
  import { blankDraft } from "./state/asides.svelte";
  import AsideCard from "./AsideCard.svelte";
  import AsidesList from "./AsidesList.svelte";
  import { cardWaits } from "./transcriptWindow.svelte";
  import { recoverBranch, turnsAfter } from "./asideBranch";
  import { scheduleAsideSave } from "./asides.svelte";
  import { liveCompaction } from "./autoCompact";
  import { viewOf } from "./fullHistory.svelte";
  import {
    CARD_GAP,
    PREFERRED_CARD_HEIGHT,
    markRange,
    placeCard,
    rangeFromOffsets,
    spreadCards,
    type AsideAnchor,
    type CardBox,
    type Placement,
    type Rect,
  } from "./asideCard";

  /**
   * The open chat's aside cards, several at once (nightshift backlog 176,
   * 2026-09-23 — his "multiple asides at once"). What `Transcript.svelte`
   * did for its one card (backlog 141), done per card: each thread's
   * passage is found again from its anchor and marked, and its card is
   * placed under (or over) it with `placeCard`; then `spreadCards` pushes
   * a card that would cover another down below it (blocker 318). A card
   * with no passage — a composer aside, or a passage that cannot be found
   * again (blocker 225) — sits above the composer; several of those stack
   * there, the newest nearest the composer, each `sticky` at the height
   * of the ones under it.
   *
   * Drawn as the transcript's scrolled column's last child, as the one
   * card was; the column (`inner`, `position: relative`) is the frame the
   * placements are in. A card showing in a tab or the side panel is not
   * drawn here, but the panel's passage stays marked — the panel is
   * about it. Re-measured after every render that can move the text
   * (`version`, the log) and on any size change of the column, the
   * viewport or a card.
   */
  let {
    viewport,
    inner,
    proseBlocks,
    version = 0,
    drawn = () => true,
    reveal = async () => {},
  }: {
    viewport: HTMLElement | null;
    inner: HTMLElement | null;
    /** The prose blocks of a turn, in document order — the transcript's. */
    proseBlocks: (turn: number) => Element[];
    /** Anything whose change can move the text (the items' count). */
    version?: unknown;
    /** Item 484: whether a turn is drawn (the transcript's render window,
     *  item 482). A passage on a turn not drawn yet is not lost, only not
     *  there: its card waits for the turn rather than piling above the
     *  composer with every other old one. */
    drawn?: (turn: number) => boolean;
    /** Draws the transcript down to a turn (a list row's card on one). */
    reveal?: (turn: number) => Promise<void>;
  } = $props();

  const session = $derived(app.activeSessionId);
  /** Item 484: a thread about a passage on a turn the transcript has not
   *  drawn — its card is drawn when the turn is. ~~One he moved is fixed to
   *  the window, not to the passage, and stays.~~ (struck 2026-11-16, item
   *  734: a moved card is kept from its passage and waits with it.) */
  // Item 1359: a composer thread waits for its branch turn as a passage's waits for its passage.
  const waitsForTurn = (a: Aside) => {
    if (cardWaits(a, drawn)) return true;
    const b = branchAt(a);
    return b !== null && !drawn(b) && !underFloor(b);
  };
  /** Item 1359: the turn a composer thread branched at, when a turn of the chat came after it — else its home above
   *  the composer is that same place, and it stays there. Null for a passage thread (its anchor places it). */
  function branchAt(a: Aside): number | null {
    if (a.anchor || a.quote) return null;
    const b = a.branch ?? null;
    return b !== null && turnsAfter(app.events, b) ? b : null;
  }
  /** Item 1359: Model's view does not draw the turns the live compaction replaced; a thread branched among them is
   *  drawn by the summary — over the first turn drawn. */
  function underFloor(b: number): boolean {
    if (viewOf(session) !== "model") return false;
    const live = liveCompaction(app.events)?.index;
    return live != null && b <= live;
  }
  /** Item 1359: where a branched card hangs — the foot of its branch turn's element (the chat's own, not a card's),
   *  or, under Model's view's floor, just above the first turn drawn. Null while neither is in the DOM. */
  function branchRect(b: number): Rect | null {
    const host = inner;
    if (!host) return null;
    const own = (sel: string) => [...host.querySelectorAll<HTMLElement>(sel)].filter((el) => !el.closest(".aside-card"));
    if (drawn(b)) {
      const el = own(`[data-turn="${b}"]`).pop();
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return { top: r.bottom, bottom: r.bottom, left: r.left, right: r.right };
    }
    if (!underFloor(b)) return null;
    const first = own("[data-turn]")[0];
    if (!first) return null;
    const r = first.getBoundingClientRect();
    const y = r.top - 2 * CARD_GAP;
    return { top: y, bottom: y, left: r.left, right: r.right };
  }
  // Item 1359: a composer thread from before 1359 gets its branch back from its own data (`recoverBranch`) once the
  // open chat's log is the one on screen, and keeps it (written with the thread). A card he had dragged kept column
  // px from the content's top, which the render window and every new turn shift: it goes home to its branch.
  $effect(() => {
    const events = app.events;
    const chat = session;
    const first = events[0];
    if (chat === null || first?.event !== "session_created" || first.id !== chat) return;
    let changed = false;
    for (const a of app.asides) {
      if (a.anchor || a.quote || a.draft) continue;
      let b = a.branch ?? null;
      if (b === null) {
        b = untrack(() => recoverBranch(a, events));
        if (b === null) continue;
        a.branch = b;
        changed = true;
      }
      if (a.moved?.from === "column" && turnsAfter(events, b)) {
        a.moved = null;
        changed = true;
      }
    }
    if (changed) untrack(() => scheduleAsideSave());
  });
  /** The cards drawn here: every open thread not in a tab or the panel,
   *  and not waiting for its turn to be drawn. */
  // Item 704: an empty aside made for a tab whose thread was gone holds
  // nothing of his — no card for it once that tab closes.
  const shown = $derived(app.asides.filter((a) => !asideInTab(session, a.id) && !waitsForTurn(a) && !blankDraft(a)));
  /** The thread the side panel shows beside this chat, if any. */
  const besideId = $derived.by(() => {
    if (session === null || app.asidePanel !== session) return null;
    return app.asidePanelThread ?? app.asides[app.asides.length - 1]?.id ?? null;
  });
  /** The newest open card claims a stray Escape (one Escape, one card). */
  // Item 735: nor a minimized one — a stray Escape never closes a line.
  const frontId = $derived([...shown].reverse().find((a) => !a.folded && !a.minimized)?.id ?? null);

  let cards = $state<Record<number, AsideCard | null>>({});
  let placements = $state<Record<number, Placement | null>>({});
  /** Item 734: each card's passage top in the column's px (null: not
   *  found), and the column's width — what a moved card is drawn from. */
  let passageTops = $state<Record<number, number | null>>({});
  let frameWidth = $state(0);
  // ~~Each composer card's `bottom` in the stack above the composer.~~
  // (struck 2026-11-27, item 1035: composer cards sit in the column's flow
  // and scroll with the text; nothing is stuck, so no `bottom` is kept.)
  /** Item 1008: the transcript viewport's height — a composer card's room. */
  let footRoom = $state(0);
  const footIds = $derived(shown.filter((a) => !placements[a.id]).map((a) => a.id));

  interface Mark {
    range: Range;
    key: string;
    undo: () => void;
  }
  const marks = new Map<number, Mark>();

  const keyOf = (a: AsideAnchor) => `${a.turn}:${a.block}:${a.start}:${a.end}`;

  function unmark(id: number): void {
    marks.get(id)?.undo();
    marks.delete(id);
  }
  function unmarkAll(): void {
    for (const id of [...marks.keys()]) unmark(id);
  }

  /** The thread's passage, marked; null when it cannot be found again. */
  function markOf(a: Aside): Mark | null {
    const anchor = a.anchor;
    if (!anchor) return null;
    const key = keyOf(anchor);
    const had = marks.get(a.id);
    // Redone only when the range is not the one marked — a re-render
    // replaced the text (a removed text node collapses the range onto the
    // parent that stayed, so `collapsed` is the tell), or the anchor moved.
    if (had && had.key === key && !had.range.collapsed && had.range.startContainer.isConnected) return had;
    unmark(a.id);
    const prose = proseBlocks(anchor.turn)[anchor.block] ?? null;
    const range = prose ? rangeFromOffsets(prose, anchor.start, anchor.end) : null;
    if (!range) return null;
    const m = { range, key, undo: markRange(range) };
    marks.set(a.id, m);
    return m;
  }

  /** Measure and place every card; called after the DOM is current. */
  async function place(): Promise<void> {
    await tick();
    const vp = viewport;
    const host = inner;
    if (!vp || !host) {
      unmarkAll();
      placements = {};
      return;
    }
    const shownIds = new Set(shown.map((a) => a.id));
    const wanted = new Set<number>();
    const next: Record<number, Placement | null> = {};
    const tops734: Record<number, number | null> = {};
    for (const a of shown) {
      next[a.id] = null;
      tops734[a.id] = null;
    }
    const boxes: CardBox[] = [];
    const spread: number[] = [];
    const hostRect = host.getBoundingClientRect();
    // The composer's cards take the viewport's foot: a floating card is
    // given the room above them, so it scrolls inside rather than running
    // under the stack (measured from the last pass; a card whose place is
    // not known yet counts as none).
    let footHeight = 0;
    for (const a of shown) {
      if (placements[a.id] || !(a.id in placements)) continue;
      footHeight += (cards[a.id]?.element()?.offsetHeight ?? 0) + CARD_GAP;
    }
    const whole = vp.getBoundingClientRect();
    const vpRect = { top: whole.top, left: whole.left, right: whole.right, bottom: whole.bottom - footHeight };
    for (const a of app.asides) {
      const onCard = shownIds.has(a.id);
      if (!onCard && a.id !== besideId) continue;
      // Item 1359: a composer card under the turn it branched at, placed as a passage's card is under its passage.
      const b = onCard ? branchAt(a) : null;
      if (b !== null) {
        const r = branchRect(b);
        if (!r) continue;
        const height = cards[a.id]?.element()?.offsetHeight ?? PREFERRED_CARD_HEIGHT;
        tops734[a.id] = r.top - hostRect.top;
        const p = placeCard(r, hostRect, vpRect, height, "below");
        next[a.id] = p;
        if (!a.moved) {
          boxes.push({ top: p.top, left: p.left, width: p.width, height });
          spread.push(a.id);
        }
        continue;
      }
      const m = markOf(a);
      if (!m || !a.anchor) continue;
      wanted.add(a.id);
      if (!onCard) continue; // marked for the panel; no card here
      const height = cards[a.id]?.element()?.offsetHeight ?? PREFERRED_CARD_HEIGHT;
      const sel = m.range.getBoundingClientRect();
      tops734[a.id] = sel.top - hostRect.top;
      const p = placeCard(sel, hostRect, vpRect, height, a.anchor.side);
      next[a.id] = p;
      // A card he moved stays exactly where he put it (backlog 156) — in
      // the column, beside its passage (item 734).
      if (!a.moved) {
        boxes.push({ top: p.top, left: p.left, width: p.width, height });
        spread.push(a.id);
      }
    }
    for (const id of [...marks.keys()]) if (!wanted.has(id)) unmark(id);
    const tops = spreadCards(boxes);
    spread.forEach((id, i) => {
      const p = next[id];
      if (p) next[id] = { ...p, top: tops[i]! };
    });
    placements = next;
    passageTops = tops734;
    frameWidth = hostRect.width;
    // ~~The composer cards: the newest nearest the composer, each one's
    // `bottom` the heights of those under it.~~ (struck 2026-11-27, item
    // 1035: they are in the column's flow, one under another.)
    await tick();
    footRoom = vp.clientHeight;
    // A draft just opened: its box takes the caret once it is placed.
    const f = app.asideFocus;
    if (f !== null && cards[f]) {
      cards[f]?.focusBox();
      app.asideFocus = null;
    }
  }

  // What can move a passage or change a card: the threads (their
  // presence, anchors, drafts, folds, moves), a tab or the panel taking
  // one, and the log (the re-sync at a turn's end replaces every reply's
  // DOM).
  $effect(() => {
    for (const a of app.asides) {
      void a.anchor;
      void a.branch;
      void a.draft;
      void a.folded;
      void a.moved;
      void a.minimized;
    }
    void shown;
    void besideId;
    void app.events;
    void version;
    void app.asideFocus;
    untrack(() => void place());
  });
  // A card that grows (an answer streaming in), a column that changes
  // shape or a viewport that does re-measures.
  $effect(() => {
    const host = inner;
    const vp = viewport;
    if (!host || !vp || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => untrack(() => void place()));
    ro.observe(host);
    ro.observe(vp);
    for (const a of shown) {
      const el = cards[a.id]?.element();
      if (el) ro.observe(el);
    }
    return () => ro.disconnect();
  });
  onDestroy(unmarkAll);

  /**
   * A row of the asides list clicked (item 229): the card, unfolded if it
   * was folded, placed, scrolled into the middle of the viewport and its
   * outline flashed once so the eye finds it. A card he moved stays where
   * he put it; the scroll then only shows its passage's neighbourhood.
   */
  async function bring(id: number): Promise<void> {
    const a = app.asides.find((x) => x.id === id);
    if (!a || asideInTab(session, id)) return;
    if (a.folded) unfoldAside(a);
    // Its turn above the drawn window (item 484): drawn first, so the card
    // has its passage to sit under.
    if (waitsForTurn(a)) await reveal(a.anchor?.turn ?? a.branch!);
    await place();
    const el = cards[id]?.element();
    if (!el) return;
    el.scrollIntoView({ block: "center", behavior: "smooth" });
    el.animate?.(
      [
        { outline: "2px solid var(--accent)", outlineOffset: "3px" },
        { outline: "2px solid transparent", outlineOffset: "3px" },
      ],
      { duration: 1400, easing: "ease-out" },
    );
  }
</script>

<AsidesList {viewport} onbring={(id) => void bring(id)} />

{#each shown as a (a.id)}
  <AsideCard
    bind:this={cards[a.id]}
    aside={a}
    placement={placements[a.id] ?? null}
    front={a.id === frontId}
    footCount={footIds.length}
    {footRoom}
    frame={inner}
    {viewport}
    passageTop={passageTops[a.id] ?? null}
    {frameWidth}
  />
{/each}
