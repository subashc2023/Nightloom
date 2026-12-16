<script lang="ts">
  import { isOtherCli, offReason } from "./engineCaps";
  import type { Snippet } from "svelte";
  import { tip } from "./tip";
  import Icon from "./Icon.svelte";
  import {
    addToast,
    app,
    asideAsking,
    asideWaiting,
    askAside,
    draftAside,
    followUpAside,
    restoreAsideTurns,
    rewindAside,
    stopAside,
    type Aside,
  } from "./state.svelte";
  import type { Attachment } from "./types";
  import type { AsideQuote } from "./asideQuote";
  import { scheduleAsideSave } from "./asides.svelte";
  // Item 1056 (blocker 2392): Fork helpers from here, on an aside.
  import { asideHost, asideVersions, draftAsideIn, forgetAsideSession, forkAsideAt, keepAsideVersion, showAsideVersion } from "./state/asides.svelte";
  import { asideResumeClick, asideResumeOf, continueAsideAfterLimit } from "./state/resumes.svelte";
  import { asideDraftKey } from "./asides";
  import { asidePillOffer } from "./asidePill";
  import { ASIDE_HELD_NOTE, asideWait, quietLabel } from "./asideWait";
  import { commandLine, commandTip, commandWait } from "./commandWait";
  import BackgroundWait from "./BackgroundWait.svelte";
  import { rewindAsideWithUndo } from "./asideRewind.svelte";
  import { RESUME_MARGIN_MS, pauseLabel, resetLabel, resumeDelayMs } from "./limit";
  import { asideAskRewound, asideEvents, asideLive } from "./asideTranscript";
  import type { LimitCard, TranscriptSource, TurnAskSource } from "./transcriptSource.svelte";
  // Item 1054: the thread's turn-end question, as the chat's card with its X.
  import { pendingAsk } from "./askTag";
  import { asideAskKey } from "./askDismiss";
  import Transcript from "./Transcript.svelte";
  // Item 856: Classic draws an aside through its own transcript too, now
  // that both looks share one logic (supersedes blocker 1989's default).
  import TranscriptClassic from "./TranscriptClassic.svelte";
  import { classic } from "./layout.svelte";
  import AsideFoldPanel from "./AsideFoldPanel.svelte";
  import { noteWaiting } from "./asideNotes.svelte";
  // Item 919: the chat's approval card, in the aside, for the aside alone.
  import { asideApprovals, startAsideAsks } from "./asideAsk.svelte";
  // Item 1192b: the live answer's model line, as the chat's (the model this aside asks: its own pick, else the chat's).
  import { modelIdFor } from "./changeCost";
  import { modelSeen } from "./modelSeen.svelte";
  // Item 1192b: the chat's asides pill in an aside's tab — a row opens that thread's tab.
  import { openAsideTab, showBranch } from "./asideSidebar.svelte";
  import { seedToolImages } from "./toolImages.svelte";
  import { startingNote } from "./startingNote";
  import { machine, watchLoad } from "./machineLoad.svelte";
  import { asideCompactOf, loadAsideCompact, undoAsideCompact } from "./asideCompactView.svelte";

  /**
   * An aside's thread, drawn by the chat's own transcript (item 674,
   * 2026-11-12; his "why we aren't jus using a common shared code base …
   * for asides and main"). `AsideThread.svelte` drew an aside's exchanges
   * itself, so every feature of the chat's transcript had to be ported;
   * this hands the thread to `Transcript.svelte` as a `TranscriptSource`
   * (`asideTranscript.ts` projects the exchanges into the chat's events)
   * and adds only what is the aside's own:
   *
   * - its actions behind the shared controls — Rewind (the exchanges leave,
   *   the question goes back into the aside's box), Edit → *Ask again* in
   *   place, Redo/Retry on the last answer — each with Undo on its notice;
   * - the notes under an exchange ("stopped here", its error);
   * - the wait's words (one aside at a time, queued behind the chat's
   *   turn) and the stalled notice with Ask again and Stop;
   * - *Fold into thread*'s panel at the column's end, and whatever its
   *   frame puts at the head (`lead`: the quoted passage).
   *
   * `frame` is `full` in a tab (the chat's ground, rail and ⌄) and
   * `compact` in the card and the side panel. The tab, the card and the
   * panel differ in their frames, never in the turns. Classic keeps
   * `AsideThread` (blocker 1989).
   */
  let {
    aside: asideIn,
    open,
    owner,
    frame,
    scrollKey,
    lead,
  }: {
    aside: Aside | null;
    /** The thread's chat is the open one: it takes follow-ups. */
    open: boolean;
    /** The chat the thread belongs to, which need not be the open one. */
    owner: string | null;
    frame: "full" | "compact";
    /** Where the reading place is kept (`asideScrollKey` / `asideCardScrollKey`). */
    scrollKey: string;
    lead?: Snippet;
  } = $props();

  // Item 1279b: every read below is of the last thread this view was given — a parent's store may read null for a
  // tick (its `{#if aside}` not yet torn down), and a stale read of `null.model` blanked the running aside tab.
  // The view is only ever mounted with a thread, so this is never null.
  let lastAside: Aside | null = null;
  const aside = $derived.by((): Aside => {
    if (asideIn) lastAside = asideIn;
    return (asideIn ?? lastAside) as Aside;
  });

  const asking = $derived(asideAsking(aside));
  const waiting = $derived(asideWaiting(aside));
  // Item 1121: an aside runs on a Claude chat and a ChatGPT chat (`engineCaps`' `asides`); the name is
  // kept for the sites below. Fork helpers (subagents) stay Claude's (`helpersOn`).
  // Item 1274: the thread's own chat's engine, whatever chat is open.
  const hostEngine = $derived(asideHost(aside, owner).engine);
  const onClaudeCode = $derived(offReason(hostEngine, "asides") === null);
  const pill = $derived(asidePillOffer({ draft: aside.draft, onClaudeCode, owner }));
  const helpersOn = $derived(hostEngine === "claude-code");
  // The asking exchange's events read only its question, so a streamed
  // delta rebuilds the live turn alone, never the thread's items.
  // Item 775: an answer that changed files says whether the main chat has heard.
  // Item 1272: a stopped exchange that never learned its model is drawn under the one this aside asks.
  // Item 1297 (#7): the thread's own compaction (a pinned aside compacts since 1265g) — its divider, Summary and Undo,
  // as the chat draws its own; re-read when the thread is drawn and each time an exchange starts or ends.
  const compactView = $derived(asideCompactOf(owner, aside.uid));
  $effect(() => {
    void aside.turns.length;
    void asking;
    // Only a pinned thread (its own saved session) compacts (`asideCompacts`).
    if (aside.cli?.session) void loadAsideCompact(owner, aside.uid);
  });
  const ev = $derived(asideEvents(aside, noteWaiting, modelIdFor(aside.model || app.draft.agentModel, modelSeen.byAlias) ?? null, compactView));
  const live = $derived(asideLive(aside));

  // The clock the queued / stalled words read (item 404), ticking only
  // while an exchange runs.
  let now = $state(Date.now());
  $effect(() => {
    if (!asking) return;
    now = Date.now();
    const id = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(id);
  });
  const wait = $derived(asking ? asideWait(asking, now) : null);
  // Item 1218: a quiet exchange that is waiting on a command (a call still
  // running, or a background Bash) is not stuck — the line names the command.
  const cmd = $derived(asking && wait?.kind === "stalled" ? commandWait(asking.segments ?? [], now) : null);
  // Item 1285: a background step the exchange waits on (quiet 3 s, as the chat's rule) is the lit-edge card (Jarvis;
  // Classic keeps 1218's line), shown
  // once, here, from then on — the answer's trace hides its own (`.of-aside .bw.chat`).
  const bgCmd = $derived.by(() => {
    if (classic() || !asking || (wait?.kind !== "running" && wait?.kind !== "stalled") || wait.quietMs < 3000) return null;
    const w = commandWait(asking.segments ?? [], now);
    return w?.background ? w : null;
  });
  // Item 1265: a pinned (Claude Code) aside waits on neither the chat's turn nor another aside — those two lines stay
  // for the engines that still queue (ChatGPT, Gemini); a pinned one is only ever held before the chat's first reply.
  // Item 1283: an exchange that has heard nothing yet says what it waits on (the Claude Code process, a busy Mac).
  const startsQuiet = $derived(
    !!asking && onClaudeCode && (wait?.kind === "running" || wait?.kind === "stalled") && !asking.heardAt && (asking.segments?.length ?? 0) === 0,
  );
  $effect(() => {
    if (startsQuiet) return watchLoad();
  });
  const waitNote = $derived(
    waiting
      ? "waiting — one aside answers at a time"
      : wait?.kind === "held"
        ? ASIDE_HELD_NOTE
        : wait?.kind === "queued" && !asking?.pinned
          ? "waiting for the chat's turn to end — the aside runs after it"
          : startsQuiet
            ? startingNote({ since: asking?.startedAt ?? null, now, started: null, load: machine.load })
            : null,
  );

  /** Rewind: exchange `i` and the later ones leave; its question goes back
   *  into the aside's box. Undo on the notice. */
  function rewind(index: number): boolean {
    const i = ev.turnOf[index];
    if (i === undefined) {
      // Items 1213 + 1214: never a silent no-op.
      addToast("Not rewound — that exchange is no longer in this aside.");
      return false;
    }
    // Item 966: the one path, shared with `/rewind` in the aside's box.
    return rewindAsideWithUndo(aside, i);
  }

  /** Item 1056: exchange `index` alone leaves the thread — later questions no longer carry it — with Undo; the only
   *  exchange left is a rewind (the thread is a question box again). */
  function removeExchange(index: number): boolean {
    const i = ev.turnOf[index];
    if (i === undefined || asking) return false;
    if (aside.turns.length === 1) return rewindAsideWithUndo(aside, 0);
    const newest = i === aside.turns.length - 1;
    const [gone] = aside.turns.splice(i, 1);
    if (!gone) return false;
    // Item 1265: its saved session still holds the removed exchange — let go; the next question re-forks and carries
    // the rest as text once.
    forgetAsideSession(aside, [gone]);
    // Item 1205: the newest exchange removed — the question the one before ended on is not asked again as live.
    if (newest) aside.rewoundAt = aside.turns.length;
    // Item 1056: the fork point follows its exchange; removed itself, it falls to the one before (none: the newest).
    if (aside.forkAt != null && i <= aside.forkAt) aside.forkAt = aside.forkAt - 1 >= 0 ? aside.forkAt - 1 : null;
    scheduleAsideSave();
    addToast("Exchange removed from the aside — later questions no longer carry it.", {
      label: "Undo",
      run: () => {
        if (asideAsking(aside) || aside.turns.includes(gone)) return;
        aside.turns.splice(Math.min(i, aside.turns.length), 0, gone);
        scheduleAsideSave();
      },
    });
    return true;
  }

  /** Exchange `at` and the later ones replaced by `words` with `chips`. */
  async function askInPlace(at: number, words: string, how: string, chips: Attachment[]): Promise<boolean> {
    const t = aside.turns[at];
    if (!t || asideAsking(aside)) return false;
    if (!words && chips.length === 0) return false;
    const gone = rewindAside(aside, at, false);
    if (gone.length === 0) return false;
    const n = gone.length;
    const what = how ? `Asked again ${how}` : "Asked again";
    addToast(n === 1 ? what : `${what} — ${n} exchanges replaced`, {
      label: "Undo",
      run: () => {
        // The new exchange out (stopped if it still runs), the old ones back.
        stopAside(aside);
        aside.turns.splice(at);
        if (!restoreAsideTurns(aside, at, gone)) addToast("Not undone — the aside has moved on since");
        scheduleAsideSave();
      },
    });
    // Not awaited to its end by the caller's editor: the ask is under way.
    // Item 1192c: what it replaced stays a version (‹ n/N ›), as an edited message's does in the chat — once the new
    // exchange is in place (item 1274: after its chat's log is read when that chat is not the open one).
    const onPlaced = () => keepAsideVersion(aside, at, gone);
    const asked = aside.draft ? askAside(words, aside.quote, aside, { attachments: chips, onPlaced }) : followUpAside(words, aside, { attachments: chips, onPlaced });
    void asked.then(() => scheduleAsideSave());
    return true;
  }
  /** Item 859: an option clicked on a question box in this aside goes as its follow-up, as typed would. */
  async function answerPick(text: string, chips: Attachment[] = []): Promise<boolean> {
    const words = text.trim();
    if (!words || aside.draft) return false;
    // Item 1274: ~~the chat had to be open to answer~~ — an aside answers from its own chat, whatever is open.
    if (!onClaudeCode) {
      addToast("An aside is answered by Claude Code — connect it to answer");
      return false;
    }
    if (asking) {
      addToast("This aside is still answering — send your pick when it is done");
      return false;
    }
    await followUpAside(words, aside, { attachments: chips });
    scheduleAsideSave();
    return true;
  }

  // Item 1054: the question the thread's last answer ended on, drawn as the chat's own card (TurnAskHost) with
  // its X — while nothing runs in the aside and he has not written after it, as the chat's card is drawn.
  const askKey = $derived(asideAskKey(owner, aside));
  const turnAsk = $derived<TurnAskSource>({
    key: askKey,
    pending: asking || aside.draft || asideAskRewound(aside) ? null : pendingAsk(ev.events),
    // Item 1205: rewound since its question — the reply's box keeps it as the closed card.
    rewound: !asking && !aside.draft && asideAskRewound(aside),
    send: (answer, files) => answerPick(answer, files),
    note: "Your answer is sent as this aside's next question.",
    box: asideDraftKey(aside),
  });
  const chipsOfTurn = (at: number): Attachment[] =>
    (aside.turns[at]?.attachments ?? []).filter((c) => c.data).map((c) => ({ ...c }));

  /** The edit box's *Ask again*: the edited words and chips in place. */
  async function askEdited(index: number, text: string, chips: Attachment[]): Promise<boolean> {
    const i = ev.turnOf[index];
    if (i === undefined || !onClaudeCode || asking) return false;
    return askInPlace(i, text, "with your edit", chips.filter((c) => c.data).map((c) => ({ ...c })));
  }
  /** The same question asked again (the chat's Redo / Retry; a stalled
   *  exchange's Ask again, item 404, stops it first). */
  async function askAgain(i: number): Promise<void> {
    const t = aside.turns[i];
    if (!t || !onClaudeCode) return;
    stopAside(aside);
    await askInPlace(i, t.question, "", chipsOfTurn(i));
  }

  /** Item 1290: the limit card's Continue — the pause's continue message into this thread's own session at its newest
   *  point (`continueAsideAfterLimit`), never the last exchange asked again (that rewound it, let its session go and
   *  re-sent his last typed question from where the thread branched). */
  function continueLimit(): void {
    const t = stoppedBy;
    if (!t?.limit || !onClaudeCode) return;
    void continueAsideAfterLimit(aside, t.limit).then(() => scheduleAsideSave());
  }

  /**
   * The usage limit stopped the last answer (item 674's follow-up): the
   * chat's limit card, with ~~Ask again~~ Continue (item 1290) — at once once the window has reset,
   * else at the reset (kept on the exchange, so it goes when this aside is
   * on screen then or next; Cancel takes it back).
   */
  const stoppedBy = $derived.by(() => {
    const t = aside.turns[aside.turns.length - 1];
    return t && t.limit && !asking ? t : null;
  });
  // Item 1287: the thread's waiting continuation (its `<continue-later>`, or its limit pause timed for the reset) —
  // the same entry and clock as a chat's, so it goes on screen or not.
  const waitingResume = $derived(asideResumeOf(aside));
  const limitCard = $derived.by((): LimitCard | null => {
    const t = stoppedBy;
    const r = waitingResume;
    if (!t?.limit) {
      // Item 1287: the aside asked to be continued later — the chat's "asked to be continued" card.
      if (!r || r.why !== "asked" || !r.pause || asking) return null;
      const ap = r.pause;
      const go = resumeDelayMs(ap) === 0;
      return {
        pause: ap,
        label: pauseLabel(ap),
        scheduled: r.at !== null ? `will continue at ${resetLabel({ resetsAtMs: r.at })}` : null,
        button: go ? "Continue" : `Continue at ${resetLabel({ resetsAtMs: (ap.resetsAtMs ?? Date.now()) + RESUME_MARGIN_MS })}`,
        tip: go ? "Send this aside its continue message now" : "Send this aside its continue message at the time it asked for",
        can: onClaudeCode,
        go: () => asideResumeClick(aside),
        cancel: () => asideResumeClick(aside),
        // Fullreview (mac-ui #1): its continue message, as `goAsideResume` sends it.
        sends: r.text,
      };
    }
    const p = t.limit;
    const now = resumeDelayMs(p) === 0;
    // Item 1287: the limit pause's own entry continues the thread at the reset by itself; his Cancel stops that.
    const auto = r && r.why === "limit" && r.at !== null ? r.at : null;
    return {
      pause: p,
      label: pauseLabel(p, Date.now(), "continue"),
      scheduled:
        auto !== null
          ? `will continue at ${resetLabel({ resetsAtMs: auto })}`
          : t.limitAskAt != null
            ? `will continue at ${resetLabel({ resetsAtMs: t.limitAskAt - RESUME_MARGIN_MS })}`
            : null,
      button: now ? "Continue" : `Continue at ${resetLabel(p)}`,
      tip: now
        ? "Continue this aside where the limit stopped it, in its own session"
        : `Continue this aside where the limit stopped it, when the window resets at ${resetLabel(p)}`,
      can: onClaudeCode,
      go: () => {
        // Item 1287: his click takes over from the automatic continuation (continueAsideAfterLimit drops it).
        // Item 1290: it continues the thread — never `askAgain(i)`, which rewound and re-asked the last question.
        if (resumeDelayMs(p) === 0) continueLimit();
        else t.limitAskAt = Date.now() + resumeDelayMs(p);
      },
      cancel: () => {
        if (auto !== null) asideResumeClick(aside);
        t.limitAskAt = null;
      },
    };
  });
  // Continue pressed early goes at its time, while this aside is drawn (item 1290: as the continue message).
  $effect(() => {
    const t = stoppedBy;
    const at = t?.limitAskAt;
    if (!t || at == null || !onClaudeCode) return;
    const id = setTimeout(() => {
      if (t.limitAskAt == null || aside.turns[aside.turns.length - 1] !== t) return;
      t.limitAskAt = null;
      continueLimit();
    }, Math.max(0, at - Date.now()));
    return () => clearTimeout(id);
  });

  // Item 1056: his message whose exchange the aside's helpers fork from — drawn marked; none picked, none marked.
  const forkOwnerIndex = $derived.by<number | null>(() => {
    const at = aside.forkAt;
    if (at == null) return null;
    const i = ev.turnOf.findIndex((t, k) => t === at && ev.events[k]?.event === "user_message");
    return i < 0 ? null : i;
  });

  const source = $derived<TranscriptSource>({
    kind: "aside",
    frame,
    chat: null,
    events: ev.events,
    live,
    // Every arrival stamps `heardAt` (item 404); the text for a turn with
    // no segments.
    liveVersion: () => [asking?.heardAt, asking?.partial.length, asking?.segments?.length],
    approvals: asideApprovals(asking?.seq),
    locked: asking !== null,
    busy: asking !== null,
    scrollKey,
    // The names `AsideThread` kept folds under (item 495), so they hold.
    foldChat: `aside:${aside.uid ?? aside.id}`,
    foldTurn: (turn) => {
      const seq = turn === "live" ? asking?.seq : ev.seqOf[turn];
      return seq === undefined ? null : String(seq);
    },
    runFrom: { chat: owner, aside: aside.id },
    // Item 1278b: the batches this aside started (its seat's key is its uid).
    batchPlace: aside.uid ? { chat: owner, aside: aside.uid } : undefined,
    channel: "aside",
    draftKey: asideDraftKey(aside),
    // Item 1192: a picture or file in a question opens in the viewer, read from its exchange.
    attachmentSeq: (i) => ev.seqOf[i] ?? null,
    // Item 1284 (his "If I highlight some text, it doesn't give me an option to click reply, comment"): ~~`open &&`~~ —
    // the selection pill (Reply into this aside's box, Comment, Ask aside) whether or not its chat is the open one,
    // as its Send is since 1274.
    reply: pill.reply,
    // Item 1220: Ask aside on a passage of this aside's reply — a new aside about it that starts from this aside's
    // context (the chat, then this aside), shown beside it (a tab when this one is in a tab, else a card).
    // Item 1284: in this aside's own chat, open or not (`draftAsideIn`).
    ...(pill.canAskFrom && owner
      ? {
          askFrom: (quote: AsideQuote) => {
            const child = owner === app.activeSessionId ? draftAside(quote, null, aside) : draftAsideIn(owner, quote, aside);
            if (child) showBranch(owner, aside, child);
          },
        }
      : {}),
    cliSession: null,
    // Item 1192b: the model under the live answer, as the chat shows its own while a reply runs — the one this aside
    // asks (its pick, else the chat's); the footer names the model that answered once it lands.
    liveModel: asking ? (asking.model ?? modelIdFor(aside.model || app.draft.agentModel, modelSeen.byAlias)) : null,
    livePick: asking ? modelIdFor(aside.model || app.draft.agentModel, modelSeen.byAlias) : null,
    chatActions: false,
    actions: {
      rewind,
      askEdited,
      ...(onClaudeCode ? { retry: (index: number) => askAgain(ev.turnOf[index] ?? -1) } : {}),
      answer: answerPick,
      removeExchange,
      // Item 1056 (blocker 2392): Fork helpers from here, on the aside's own exchanges.
      ...(helpersOn ? { forkFrom: (index: number) => { const i = ev.turnOf[index]; return i !== undefined && forkAsideAt(aside, i); } } : {}),
    },
    forkOwner: forkOwnerIndex,
    words: {
      rewindTip:
        "Rewind to here: this exchange and the later ones leave the aside, and the question goes back into its box (Undo on the notice)",
      editTip: "Edit this question and ask it again in place of this exchange and the later ones",
      sendLabel: "Ask again",
      sendTip: "Ask this instead: this exchange and the later ones are replaced (Undo on the notice puts them back)",
      sendBlocked: !onClaudeCode ? "An aside is answered by Claude Code — connect it to ask" : null,
      editLine: "Ask again replaces this exchange and the later ones — Undo on the notice puts them back.",
      retryTip: "Ask this question again in place of this answer (Undo on the notice puts it back)",
    },
    notes: ev.notes,
    bare: ev.bare,
    sizes: ev.sizes,
    planUse: ev.planUse,
    limit: limitCard,
    dropKey: asideDraftKey(aside),
    queue: {
      key: asideDraftKey(aside),
      aside: { busy: asking !== null, joins: !!asking?.pinned, blocked: !onClaudeCode ? ("engine" as const) : null },
    },
    waitNote,
    turnAsk,
    // Item 1192b: the keep-warm line under the latest message — the chat's cache, which the aside answers off and its
    // box's switch keeps (Composer `kwChat`: the owner while its chat is open).
    warmChat: open ? owner : null,
    // Item 1192b: the chat's ☾ n pill over an aside's tab, as over the chat; a row opens that thread's tab.
    asidesPill: frame === "full" && open && owner ? { onbring: (id: number) => void openAsideTab(owner, id) } : null,
    // ~~Item 1192d (his blocker 2500): `nested` — Ask aside on a passage of this aside as a sibling off the chat~~ —
    // merge 2026-12-07: item 1220's nested aside (`askFrom`, it branches from this aside) stands; blocker 2565.
    // Item 1192d: its Rewind's Files card (what nothing could put back), drawn here as the chat draws its own.
    rewoundAside: aside.uid ?? null,
    // Item 1192b: the 85% stop card in an aside's tab (the card frame floats over the chat, which draws it).
    budgetStop: frame === "full",
    // Item 1297 (#7): Undo on the thread's own compaction, from its divider and Summary.
    undoCompact: aside.uid && owner ? () => undoAsideCompact(owner, aside.uid) : null,
    // Item 1297 (#9): the chat's "not connected" card with its Retry in an aside's tab, as budgetStop.
    connectCard: frame === "full",
    // Item 1192c: the chat's greyed tools and reasons on a ChatGPT or Gemini chat (`off` in transcript/logic).
    offWhy: isOtherCli(app.connection?.engine)
      ? { remove: offReason(app.connection?.engine, "removeOne"), fork: offReason(app.connection?.engine, "fork") }
      : { remove: null, fork: null },
    // Item 1192c: the ChatGPT plan-limit line under the last exchange that limit stopped, as the chat draws its own.
    planLimit: asking ? null : (aside.turns[aside.turns.length - 1]?.planLimit ?? null),
    // Item 1192c: ‹ n/N › on a question asked again in place (Edit / Ask again keep what they replaced).
    versionsAt: (index: number) => {
      const i = ev.turnOf[index];
      const v = i === undefined ? null : asideVersions(aside, i);
      return v && i !== undefined
        ? {
            ...v,
            show: (m: number) => {
              if (showAsideVersion(aside, i, m)) scheduleAsideSave();
            },
          }
        : null;
    },
  });
  // Item 1192d: the screenshots its tools returned, kept from the stream (no session file to read them from), go
  // where the shared tool rows look — drawn under each row as the chat draws its own.
  $effect(() => {
    for (const t of aside.turns) for (const [id, got] of Object.entries(t.toolImages ?? {})) seedToolImages(id, got);
  });
  const View = $derived(classic() ? TranscriptClassic : Transcript);
  $effect(() => {
    void startAsideAsks();
  });
</script>

<View {source} {lead}>
  {#snippet afterLive()}
    {#if bgCmd && !waiting}
      <!-- Item 1285 (his pick, blocker 2707): the background step's lit-edge card, its Stop stops this exchange. -->
      <BackgroundWait w={bgCmd} {now} where="aside" onstop={() => stopAside(aside)} />
    {:else if asking && cmd && !waiting}
      <!-- Item 1218: not stuck — waiting on a command; it says which, and for how long. -->
      <div class="aside-stalled aside-cmd" role="status">
        <span use:tip={commandTip(cmd, now)}>{commandLine(cmd, now).replace(/^waiting/, "Waiting")} — the reply goes on when it ends.</span>
        <span class="aside-stalled-row">
          <!-- Item 1280: the theme's stop control (TerminalDock's: danger, stop icon, hover and press), not a bare word. -->
          <button class="ns-btn small danger aside-stop" use:tip={"Stop this exchange\nWhat arrived stays"} onclick={() => stopAside(aside)}
            ><Icon name="stop" size={10} />Stop</button
          >
        </span>
      </div>
    {:else if asking && wait?.kind === "stalled" && !waiting}
      <!-- Item 404: silence past ASIDE_STALL_MS is said, with a way on. -->
      <div class="aside-stalled" role="status">
        <span>Nothing has come back for {quietLabel(wait.quietMs)} — Claude Code may be stuck.</span>
        <span class="aside-stalled-row">
          <button
            class="ns-btn small"
            disabled={!onClaudeCode}
            use:tip={"Stop this exchange and ask the same question again (Undo on the notice puts this one back)"}
            onclick={() => void askAgain(aside.turns.length - 1)}>Ask again</button
          >
          <button class="ns-btn small danger aside-stop" use:tip={"Stop this exchange\nWhat arrived stays"} onclick={() => stopAside(aside)}
            ><Icon name="stop" size={10} />Stop</button
          >
        </span>
      </div>
    {/if}
  {/snippet}
  {#snippet foot()}
    {#if !aside.draft}<AsideFoldPanel {aside} part="panel" {open} />{/if}
  {/snippet}
</View>

<style>
  .aside-stalled {
    display: flex;
    flex-direction: column;
    gap: 6px;
    color: var(--dim);
    font-size: 12.5px;
  }
  .aside-stalled-row {
    display: flex;
    gap: 6px;
  }
</style>
