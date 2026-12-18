<script lang="ts">
  /**
   * Home, the phone's first screen (nightshift item 763 H8; item 741's
   * screen). In design §7's order — the default until he picks a layout
   * (blocker 2084): the header ("Home · 3 need you · today 0.3% of the
   * week"), Needs you (each row with its buttons or its reply box),
   * today's scan (folded once read), Done since you looked (each row
   * opens its chat), Running (with context size), the Tell Home box and
   * the Jobs row, and Home on this Mac.
   *
   * Nothing typed here is lost (practices §7): the Tell Home box and each
   * reply box keep their text under the chat's own composer key on every
   * keystroke, so leaving Home, opening the chat, a reload or a refusal
   * leaves it; only a send that lands (or is held in the page's queue)
   * clears it. Its place — scroll and folds — is kept (`homeFirst.ts`).
   *
   * Variables only from the page's palettes (`--ink`, `--dim`, `--line`,
   * `--well`, `--raised`, `--accent`, `--accent-ink`), so it reads in
   * Jarvis and Classic, light and dark; `fil` adds Jarvis's mono heads.
   */
  import StartCard from "../lib/StartCard.svelte";
  import RouteHeld from "../lib/RouteHeld.svelte";
  import { pruneRouteDrafts, readRouteDrafts, routeText, withRouteDraft, type HomeRoute, type RoutePick } from "../lib/homeRoutes";
  import { onDestroy, onMount, tick, type Component } from "svelte";
  import { renderMarkdown } from "../lib/markdown";
  // Item 991: a skip an older build wrote says so; Home's one-line rows drop markdown marks (plainLine).
  import { skipWhy } from "../lib/skipWhy";
  import { plainLine } from "../lib/homeStage/steps";
  import {
    ApiError,
    Unreachable,
    SEND_DEADLINE_MS,
    cardKind,
    clock12,
    loadDraft,
    newNonce,
    saveDraft,
    shortWhen,
    toolSummary,
    type Client,
    type HeldBlockerWire,
    type HomeFeedWire,
    type HomeScanWire,
    type HomeTodayWire,
    type PushFeedWire,
    type RemoteState,
    type Running,
    type RunningChat,
  } from "./client";
  import { answerPatch, confirmPatch, type Answer, type Job } from "./jobs";
  import JobApproval from "./JobApproval.svelte";
  import JobRunConfirm from "./JobRunConfirm.svelte";
  import BlockerAnswer from "./BlockerAnswer.svelte";
  import { handledRows, handledRuns, pruneMarked, pruneRuns } from "../lib/homeStage/watch";
  import NotifyDrop from "./NotifyDrop.svelte"; // Item 1065: Notifications 2
  import { loadCleared, pruneCleared, saveCleared, shownRows } from "./screens1065";
  import type { PushHost } from "./push";
  import { NightshiftClient, type NsBlocker } from "./nightshiftClient";
  import {
    asOfWords,
    doneMark,
    headerWords,
    homeDraftKey,
    homeTarget,
    isFolded,
    jobsWords,
    loadHomeKept,
    markScanRead,
    needRows,
    newsRows,
    heldWords,
    needTotal,
    proposalWords,
    runningLine,
    saveHomeKept,
    scanText,
    scanBody,
    scanWhen,
    stopWords,
    noPhoneWords,
    setFold,
    withScroll,
    type HomeSection,
    type NeedRow,
  } from "./homeFirst";
  import type { HostRole } from "./hosts";
  import HomeStage from "./HomeStage.svelte";
  import HapticTap from "./HapticTap.svelte";
  import P2Icon from "./P2Icon.svelte";
  import { fly, slide } from "svelte/transition";
  import { chatsToday, doneWindow, elapsedShort, inWindow, loadDetailRef, projectHue, relWhen, saveDetailRef, standingAllow, type DetailRef } from "./phoneShell";
  import { isSend } from "../lib/sendGuard";
  import { isIncognitoRead } from "../lib/incognitoRead";
  import { lastActive, type RecentRow } from "./recents";

  interface Props {
    client: Client;
    /** The host answering now. */
    active: HostRole;
    /** The Mac is paired (so the away server answering means the Mac is not). */
    macPaired: boolean;
    remote: RemoteState;
    /** The open chat's name, for its own approvals. */
    openLabel: string | null;
    /** Jarvis (the Filament look) — mono section heads. */
    fil: boolean;
    /** The chat he left, for one tap back to it. */
    resume: { chat: string; project: string | null; label: string | null } | null;
    /** Bumped by the page when the host says something changed. */
    tick?: number;
    onopen: (chat: string, project: string | null) => void;
    onjobs: () => void;
    ondrawer: () => void;
    onnew: () => void;
    /** Hold a message the host could not take (the page's own queue). */
    onhold: (chat: string, text: string, project: string | null, nonce: string) => void;
    /** Messages held in the page's queue (they go when their host answers). */
    queued?: number;
    /** Item 1048: every chat newest first (the drawer's Recents), for Recent chats and the Chats-today tile. */
    recent?: RecentRow[];
    /** Item 1048: All chats (the Chats tab), Settings (the avatar), push setup (the bell's sheet). */
    onchats?: () => void;
    onsettings?: () => void;
    /** Item 1065: push now lives in the bell's drop; kept for callers, not drawn. */
    onpush?: () => void;
    /** Item 1048: the dock is shown, so Jobs lives there (no Jobs row here). */
    ondock?: boolean;
    /** The avatar's letters. */
    initials?: string;
    /** Item 1048 (finish): Home's Needs-you count and running count, for the dock's badges. */
    oncounts?: (needs: number, running: number) => void;
    /** Item 1065: every paired host's push routes — push lives in the bell's drop (its last card). */
    pushHosts?: PushHost[] | null;
    /** Item 1065: bumped by another door (the drawer's Notifications, a push link): the drop opens on push. */
    bell?: number;
  }
  let { client, active, macPaired, remote, openLabel, fil, resume, tick: bump = 0, onopen, onjobs, ondrawer, onhold, queued = 0, recent = [], onchats, onsettings, ondock = false, initials = "", oncounts, pushHosts = null, bell = 0 }: Props = $props();


  // Home covers the page's dock, so its notes show here.
  let msg = $state<string | null>(null);
  /** Item 845: the stage's Watching tab is in focus (Home's own sections show); a task's tab draws its view instead. */
  let watching = $state(true);
  function onnote(text: string) {
    msg = text;
    setTimeout(() => {
      if (msg === text) msg = null;
    }, 4000);
  }

  // ---- what Home reads ----
  let today = $state<HomeTodayWire | null>(null);
  let feed = $state<HomeFeedWire | null>(null);
  let scan = $state<HomeScanWire | null>(null);
  let scanLoaded = $state(false);
  let pushRows = $state<PushFeedWire[]>([]);
  let jobs = $state<Job[]>([]);
  let held = $state<HeldBlockerWire[]>([]);
  /** Item 995: pending proposals (counted, reviewed on the Mac). */
  let proposals = $state(0);
  // Item 763 H5: Start cards — his edits kept as drafts, a tap that could not go says why.
  let cards = $state<HomeRoute[]>([]);
  /** Routes waiting on something other than him (a closed project, a night run). */
  let heldRoutes = $state<HomeRoute[]>([]);
  let routeDrafts = $state(readRouteDrafts());
  let routeBusy = $state<string | null>(null);
  let routeProblems = $state<Record<string, string>>({});
  async function startCard(id: string, pick: RoutePick | null) {
    if (routeBusy) return;
    routeBusy = id;
    try {
      const after = await client.homeRouteStart(id, routeDrafts[id] ?? null, pick);
      routeDrafts = withRouteDraft(routeDrafts, id, null);
      onnote(after.state === "started" ? `Started in ${after.project_name}` : `Queued for ${after.project_name}${after.note ? ` — ${after.note}` : ""}`);
    } catch (e) {
      routeProblems = { ...routeProblems, [id]: e instanceof Unreachable ? "The host is not answering — nothing was started. Your edit is kept." : String(e instanceof Error ? e.message : e) };
    } finally {
      routeBusy = null;
      void load();
    }
  }
  async function dismissCard(id: string) {
    if (routeBusy) return;
    routeBusy = id;
    try {
      await client.homeRouteDismiss(id);
      routeDrafts = withRouteDraft(routeDrafts, id, null);
    } catch (e) {
      routeProblems = { ...routeProblems, [id]: e instanceof Unreachable ? "The host is not answering — the card is still here." : String(e instanceof Error ? e.message : e) };
    } finally {
      routeBusy = null;
      void load();
    }
  }
  let running = $state<Running | null>(null);
  /** Home's chat when the scan job has not named one: its project's newest. */
  let homeChat = $state<string | null>(null);
  let loading = $state(true);
  let problem = $state<string | null>(null);
  /** Item 947: Needs you has been read at least once (so "nothing needs you" is a fact, not a guess). */
  let needsRead = $state(false);

  const home = $derived.by(() => {
    const h = feed?.home ?? { project: null, chat: null };
    return { project: h.project, chat: h.chat ?? homeChat };
  });
  // Item 945: Nightshift's held blockers are not listed with the chats' rows — one folded line under the list.
  // Item 995: they are counted, with the proposals: `total` is the Mac pill's one number.
  const needs = $derived(needRows(pushRows, jobs, [], { chat: remote.active_chat, label: openLabel, pending: remote.pending.length }));
  const heldRows = $derived(needRows([], [], held, { chat: null, label: null, pending: 0 }));
  const total = $derived(needTotal({ needs: needs.length, cards: cards.length, held: heldRows.length, proposals }));
  const header = $derived(headerWords(total, today, needsRead));
  const headParts = $derived(header.split(" · "));
  const stop = $derived(stopWords(today));
  const noPhone = $derived(noPhoneWords(today));
  const fromAway = $derived(active === "away" && macPaired);
  const asOf = $derived(asOfWords(fromAway, feed?.as_of ?? null, (ms) => clock12(ms)));
  const scanJob = $derived(jobs.find((j) => j.id === "home-morning-scan") ?? null);
  const scanDate = $derived(scan?.date ?? null);

  /** Item 947: one read that did not come. */
  const FAIL = Symbol("fail");
  /** Item 947: a read that never answers is the host not answering (a phone on a bad network can wait a minute). */
  const LIMIT_MS = 25_000;
  async function timed<T>(p: Promise<T>): Promise<T> {
    let t: ReturnType<typeof setTimeout> | undefined;
    try {
      return await Promise.race([p, new Promise<never>((_, no) => (t = setTimeout(() => no(new Unreachable("timed out")), LIMIT_MS)))]);
    } finally {
      clearTimeout(t);
    }
  }
  /** One read of Home. An older host without the route (404, 405, 501) is answered by `fallback`; a route that
   *  fails otherwise (500, 401, a body that is not JSON) is `FAIL`, so the page keeps what it last read instead of
   *  drawing "nothing needs you" from a read that never happened (item 947). */
  async function quiet<T>(p: Promise<T>, fallback: T): Promise<T | typeof FAIL> {
    try {
      return await timed(p);
    } catch (e) {
      if (e instanceof Unreachable) throw e;
      if (e instanceof ApiError && (e.status === 404 || e.status === 405 || e.status === 501)) return fallback;
      return FAIL;
    }
  }
  /** Item 947: the newest load that was applied; a slower, older read arriving later is dropped. */
  let loadSeq = 0;
  let appliedSeq = 0;

  async function load() {
    const c = client;
    const mine = ++loadSeq;
    const has = (f: string) => !remote.features || remote.features.includes(f);
    try {
      const [t, f, s, p, j, h, r, rt] = await Promise.all([
        quiet(c.homeToday(), null),
        quiet(c.homeFeed(), null),
        quiet(c.homeScan(), { scan: null }),
        has("push") ? quiet(c.pushFeed(), { rows: [] }) : Promise.resolve({ rows: [] }),
        has("jobs") ? quiet(c.jobs(), { jobs: [], now: "" }) : Promise.resolve({ jobs: [], now: "" }),
        quiet(c.homeHeld(), { blockers: [] }),
        has("running") ? quiet(c.running(), null) : Promise.resolve(null),
        quiet(c.homeRoutes(), null),
      ]);
      if (c !== client || mine < appliedSeq) return;
      appliedSeq = mine;
      const bad = [t, f, s, p, j, h, r, rt].some((v) => v === FAIL);
      if (t !== FAIL) today = t;
      if (f !== FAIL) feed = f;
      // Item 946: per-row marks the feed no longer holds, or that a "Mark all seen" (here or on the Mac) covered,
      // are let go, so the kept place does not grow for ever.
      if (f && f !== FAIL && f.rows?.length) {
        const pruned = pruneMarked(kept.marked, newsRows(f.rows), f.seen_at ?? null);
        if (pruned !== kept.marked) {
          kept = { ...kept, marked: pruned };
          saveHomeKept(kept);
        }
      }
      if (s !== FAIL) {
        scan = s.scan;
        scanLoaded = true;
      }
      if (p !== FAIL) {
        pushRows = p.rows;
        needsRead = true;
      }
      if (j !== FAIL) jobs = j.jobs;
      if (h !== FAIL) {
        held = h.blockers;
        proposals = h.proposals ?? 0;
      }
      if (rt && rt !== FAIL) {
        cards = rt.cards;
        heldRoutes = rt.held ?? [];
        routeDrafts = pruneRouteDrafts(routeDrafts, rt.cards);
      }
      if (r !== FAIL) running = r;
      problem = bad ? "Part of Home could not be read — it shows what it last read." : null;
      if (f && f !== FAIL && !f.home.chat && f.home.project) {
        const got = await quiet(c.chats(f.home.project), []);
        const rows = got === FAIL ? [] : got;
        homeChat = rows.length ? [...rows].sort((a, b) => Date.parse(lastActive(b)) - Date.parse(lastActive(a)))[0].id : null;
      }
    } catch (e) {
      problem = e instanceof Unreachable ? (needsRead ? "The host is not answering — Home shows what it last read." : "The host is not answering — Home has not read anything yet.") : String(e);
    } finally {
      loading = false;
    }
  }

  // ---- the place kept: scroll and folds ----
  // Item 944: whether Needs you has anything to draw, and whether the whole of Home's own column is empty.
  const anyNeeds = $derived(total + heldRoutes.length > 0);
  let kept = $state(loadHomeKept());
  // Item 946: the same feed as a notification list — every news row, the unseen ones marked.
  const handled = $derived(handledRows(newsRows(feed?.rows ?? []), feed?.seen_at ?? null, kept.marked));
  function toggleHandled() {
    kept = { ...kept, handledOpen: !kept.handledOpen };
    saveHomeKept(kept);
  }
  // ---- Item 1065: the bell's sheet opens on a spring, closes by sliding down, and follows a finger down ----
  const still = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  const ms = (n: number) => (still ? 0 : n);
  // Item 1065: the bell's old bottom sheet (spring up, finger-down close) is now NotifyDrop (Notifications 2).
  // ---- Item 1065, Notifications 2: rows swiped clear (kept on this phone), and other doors that open on push ----
  let cleared = $state(loadCleared());
  const shown = $derived(shownRows(handled.list, cleared));
  $effect(() => {
    const keys = handled.list.map((h) => h.key);
    if (!feed) return;
    const next = pruneCleared(cleared, keys);
    if (next !== cleared) {
      cleared = next;
      saveCleared(next);
    }
  });
  function clearRow(key: string) {
    const keys = runKeys(key);
    markOne(key);
    cleared = { ...cleared, ...Object.fromEntries(keys.map((k) => [k, 1])) };
    saveCleared(cleared);
  }
  /** The drop opened from another door (the drawer's Notifications, a push link): the push card first. */
  let bellPush = $state(false);
  let lastBell = 0;
  $effect(() => {
    if (bell === lastBell) return;
    lastBell = bell;
    if (bell === 0) return;
    bellPush = true;
    if (!kept.handledOpen) toggleHandled();
  });
  $effect(() => {
    if (!kept.handledOpen) bellPush = false;
  });
  function markOne(key: string) {
    const keys = runKeys(key).filter((k) => !kept.marked[k]);
    if (!keys.length) return;
    kept = { ...kept, marked: { ...kept.marked, ...Object.fromEntries(keys.map((k) => [k, 1])) } };
    saveHomeKept(kept);
  }
  // ---- Blocker 2479: a run of identical Handled rows is one row with its count; tapped, it opens to each ----
  // The bell's fold and the Done card's fold of one run open on their own ("done:" before the Done card's key).
  const bellRuns = $derived(handledRuns(shown.rows));
  /** A run's rows' keys (a lone row: its own key). */
  function runKeys(key: string): string[] {
    if (!key.startsWith("run:")) return [key];
    const k = key.replace(/^done:/, "");
    return [...bellRuns, ...doneRuns].find((r) => r.key === k)?.rows.map((h) => h.key) ?? [];
  }
  function toggleRun(key: string) {
    const { [key]: was, ...rest } = kept.runs;
    kept = { ...kept, runs: was ? rest : { ...kept.runs, [key]: 1 } };
    saveHomeKept(kept);
  }
  // Folds whose run has left the list (cleared, or out of the feed) are let go, so the kept place does not grow.
  $effect(() => {
    if (!feed) return;
    const next = pruneRuns(kept.runs, [...bellRuns, ...doneRuns.map((r) => ({ key: "done:" + r.key }))]);
    if (next !== kept.runs) {
      kept = { ...kept, runs: next };
      saveHomeKept(kept);
    }
  });
  // ---- Item 1048: the round-2 Home ----
  let now = $state(Date.now());
  const nowTimer = setInterval(() => (now = Date.now()), 30_000);
  onDestroy(() => clearInterval(nowTimer));
  const runCount = $derived(running?.chats.length ?? 0);
  const doneWin = $derived(doneWindow(now));
  const doneRows = $derived(handled.list.filter((h) => inWindow(h.row.at, doneWin.from)));
  const doneRuns = $derived(handledRuns(doneRows));
  const todayCount = $derived(chatsToday(recent, now));
  type Detail = { kind: "run"; c: RunningChat } | { kind: "need"; row: NeedRow } | { kind: "done"; h: (typeof handled.list)[number] };
  let detail = $state<Detail | null>(null);
  // Item 1048 (finish): the open detail view survives a reload — its kind and key are kept, and the row is found
  // again once Home's first read is in (gone by then: nothing opens, and the kept key is dropped).
  let detailWant: DetailRef | null = loadDetailRef();
  function detailRef(d: Detail): DetailRef | null {
    if (d.kind === "run") return d.c.chat ? { kind: "run", key: d.c.chat } : null;
    if (d.kind === "need") return { kind: "need", key: d.row.key };
    return { kind: "done", key: d.h.key };
  }
  $effect(() => {
    const d = detail;
    if (d) saveDetailRef(detailRef(d));
    else if (detailWant === null) saveDetailRef(null);
  });
  $effect(() => {
    const w = detailWant;
    if (!w || loading) return;
    let d: Detail | null = null;
    if (w.kind === "run") {
      const c = running?.chats.find((x) => x.chat === w.key);
      if (c) d = { kind: "run", c };
    } else if (w.kind === "need") {
      const row = needs.find((r) => r.key === w.key);
      if (row) d = { kind: "need", row };
    } else {
      const h = handled.list.find((x) => x.key === w.key);
      if (h) d = { kind: "done", h };
    }
    detailWant = null;
    if (d) detail = d;
    else saveDetailRef(null);
  });
  // The dock's badges (Remote draws the dock; Home holds the counts).
  $effect(() => {
    oncounts?.(total, runCount);
  });
  /** Item 1048 (finish): Stop from a running task's detail — the chat's own Stop (its turn is cancelled; what had
   *  arrived stays). */
  let stopping = $state<string | null>(null);
  async function stopRun(chat: string) {
    stopping = chat;
    try {
      await client.cancel(chat);
      onnote("Stopped");
      detail = null;
      await load();
    } catch (e) {
      onnote(e instanceof ApiError ? e.message : "Could not stop it — open the chat to try again");
    } finally {
      stopping = null;
    }
  }
  /** B4: the card that was just allowed shows "Allowed" a moment before it leaves. */
  let allowedKey = $state<string | null>(null);
  /** Item 1175: the stage, so a tile pressed while a task tab is in focus brings Watching (and its sections) back. */
  let stageRef = $state<{ showWatching: () => void } | null>(null);
  async function jump(id: "needs" | "running" | "done" | "recent") {
    if ((id === "running" && runCount === 0) || (id === "done" && doneRows.length === 0)) return;
    const switched = !watching;
    if (switched) {
      stageRef?.showWatching();
      await tick();
      // The sections just drew above the stage: let that layout settle, then jump (a smooth scroll started in the same
      // frame was cut short — measured in the harness: the Needs section ended 721 px above the screen).
      await new Promise((r) => requestAnimationFrame(() => r(null)));
    }
    const el = scroller?.querySelector(`#p2-${id}`);
    el?.scrollIntoView({ behavior: switched ? "auto" : "smooth", block: "start" });
  }
  let scroller = $state<HTMLElement | null>(null);
  let restored = false;
  /** The scan page this visit opened on: it stays open until he leaves,
   *  though it is marked read (so the next visit shows it folded). */
  let visitOpen = $state<string | null>(null);
  function folded(s: HomeSection): boolean {
    if (s === "scan" && scanDate && visitOpen === scanDate && !(kept.scanFoldFor === scanDate && kept.folds.scan !== undefined)) return false;
    return isFolded(kept, s, scanDate);
  }
  function fold(s: HomeSection) {
    kept = setFold(kept, s, !folded(s), scanDate);
    saveHomeKept(kept);
  }
  // The scan shown open is read: the next visit shows it folded.
  $effect(() => {
    const d = scanDate;
    if (!d || visitOpen === d || isFolded(kept, "scan", d)) return;
    visitOpen = d;
    kept = markScanRead(kept, d);
    saveHomeKept(kept);
  });
  let scrollTimer: ReturnType<typeof setTimeout> | null = null;
  function onScroll() {
    if (!scroller || !restored) return;
    const at = scroller.scrollTop;
    if (scrollTimer) clearTimeout(scrollTimer);
    scrollTimer = setTimeout(() => {
      kept = withScroll(kept, at);
      saveHomeKept(kept);
    }, 120);
  }
  async function restoreScroll() {
    await tick();
    if (scroller && kept.scroll > 0) scroller.scrollTop = kept.scroll;
    restored = true;
  }

  // ---- Needs you: answers ----
  let busyKey = $state<string | null>(null);
  let replies = $state<Record<string, string>>({});
  let blockerViews = $state<Record<string, NsBlocker | null>>({});
  let openBlocker = $state<string | null>(null);
  const ns = $derived(new NightshiftClient(client.token, client.base));

  /** The open chat's request for `chat`, when this host's state has one. */
  function pendingFor(chat: string | null) {
    if (!chat) return null;
    return remote.pending.find((p) => (p.chat ?? remote.active_chat) === chat) ?? null;
  }

  async function decide(row: NeedRow, decision: "allow" | "always" | "deny") {
    const req = pendingFor(row.chat);
    if (!req) return;
    busyKey = row.key;
    try {
      await client.approve({ id: req.id, name: req.name, decision });
      onnote(decision === "deny" ? "Denied" : decision === "always" ? "Allowed from now on" : "Allowed");
      if (decision !== "deny") {
        allowedKey = row.key;
        await new Promise((r) => setTimeout(r, 900));
        allowedKey = null;
      }
      await load();
    } catch (e) {
      onnote(e instanceof ApiError ? e.message : "Could not answer — open the chat to try again");
    } finally {
      busyKey = null;
    }
  }

  async function answerJob(job: Job, how: Answer) {
    busyKey = `job:${job.id}`;
    try {
      await client.jobPatch(job.id, answerPatch(how));
      await load();
    } catch (e) {
      onnote(e instanceof ApiError ? e.message : "Could not answer the job — try again");
    } finally {
      busyKey = null;
    }
  }

  /** Item 812: Run anyway / Cancel on the spend guard's card. Not queued while the host is out of reach: a
   *  run must not start later on its own, so an unsent press says so and the card stays. */
  async function confirmJob(job: Job, run: boolean) {
    busyKey = `run:${job.id}`;
    try {
      await client.jobPatch(job.id, confirmPatch(run));
      await load();
    } catch (e) {
      onnote(e instanceof ApiError ? e.message : run ? "Could not start the job — try again" : "Could not cancel — try again");
    } finally {
      busyKey = null;
    }
  }

  /** Item 1175: the blocker being read (its Answer says "Reading…" and a second tap waits). */
  let blockerReading = $state<string | null>(null);
  async function showBlocker(b: HeldBlockerWire) {
    const k = `${b.project}:${b.id}`;
    if (blockerReading === k) return;
    if (openBlocker === k && blockerViews[k]) {
      openBlocker = null;
      return;
    }
    openBlocker = k;
    if (blockerViews[k]) return;
    blockerReading = k;
    try {
      blockerViews = { ...blockerViews, [k]: await ns.blocker(b.project, b.id) };
    } catch {
      // Item 1175: a read that failed leaves the row closed, so the next tap reads again (it used to close a box
      // that never opened — two taps for one retry).
      if (openBlocker === k) openBlocker = null;
      onnote("Could not read the blocker — try again");
    } finally {
      if (blockerReading === k) blockerReading = null;
    }
  }

  function replyText(chat: string): string {
    return replies[chat] ?? loadDraft(chat);
  }
  function typedReply(chat: string, text: string) {
    replies = { ...replies, [chat]: text };
    saveDraft(chat, text);
  }

  /** Send `text` into `chat`; held in the page's queue when the host is
   *  not answering. True when it left the box (sent or held). */
  async function sendInto(chat: string, project: string | null, text: string): Promise<boolean> {
    const nonce = newNonce();
    try {
      // Item 1014: a dead host is held after the deadline, not a minute later.
      const { status: st } = await client.send(chat, text, { project, nonce, deadlineMs: SEND_DEADLINE_MS });
      onnote(st === "queued" ? "Sent — it goes when the running turn ends" : "Sent");
      return true;
    } catch (e) {
      if (e instanceof Unreachable) {
        onhold(chat, text, project, nonce);
        return true;
      }
      onnote(e instanceof ApiError ? e.message : "Could not send — your words stay in the box");
      return false;
    }
  }

  /** What stays in a box once `sent` left it: nothing, or the words he
   *  typed while the send was on its way (merge round S). */
  function afterSend(now: string, sent: string): string {
    const t = now.trim();
    if (t === sent) return "";
    return t.startsWith(sent) ? t.slice(sent.length).trimStart() : now;
  }

  async function sendReply(row: NeedRow) {
    const chat = row.chat;
    if (!chat) return;
    const text = replyText(chat).trim();
    if (!text || busyKey === row.key) return; // a second tap before the first send answered (item 947)
    busyKey = row.key;
    if (await sendInto(chat, row.project, text)) {
      typedReply(chat, afterSend(replyText(chat), text));
      void load();
    }
    busyKey = null;
  }

  // ---- Tell Home ----
  const tellKey = $derived(homeDraftKey(home));
  let tell = $state("");
  let tellFor = "";
  let tellBusy = $state(false);
  $effect(() => {
    if (tellFor === tellKey) return;
    // The key moved (Home's chat became known): carry what is typed over.
    // Merge round S: when the new key already holds a draft (the chat's
    // own composer text), the two are joined — neither is dropped.
    const kept = loadDraft(tellKey);
    if (tellFor && tell.trim()) {
      const joined = kept.trim() && kept.trim() !== tell.trim() ? `${kept.replace(/\s+$/, "")}\n\n${tell}` : tell;
      if (saveDraft(tellKey, joined)) saveDraft(tellFor, "");
      tell = joined;
    } else tell = kept;
    tellFor = tellKey;
  });
  function typedTell() {
    saveDraft(tellKey, tell);
  }
  /** Item 1352 issue 18 (audit pass 2, p2-03-home-watching.png): on a host without Home (Away) the box was a dead
   *  composer — ~300 px he could type into and never send. Shown only where Home can take it, or while that is not
   *  known yet (reading, or a failed read), or while it holds his words (a draft is never hidden from him). */
  const tellShown = $derived(!!homeTarget(home) || (feed === null && (loading || problem !== null)) || tell.trim() !== "");
  // The phone's view in focus (its stage's tab), told to the Mac just before a Tell Home message so Home reads where
  // he typed from (846 §7 step 3). Best-effort: an older Mac or the away server sends the words without it.
  let stageWhere = $state({ view: "watch", task: "" });
  async function sendTell() {
    const text = tell.trim();
    if (!text || tellBusy) return;
    const target = homeTarget(home);
    tellBusy = true;
    try {
      await client.homeStageFocus(stageWhere.view, stageWhere.task).catch(() => {});
      if (target && "chat" in target) {
        if (await sendInto(target.chat, home.project, text)) {
          tell = afterSend(tell, text);
          saveDraft(tellKey, tell);
        }
      } else if (target) {
        try {
          await client.newChat(target.project, text, [], newNonce());
          tell = afterSend(tell, text);
          saveDraft(tellKey, tell);
          onnote("Sent to Home");
          void load();
        } catch (e) {
          onnote(e instanceof Unreachable ? "The host is not answering — your message stays here" : e instanceof ApiError ? e.message : "Could not send — your words stay in the box");
        }
      } else {
        onnote(feed === null && problem ? "Home could not be read yet — your message stays here" : "Home is not set up on this host yet — your message stays here");
      }
    } finally {
      tellBusy = false;
    }
  }

  // ---- Home on this Mac (the 808 helper's HomeSources.svelte) ----
  // Mounted when the file is there; until then nothing is drawn.
  const sourcesMod = import.meta.glob("./HomeSources.svelte", { eager: true, import: "default" }) as Record<string, Component<Record<string, unknown>>>;
  const HomeSources = Object.values(sourcesMod)[0] ?? null;

  // ---- life ----
  let timer: ReturnType<typeof setInterval> | null = null;
  function onVisible() {
    if (document.visibilityState === "visible") void load();
  }
  onMount(() => {
    void load().then(restoreScroll);
    timer = setInterval(() => void load(), 30_000);
    document.addEventListener("visibilitychange", onVisible);
  });
  onDestroy(() => {
    if (timer) clearInterval(timer);
    if (scrollTimer) clearTimeout(scrollTimer);
    if (typeof document !== "undefined") document.removeEventListener("visibilitychange", onVisible);
    // Leaving: the scroll he had.
    if (scroller && restored) saveHomeKept(withScroll(kept, scroller.scrollTop));
  });
  let lastBump = 0;
  $effect(() => {
    if (bump !== lastBump) {
      lastBump = bump;
      void load();
    }
  });
  // The host's state moved (a turn ended, a card came or went): read again.
  let lastSig = "";
  $effect(() => {
    const sig = `${remote.busy}:${remote.pending.length}:${remote.active_chat ?? ""}`;
    if (sig === lastSig) return;
    const first = lastSig === "";
    lastSig = sig;
    if (!first) void load();
  });

  async function markSeen() {
    try {
      const r = await client.homeSeen();
      if (feed) feed = { ...feed, seen_at: r.seen_at };
      kept = { ...kept, marked: pruneMarked(kept.marked, newsRows(feed?.rows ?? []), r.seen_at) };
      saveHomeKept(kept);
    } catch {
      onnote("Could not mark it seen — try again");
    }
  }

  const ago = (ms: number | null) => (ms ? shortWhen(new Date(ms).toISOString()) : "");
</script>

{#snippet head(section: HomeSection, label: string, count: number | null, extra: string | null = null)}
  <button class="h-head" class:fil onclick={() => fold(section)} aria-expanded={!folded(section)} data-home-head={section}>
    <span class="h-chev" class:shut={folded(section)} aria-hidden="true">›</span>
    <span class="h-label">{label}</span>
    {#if count !== null}<span class="h-count">{count}</span>{/if}
    {#if extra}<span class="h-extra">{extra}</span>{/if}
  </button>
{/snippet}

<section class="home p2-home" class:fil class:detail-on={detail !== null} bind:this={scroller} onscroll={onScroll} data-home-first aria-label="Home">
  <!-- Item 1048 (round-2 mock phones 1–4): the top bar — the drawer, Home, the bell (unseen count), Settings. No
       full-width blur and no status sentence; the header's words stay for a screen reader. -->
  <header class="p2-top h-top2">
    <button class="p2-gi p2-g" onclick={ondrawer} aria-label="Chats and projects"><P2Icon name="menu" /></button>
    <h1 class="p2-t2 h-title"><span>Home</span><span class="h-sr">{" · "}{headParts.join(" · ")}</span></h1>
    <button class="p2-gi p2-g" class:on={kept.handledOpen} onclick={toggleHandled} aria-expanded={kept.handledOpen} aria-label={handled.unseen ? `Notifications — ${handled.unseen} not seen` : "Notifications"} data-home-handled>
      <P2Icon name="bell" />{#if handled.unseen > 0}<i class="p2-badge" aria-hidden="true">{handled.unseen > 99 ? "99+" : handled.unseen}</i>{/if}
    </button>
    {#if onsettings}<button class="p2-gi p2-g av" onclick={onsettings} aria-label="Settings" data-home-settings>{#if initials}{initials}{:else}<P2Icon name="gear" />{/if}</button>{/if}
  </header>

  {#if stop}<p class="h-stop" role="status">{stop}</p>{/if}
  {#if noPhone}<p class="h-stop" role="status" data-no-phone>{noPhone}</p>{/if}
  {#if asOf}<p class="h-asof">{asOf}</p>{/if}
  {#if problem}<p class="h-asof">{problem}</p>{/if}
  {#if resume}
    <button class="h-resume p2-g" onclick={() => onopen(resume.chat, resume.project)}>
      <span class="h-dim">Back to</span> <span class="h-ellip">{resume.label ?? "the chat you were in"}</span> <P2Icon name="chev" cls="p2-chev" />
    </button>
  {/if}

  <!-- The split at the top (mock phone 1; phone 2 adds the amber Needs you tile). Each tile jumps to its section. -->
  <div class="p2-tiles" data-home-tiles>
    {#if anyNeeds}
      <button class="p2-tile p2-g need k-need" onclick={() => jump("needs")}><span class="p2-tn">{total + heldRoutes.length}</span><span class="p2-tl">Need{total + heldRoutes.length === 1 ? "s" : ""} you</span><i class="p2-tdot need"></i></button>
    {/if}
    <button class="p2-tile p2-g k-live" onclick={() => jump("running")}><span class="p2-tn" class:p2-shim={runCount > 0}>{runCount}</span><span class="p2-tl">Running</span><i class="p2-tdot live" class:still={runCount === 0}></i></button>
    <button class="p2-tile p2-g k-done" onclick={() => jump("done")}><span class="p2-tn">{doneRows.length}</span><span class="p2-tl">{doneWin.label}</span><i class="p2-tdot done"></i></button>
    {#if !anyNeeds}
      <button class="p2-tile p2-g k-you" onclick={() => jump("recent")}><span class="p2-tn">{todayCount}</span><span class="p2-tl">Chats today</span><i class="p2-tdot you"></i></button>
    {/if}
  </div>

  {#if watching}
  <!-- 1. Needs you: one card each, amber, C4's brackets; Allow turns into Allowed before the card leaves (B4). -->
  {#if anyNeeds}
  <div class="h-sec p2-arrive" class:fil data-home-section="needs" id="p2-needs">
    {#each cards as route (route.id)}
      <div class="p2-need"><StartCard
          {route}
          phone
          text={routeText(route, routeDrafts)}
          busy={routeBusy === route.id}
          problem={routeProblems[route.id] ?? null}
          ontext={(t) => (routeDrafts = withRouteDraft(routeDrafts, route.id, t))}
          onstart={(pick) => void startCard(route.id, pick)}
          ondismiss={() => void dismissCard(route.id)}
        /></div>
    {/each}
    {#each heldRoutes as route (route.id)}
      <div class="p2-need"><RouteHeld {route} /></div>
    {/each}
    {#each needs as row, ni (row.key)}
      {@const req = pendingFor(row.chat)}
      <div class="p2-need h-row need" class:allowed={allowedKey === row.key} data-need={row.kind} style:--d="{ni * 0.08}s">
        {#if ni === 0}<i class="p2-bk tl"></i><i class="p2-bk tr"></i><i class="p2-bk bl"></i><i class="p2-bk br"></i>{/if}
        <button class="nd-who" onclick={() => (detail = { kind: "need", row })} aria-label={`Details — ${row.title}`}>
          <i class="nd-dot"></i><span class="h-kind {row.kind}">{row.kind === "approval" ? "Approval" : row.kind === "question" ? "Question" : row.kind === "stuck" ? "Stuck" : row.kind === "job" ? "Job" : "Blocker"}</span>
          <span class="nd-title">{row.title}</span>{#if row.at}<span class="p2-ts k-need">{ago(row.at)}</span>{/if}<P2Icon name="chev" cls="p2-chev" />
        </button>
        {#if row.kind === "approval" && req && cardKind(req) === "call"}
          <p class="nd-q">{toolSummary(req.name, req.input)}</p>
          <div class="nd-btns">
            <HapticTap class="p2-a {busyKey === row.key ? 'off' : ''}" disabled={busyKey === row.key} onpress={() => decide(row, "allow")}><P2Icon name="check" />Allow</HapticTap>
            <HapticTap class="p2-bg p2-g {busyKey === row.key ? 'off' : ''}" disabled={busyKey === row.key} onpress={() => decide(row, "deny")}>Deny</HapticTap>
            {#if row.chat}<button class="p2-bt" onclick={() => onopen(row.chat!, row.project)}>Open <P2Icon name="chev" cls="p2-chev" /></button>{/if}
          </div>
          {#if allowedKey === row.key}<div class="nd-ok" aria-live="polite"><span class="okmark"><P2Icon name="check" /></span><span><b>Allowed</b><small>{row.title}</small></span></div>{/if}
        {:else if row.kind === "job" && row.job && row.confirm}
          <JobRunConfirm job={row.job} busy={busyKey === row.key} onanswer={(run) => confirmJob(row.job!, run)} />
        {:else if row.kind === "job" && row.job}
          <JobApproval job={row.job} busy={busyKey === row.key} onanswer={(how) => answerJob(row.job!, how)} />
        {:else if row.kind === "blocker" && row.blocker}
          {@const b = row.blocker}
          {@const k = `${b.project}:${b.id}`}
          <p class="nd-sub">{plainLine(row.line)}</p>
          {#if openBlocker === k && blockerViews[k]}
            <div class="h-fold" transition:slide={{ duration: ms(240) }}><BlockerAnswer {ns} project={b.project} blocker={blockerViews[k]!} live={false} onanswered={() => { openBlocker = null; void load(); }} /></div>
          {:else}
            <div class="nd-btns"><button class="p2-a" class:off={blockerReading === k} aria-busy={blockerReading === k} onclick={() => showBlocker(b)}>{blockerReading === k ? "Reading…" : "Answer"}</button></div>
          {/if}
        {:else if row.kind === "question" && row.chat && !req}
          <!-- A turn-end question: his reply is the next message, kept as the chat's own draft. -->
          <p class="nd-sub">{plainLine(row.line)}</p>
          <div class="h-reply">
            <textarea
              class="p2-g"
              rows="2"
              placeholder="Reply in {row.title}…"
              value={replyText(row.chat)}
              oninput={(e) => typedReply(row.chat!, (e.currentTarget as HTMLTextAreaElement).value)}
            ></textarea>
            <div class="nd-btns">
              <HapticTap class="p2-a h-btn primary {busyKey === row.key || !replyText(row.chat).trim() ? 'off' : ''}" disabled={busyKey === row.key || !replyText(row.chat).trim()} onpress={() => sendReply(row)}>Send</HapticTap>
              <button class="p2-bt" onclick={() => onopen(row.chat!, row.project)}>Open <P2Icon name="chev" cls="p2-chev" /></button>
            </div>
          </div>
        {:else}
          <p class="nd-sub">{plainLine(row.line)}</p>
          {#if row.chat}<div class="nd-btns"><button class="p2-a" onclick={() => onopen(row.chat!, row.project)}>Open to answer</button></div>{/if}
        {/if}
      </div>
    {/each}
    {#if proposals > 0}
      <p class="h-else h-else-line" data-home-proposals><span class="h-else-t">{proposalWords(proposals)}</span></p>
    {/if}
    {#if heldRows.length}
      <button class="h-else" onclick={() => fold("held")} aria-expanded={!folded("held")} data-home-head="held">
        <span class="h-chev" class:shut={folded("held")} aria-hidden="true">›</span>
        <span class="h-else-t">{heldWords(heldRows.length)}</span>
        <span class="h-else-n">in the count above</span>
      </button>
      {#if !folded("held")}
        <div class="h-fold" transition:slide={{ duration: ms(240) }}>
        {#each heldRows as row (row.key)}
          {#if row.blocker}
            {@const b = row.blocker}
            {@const k = `${b.project}:${b.id}`}
            <div class="p2-need h-row need" data-need="blocker">
              <div class="nd-who"><i class="nd-dot"></i><span class="h-kind blocker">Blocker</span><span class="nd-title">{row.title}</span></div>
              <p class="nd-sub">{plainLine(row.line)}</p>
              {#if openBlocker === k && blockerViews[k]}
                <div class="h-fold" transition:slide={{ duration: ms(240) }}><BlockerAnswer {ns} project={b.project} blocker={blockerViews[k]!} live={false} onanswered={() => { openBlocker = null; void load(); }} /></div>
              {:else}
                <div class="nd-btns"><button class="p2-a" class:off={blockerReading === k} aria-busy={blockerReading === k} onclick={() => showBlocker(b)}>{blockerReading === k ? "Reading…" : "Answer"}</button></div>
              {/if}
            </div>
          {/if}
        {/each}
        </div>
      {/if}
    {/if}
  </div>
  {/if}

  <!-- 2. Running: C's rail in a glass card; a row opens its detail (mock phone 13). -->
  {#if runCount > 0}
  <div class="h-sec" data-home-section="running" id="p2-running">
    <div class="p2-eb k-live">Running <span class="n">{runCount}</span></div>
    <div class="p2-rc p2-g p2-rail">
      {#each running?.chats ?? [] as c, i (c.chat ?? `new-${i}`)}
        <button class="p2-r" onclick={() => (detail = { kind: "run", c })} style:--d="{i * 0.1}s" data-fly={c.chat ?? undefined} data-fly-tone="live">
          <span class="p2-nd live"></span>
          <span class="p2-rb"><b class="p2-rv k-live">{c.title || "A new chat"}</b><small>{runningLine(c, now, c.chat ? (running?.contexts?.[c.chat] ?? null) : null)}</small></span>
          <span class="p2-ts k-live">{elapsedShort(c.since, now)}</span><P2Icon name="chev" cls="p2-chev" />
        </button>
      {/each}
    </div>
  </div>
  {/if}

  <!-- 3. Done tonight (946's Handled rows inside the window); See all opens the bell's sheet. -->
  {#if doneRows.length > 0}
  <div class="h-sec" data-home-section="done" id="p2-done">
    <div class="p2-eb k-done">{doneWin.label} <span class="n">{doneRows.length}</span><button class="p2-bt" onclick={toggleHandled}>See all</button></div>
    <div class="p2-rc p2-g p2-rail">
      {#snippet doneRow(h: (typeof doneRows)[number], i: number)}
        {@const m = doneMark(h.row.kind)}
        <button class="p2-r" onclick={() => (detail = { kind: "done", h })} style:--d="{i * 0.1}s">
          <span class="p2-nd" class:done={m.tone !== "bad"} class:failed={m.tone === "bad"}>{#if m.tone !== "bad"}<P2Icon name="check" />{/if}</span>
          <span class="p2-rb"><b class="p2-rv {m.tone === 'bad' ? 'k-failed' : 'k-done'}">{h.row.label ?? m.mark}</b><small>{plainLine(h.row.line)}</small></span>
          <span class="p2-ts {m.tone === 'bad' ? 'k-failed' : 'k-done'}">{clock12(Date.parse(h.row.at))}</span><P2Icon name="chev" cls="p2-chev" />
        </button>
      {/snippet}
      {#each doneRuns.slice(0, 3) as run, i (run.key)}
        {#if run.rows.length === 1}
          {@render doneRow(run.rows[0], i)}
        {:else}
          {@const h = run.rows[0]}
          {@const m = doneMark(h.row.kind)}
          {@const open = !!kept.runs["done:" + run.key]}
          <!-- Blocker 2479: a run of identical rows is one row with its count; tapped, it opens to each row. -->
          <button class="p2-r h-run" class:open onclick={() => toggleRun("done:" + run.key)} aria-expanded={open} style:--d="{i * 0.1}s" data-done-run>
            <span class="p2-nd" class:done={m.tone !== "bad"} class:failed={m.tone === "bad"}>{#if m.tone !== "bad"}<P2Icon name="check" />{/if}</span>
            <span class="p2-rb"><b class="p2-rv {m.tone === 'bad' ? 'k-failed' : 'k-done'}">{h.row.label ?? m.mark}</b><small>{plainLine(h.row.line)}</small></span>
            <span class="p2-ts k-need" aria-label="{run.rows.length} times">×{run.rows.length}</span>
            <span class="p2-ts {m.tone === 'bad' ? 'k-failed' : 'k-done'}">{clock12(Date.parse(h.row.at))}</span><P2Icon name="chev" cls="p2-chev h-runchev" />
          </button>
          {#if open}
            <div class="h-fold h-runfold" transition:slide={{ duration: ms(240) }} data-done-fold>
              {#each run.rows as k, j (k.key)}{@render doneRow(k, j)}{/each}
            </div>
          {/if}
        {/if}
      {/each}
    </div>
  </div>
  {/if}

  <!-- 4. Recent chats (mock phone 1): the drawer's Recents, newest four; All chats is the Chats tab. -->
  {#if recent.length > 0}
  <div class="h-sec" data-home-section="recent" id="p2-recent">
    <div class="p2-eb">Recent chats{#if onchats}<button class="p2-bt" onclick={onchats}>All chats</button>{/if}</div>
    <div class="p2-rc p2-g">
      {#each recent.slice(0, 4) as r, i (r.pid + "/" + r.chat.id)}
        <button class="p2-r" onclick={() => onopen(r.chat.id, r.pid || null)} style:--d="{i * 0.08}s" data-fly={r.chat.id} data-fly-tone="rec">
          <span class="p2-pdot p2-h{projectHue(r.pid || 'unfiled')}"></span>
          <span class="p2-rb"><b class="p2-rv k-you">{r.chat.label}</b><small>{r.project ?? "No project"}</small></span>
          <span class="p2-ts">{relWhen(lastActive(r.chat), now)}</span><P2Icon name="chev" cls="p2-chev" />
        </button>
      {/each}
    </div>
  </div>
  {/if}

  <!-- 5. Today's scan, folded as before. -->
  {#if scan}
  <div class="h-sec p2-arrive" class:fil data-home-section="scan">
    {@render head("scan", scan && !scan.today ? "Last scan" : "Today's scan", null, scan ? scanWhen(scan, (ms) => clock12(ms)) : null)}
    {#if !folded("scan")}
      <!-- Item 1175: a fold opens and closes on a slide (none with reduced motion). -->
      <div class="h-fold" transition:slide={{ duration: ms(240) }}>
      {#if !scanLoaded}
        <p class="h-empty">Reading…</p>
      {:else if !scan}
        <p class="h-empty">No scan yet{scanJob ? ` · runs ${scanJob.every_words.replace(/^every day at /, "every day at ")}` : ""}.</p>
      {:else}
        {@const body = scanText(scanBody(scan))}
        {#if scan.skipped}<p class="h-skip">Skipped: {skipWhy(scan.skipped)}. This is the code-only page.</p>{/if}
        <!-- eslint-disable-next-line svelte/no-at-html-tags -->
        <div class="h-scan md">{@html renderMarkdown(body.text, { localImagesAsText: true })}</div>
        {#if home.chat}<div class="h-acts"><button class="h-btn quiet" onclick={() => onopen(home.chat!, home.project)}>Open Home's chat</button></div>{/if}
      {/if}
      </div>
    {/if}
  </div>
  {/if}
  {/if}

  <!-- Item 845: Home's stage (Watching, the brief, Home's tasks, Chat) — kept, below the cards. -->
  <div class="p2-eb">Home's desk</div>
  <HomeStage {client} {home} {scan} needs={total} {fil} bind:this={stageRef} tick={bump} bind:watching bind:where={stageWhere} onopen={(c, p) => onopen(c, p)} {onnote} />

  <!-- 5. Tell Home: the box stays, under everything (item 1048: under Home's stage); none where Home is not set up (1352, 18). -->
  {#if tellShown}
  <div class="h-sec tell" data-home-section="tell">
    <label class="h-tell-label" for="h-tell">Tell Home…</label>
    <textarea id="h-tell" class="p2-g" rows="2" bind:value={tell} oninput={typedTell} placeholder="Check why CI is red in Nightloom" data-home-tell></textarea>
    <div class="h-acts">
      <span class="h-dim h-ellip">{home.chat ? "Goes to today's Home chat" : home.project ? "Starts Home's chat" : feed === null && (loading || problem) ? (loading ? "Reading Home…" : "Home could not be read yet") : "Home is not set up on this host yet"}</span>
      <!-- Item 1050 (his 11:32 PM shot): no Send while Home has nowhere to go; the words stay in the box. -->
      <HapticTap class="p2-a {tellBusy || !tell.trim() || !homeTarget(home) ? 'off' : ''}" disabled={tellBusy || !tell.trim() || !homeTarget(home)} onpress={sendTell}>Send</HapticTap>
    </div>
  </div>
  {/if}
  {#if !ondock}
  <button class="h-row link jobs" onclick={onjobs} data-home-jobs>
    <span class="h-row-top">
      <span class="h-row-title">Jobs</span>
      <span class="h-line h-ellip">{jobsWords(jobs, (ms) => clock12(ms))}</span>
      <span class="h-chev" aria-hidden="true">›</span>
    </span>
  </button>
  {/if}
  <!-- 6. Home on this Mac (808's HomeSources): moved to Settings (mock phone 12); here only without a Settings door. -->
  {#if HomeSources && !onsettings}
    <div class="h-sec" data-home-section="sources">
      {@render head("sources", "Home on this Mac", null)}
      {#if !folded("sources")}<div class="h-fold" transition:slide={{ duration: ms(240) }}><HomeSources {client} /></div>{/if}
    </div>
  {/if}
  <div class="h-foot"></div>
  {#if msg || queued > 0}
    <div class="h-toast" role="status">{msg ?? (queued === 1 ? "1 message held — it goes when its host answers" : `${queued} messages held — they go when their host answers`)}</div>
  {/if}
</section>

<!-- Item 1048 mock phone 4: the bell's sheet — tonight's events on a rail, Mark all seen, Push to this iPhone. -->
{#if kept.handledOpen}
  <!-- Item 1065, Notifications 2 (his pick of round 2): a drop from the bell that unrolls and deals its rows in, as tall
       as they need up to the full screen; swipe a row left to clear it; push is its last card. -->
  <NotifyDrop
    rows={bellRuns.map((run) => {
      const drop = (h: (typeof run.rows)[number]) => {
        const r = h.row;
        const m = doneMark(r.kind);
        return { key: h.key, unseen: h.unseen, label: r.label ?? "A chat", sub: `${m.mark} · ${plainLine(r.line)}`, when: shortWhen(r.at), at: r.at, tone: (m.tone === "ok" ? "ok" : m.tone === "bad" ? "bad" : "need") as "ok" | "bad" | "need", opens: !!r.chat };
      };
      return run.rows.length === 1 ? drop(run.rows[0]) : { ...drop(run.rows[0]), key: run.key, unseen: run.unseen > 0, kids: run.rows.map(drop), open: !!kept.runs[run.key] };
    })}
    unseen={handled.unseen}
    older={handled.more + shown.cleared}
    never={handled.list.length === 0}
    {pushHosts}
    pushFirst={bellPush}
    onmarkone={markOne}
    onmarkall={markSeen}
    onclear={clearRow}
    ontogglerun={toggleRun}
    onopenrow={(key) => {
      const h = handled.list.find((x) => x.key === key);
      if (!h) return;
      markOne(key);
      if (h.row.chat) {
        kept = { ...kept, handledOpen: false };
        saveHomeKept(kept);
        onopen(h.row.chat, h.row.project ?? null);
      }
    }}
    onclose={toggleHandled}
  />
{/if}

<!-- Item 1048 mock phones 13–15: what tapping a row opens, pushed from the right. -->
<!-- Item 1085: each `{@const}` below is a derived of `detail`; a button reads
     its row BEFORE `detail = null`, or the read throws and the tap does nothing. -->
{#if detail}
  <section class="p2-detail p2-pushin" aria-label="Details" data-home-detail={detail.kind} out:fly={{ x: 48, duration: ms(220), opacity: 0 }}>
    <header class="p2-top">
      <button class="p2-gi p2-g" onclick={() => (detail = null)} aria-label="Back"><P2Icon name="back" /></button>
      <span class="p2-t2"></span>
    </header>
    <div class="p2-dpad">
      {#if detail.kind === "run"}
        {@const c = detail.c}
        <span class="p2-chip3 k-live"><span class="p2-nd live"></span>Running · {elapsedShort(c.since, now) || "just started"}</span>
        <h2 class="p2-dh2">{c.title || "A new chat"}</h2>
        <div class="p2-stats p2-g">
          <div><small>Started</small><b>{c.since ? clock12(c.since) : "—"}</b></div>
          <div><small>Context</small><b>{c.chat && running?.contexts?.[c.chat] ? `${Math.round(running.contexts[c.chat] / 1000)}k` : "—"}</b></div>
          <div><small>Waiting</small><b>{c.waiting ?? 0}</b></div>
        </div>
        <p class="p2-quote p2-g">{runningLine(c, now, c.chat ? (running?.contexts?.[c.chat] ?? null) : null)}{c.on_screen ? " · on the Mac's screen" : ""}</p>
        <div class="p2-dact col">
          {#if c.chat}<HapticTap class="p2-a wide" onpress={() => { const id = c.chat!, project = c.project ?? null; detail = null; onopen(id, project); }}>Open chat</HapticTap>
            <HapticTap class="p2-bg p2-g danger" disabled={stopping === c.chat} onpress={() => void stopRun(c.chat!)}>{stopping === c.chat ? "Stopping…" : "Stop"}</HapticTap>{/if}
        </div>
      {:else if detail.kind === "need"}
        {@const row = detail.row}
        {@const req = pendingFor(row.chat)}
        <span class="p2-chip3 k-need"><span class="p2-nd need"></span>Needs you{row.at ? ` · ${ago(row.at)}` : ""}</span>
        <h2 class="p2-dh2">{row.title}</h2>
        {#if req && cardKind(req) === "call"}
          <div class="p2-term"><span class="pr">$</span>{toolSummary(req.name, req.input)}</div>
        {/if}
        <p class="p2-quote p2-g">{plainLine(row.line)}</p>
        <div class="p2-dact col">
          {#if row.kind === "approval" && req && cardKind(req) === "call"}
            {@const standing = standingAllow(req, isSend(req.name), isIncognitoRead(req.name))}
            <HapticTap class="p2-a wide" onpress={() => { const r0 = row; detail = null; void decide(r0, "allow"); }}>Allow once</HapticTap>
            {#if standing}
              <HapticTap class="p2-bg p2-g" onpress={() => { const r0 = row; detail = null; void decide(r0, "always"); }}>Always</HapticTap>
              {#if standing === "connector"}<p class="p2-empty">Always: it runs without asking in every read-only chat, on the Mac and Away. Take it back under Rules.</p>{/if}
            {/if}
            <div class="p2-row2">
              <HapticTap class="p2-bg p2-g danger" onpress={() => { const r0 = row; detail = null; void decide(r0, "deny"); }}>Deny</HapticTap>
              {#if row.chat}<button class="p2-bg p2-g" onclick={() => { const r0 = row; detail = null; onopen(r0.chat!, r0.project); }}>Open chat</button>{/if}
            </div>
          {:else if row.kind === "job" && row.job}
            <!-- Item 1175: a job's detail answers it too (it has no chat to open, so it was a dead end). -->
            {@const j = row.job}
            {#if row.confirm}
              <JobRunConfirm job={j} busy={busyKey === row.key} onanswer={(run) => { const j0 = j; detail = null; void confirmJob(j0, run); }} />
            {:else}
              <JobApproval job={j} busy={busyKey === row.key} onanswer={(how) => { const j0 = j; detail = null; void answerJob(j0, how); }} />
            {/if}
          {/if}
          {#if row.chat && !(row.kind === "approval" && req && cardKind(req) === "call")}
            <button class="p2-a wide" onclick={() => { const r0 = row; detail = null; onopen(r0.chat!, r0.project); }}>{row.kind === "job" ? "Open its chat" : "Open to answer"}</button>
          {/if}
        </div>
      {:else}
        {@const r = detail.h.row}
        {@const m = doneMark(r.kind)}
        <span class="p2-chip3 {m.tone === 'bad' ? 'k-failed' : 'k-done'}"><span class="p2-nd" class:done={m.tone !== "bad"} class:failed={m.tone === "bad"}></span>{m.mark} · {clock12(Date.parse(r.at))}</span>
        <h2 class="p2-dh2">{r.label ?? m.mark}</h2>
        <p class="p2-quote p2-g">{plainLine(r.line)}</p>
        <div class="p2-dact col">
          {#if r.chat}<button class="p2-a wide" onclick={() => { const r0 = r, h = detail?.kind === "done" ? detail.h : null; detail = null; if (h) markOne(h.key); onopen(r0.chat!, r0.project ?? null); }}>Open its chat</button>{/if}
        </div>
      {/if}
    </div>
  </section>
{/if}

<style>
  /* ---- Item 1048: the round-2 Home (mock phones 1–4, 13–15); the shared recipe is phoneR2.css ---- */
  .home.p2-home {
    padding-left: max(14px, env(safe-area-inset-left, 0px));
    padding-right: max(14px, env(safe-area-inset-right, 0px));
    padding-bottom: calc(120px + env(safe-area-inset-bottom, 0px));
  }
  .home.p2-home > * {
    max-width: 760px;
    margin-left: auto;
    margin-right: auto;
  }
  .h-top2 {
    position: sticky;
    top: 0;
    z-index: 3;
    padding: 0;
    margin-bottom: 4px;
    background: linear-gradient(180deg, var(--paper) 70%, transparent);
  }
  .p2-t2.h-title {
    flex: 1;
    font-size: 24px;
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--ink);
    margin: 0;
  }
  .h-sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .p2-home .h-sec {
    margin-top: 0;
    border: 0;
    padding: 0;
  }
  .p2-home .h-resume {
    all: unset;
    box-sizing: border-box;
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    margin: 4px 0 10px;
    padding: 10px 14px;
    border-radius: 16px;
    font-size: 14px;
  }
  .p2-home .h-resume .h-ellip {
    flex: 1;
  }
  .p2-tdot.still {
    animation: none;
    opacity: 0.4;
  }
  .p2-need {
    display: block;
  }
  .p2-need :global(.sc) {
    background: none;
    border: 0;
  }
  .nd-who {
    all: unset;
    box-sizing: border-box;
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    font: 500 11px var(--mono);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .nd-who .h-kind {
    font: inherit;
    color: var(--accent-ink);
    background: none;
    border: 0;
    padding: 0;
  }
  .nd-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-transform: none;
    letter-spacing: 0;
    font: 500 12.5px var(--sans);
    color: var(--ink2);
  }
  .nd-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 8px var(--accent);
    animation: p2-breathe 1.8s ease-in-out infinite;
  }
  .nd-q {
    font-size: 16.5px;
    font-weight: 500;
    line-height: 1.4;
    margin: 10px 0 4px;
    word-break: break-word;
  }
  .nd-sub {
    font-size: 13.5px;
    color: var(--ink2);
    margin: 8px 0 0;
    line-height: 1.45;
  }
  .nd-btns {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 14px;
  }
  .p2-need.allowed > :not(.nd-ok):not(.p2-bk) {
    opacity: 0;
    transition: opacity 180ms;
  }
  .p2-need.allowed {
    border-color: color-mix(in srgb, var(--done) 55%, transparent);
    transition: border-color 220ms;
  }
  .nd-ok {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 0 20px;
    animation: p2-rise 260ms var(--spring) both;
  }
  .nd-ok b {
    display: block;
    font-size: 17px;
    font-weight: 600;
  }
  .nd-ok small {
    font: 12.5px var(--mono);
    color: var(--dim);
  }
  .okmark {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    color: var(--done);
    background: var(--p2-done-soft);
    border: 1px solid color-mix(in srgb, var(--done) 50%, transparent);
    box-shadow: 0 0 14px color-mix(in srgb, var(--done) 30%, transparent);
  }
  .p2-need textarea,
  .tell textarea {
    width: 100%;
    margin-top: 10px;
    padding: 10px 14px;
    border-radius: 16px;
    color: var(--ink);
    font: 15px var(--sans);
    resize: none;
  }
  .p2-scrim {
    position: fixed;
    inset: 0;
    z-index: 50;
    background: rgba(0, 0, 0, 0.35);
  }
  .p2-sheet {
    position: fixed;
    left: 6px;
    right: 6px;
    bottom: 6px;
    top: max(70px, calc(env(safe-area-inset-top, 0px) + 56px));
    z-index: 51;
    display: flex;
    flex-direction: column;
    border-radius: 30px 30px 40px 40px;
    padding: 10px 12px 0;
    background: linear-gradient(180deg, rgba(255, 255, 255, 0.07), rgba(255, 255, 255, 0.01) 30%), color-mix(in srgb, var(--sheet) 96%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 10%, rgba(255, 255, 255, 0.1));
    box-shadow: 0 -12px 40px rgba(0, 0, 0, 0.5);
    /* Item 1065: opens and closes by Svelte transitions (sheetSlide); a short pull springs back. */
    transition: transform 280ms var(--spring);
    max-width: 760px;
    margin: 0 auto;
    box-sizing: border-box;
  }
  .p2-sheet.dragging {
    transition: none;
  }
  .p2-sh-head {
    gap: 10px;
    touch-action: none;
  }
  .p2-grab {
    touch-action: none;
    padding: 6px 0;
    box-sizing: content-box;
    background-clip: content-box;
  }
  .p2-sh-body {
    flex: 1;
    overflow-y: auto;
    padding: 8px 0 30px;
  }
  .pushrow {
    border-radius: 18px;
    margin-bottom: 12px;
  }
  .p2-hrow {
    position: relative;
    display: flex;
    align-items: center;
  }
  .p2-detail {
    position: fixed;
    inset: 0;
    z-index: 45;
    overflow-y: auto;
    background: var(--paper);
    color: var(--ink);
    padding: env(safe-area-inset-top, 0px) max(6px, env(safe-area-inset-right, 0px)) 40px max(6px, env(safe-area-inset-left, 0px));
    box-sizing: border-box;
  }
  .p2-dpad {
    padding: 8px 14px 0;
    max-width: 760px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 12px;
  }
  .p2-dpad > :not(.p2-chip3) {
    align-self: stretch;
  }
  @media (prefers-reduced-motion: reduce) {
    .p2-sheet,
    .p2-scrim,
    .nd-ok {
      animation: none;
    }
  }
  .home {
    position: fixed;
    inset: 0;
    z-index: 6;
    overflow-y: auto;
    overflow-x: hidden;
    -webkit-overflow-scrolling: touch;
    background: var(--paper);
    color: var(--ink);
    padding: env(safe-area-inset-top, 0px) max(14px, env(safe-area-inset-right, 0px)) 0 max(14px, env(safe-area-inset-left, 0px));
    box-sizing: border-box;
  }
  .home * {
    box-sizing: border-box;
  }
  .h-top {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 0 8px;
    background: var(--paper);
    border-bottom: 1px solid var(--line);
    max-width: 760px;
    margin: 0 auto;
  }
  .h-icon {
    flex: none;
    width: 36px;
    height: 36px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--well);
    color: var(--ink);
    font-size: 17px;
  }
  .h-title {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-size: 15px;
    font-weight: 500;
    line-height: 1.3;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    column-gap: 6px;
  }
  .h-name {
    font-size: 20px;
    font-weight: 700;
  }
  .h-dot,
  .h-part {
    color: var(--dim);
  }
  .fil .h-name {
    font-family: var(--mono);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--accent);
  }
  .h-stop,
  .h-asof,
  .h-skip {
    max-width: 760px;
    margin: 8px auto 0;
    font-size: 13px;
    line-height: 1.4;
    color: var(--dim);
    overflow-wrap: anywhere;
  }
  .h-stop,
  .h-skip {
    color: var(--failed, var(--ink));
  }
  .h-resume {
    display: flex;
    width: 100%;
    max-width: 760px;
    margin: 10px auto 0;
    gap: 6px;
    padding: 8px 12px;
    border-radius: 10px;
    border: 1px dashed var(--line);
    background: none;
    color: var(--ink);
    font-size: 14px;
    text-align: left;
  }
  .h-sec {
    max-width: 760px;
    margin: 14px auto 0;
    /* Item 1175: a tile's jump lands its section under the sticky top bar (52 px), not behind it (measured: top 0). */
    scroll-margin-top: 62px;
  }
  .h-head {
    display: flex;
    align-items: baseline;
    gap: 8px;
    width: 100%;
    padding: 6px 0;
    border: none;
    background: none;
    color: var(--ink);
    text-align: left;
    font-size: 16px;
    font-weight: 650;
  }
  .h-head.fil .h-label {
    font-family: var(--mono);
    font-size: 13px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--accent);
  }
  .h-chev {
    display: inline-block;
    color: var(--dim);
    transform: rotate(90deg);
    transition: transform 0.15s;
  }
  .h-chev.shut {
    transform: none;
  }
  /* Blocker 2479: a folded run's chevron turns as its fold opens; its rows sit under it on the rows' own rule. */
  :global(.h-run .h-runchev) {
    transition: transform 0.2s var(--p2-ease);
  }
  :global(.h-run.open .h-runchev) {
    transform: rotate(90deg);
  }
  .h-runfold {
    border-top: 1px solid color-mix(in srgb, var(--line) 75%, transparent);
    background: color-mix(in srgb, var(--well) 45%, transparent);
  }
  @media (prefers-reduced-motion: reduce) {
    :global(.h-run .h-runchev) {
      transition: none;
    }
  }
  .h-count {
    min-width: 20px;
    padding: 0 6px;
    border-radius: 10px;
    background: var(--well);
    color: var(--dim);
    font-size: 12px;
    text-align: center;
  }
  .h-extra {
    margin-left: auto;
    color: var(--dim);
    font-size: 12px;
    font-weight: 400;
    white-space: nowrap;
  }
  /* Item 944: the calm line, and a section's arrival (Jarvis; plain otherwise). */
  .h-calm {
    max-width: 760px;
    margin: 14px auto 6px;
    padding: 0 2px;
    color: var(--dim);
    font-size: 14px;
    line-height: 1.45;
  }
  .h-sec.arrive.fil {
    animation: h-arrive 380ms cubic-bezier(0.2, 0.9, 0.25, 1.05) backwards;
  }
  @keyframes h-arrive {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .h-sec.arrive.fil {
      animation: none;
    }
  }
  /* Item 946: the Handled button and the list it opens downward under the header. */
  .h-hbtn {
    position: relative;
  }
  .h-hbtn.on {
    color: var(--accent);
  }
  .h-hn {
    position: absolute;
    top: -2px;
    right: -4px;
    min-width: 15px;
    height: 15px;
    padding: 0 3px;
    border-radius: 8px;
    background: var(--accent);
    color: #1a1205;
    font: 600 10px/15px var(--mono, ui-monospace, monospace);
    text-align: center;
  }
  .h-handled {
    max-width: 760px;
    margin: 0 auto;
    padding: 6px 0 10px;
    /* Item 947: a long list scrolls inside its own box — 60 rows opened inline buried Needs you a screen-and-a-half down. */
    max-height: min(62vh, 560px);
    overflow-y: auto;
    overscroll-behavior: contain;
    border-bottom: 1px solid var(--line);
    transform-origin: top;
    animation: h-handled-down 220ms cubic-bezier(0.2, 0.9, 0.25, 1.05);
  }
  .h-handled.fil {
    border-bottom-color: color-mix(in srgb, var(--accent) 40%, var(--line));
    box-shadow: 0 10px 18px -14px color-mix(in srgb, var(--accent) 55%, transparent);
  }
  @keyframes h-handled-down {
    from {
      opacity: 0;
      clip-path: inset(0 0 100% 0);
      transform: translateY(-6px);
    }
    to {
      opacity: 1;
      clip-path: inset(0 0 0 0);
      transform: none;
    }
  }
  .h-hhead {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 4px 2px 6px;
  }
  .h-hrow {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .h-hseen {
    flex: none;
    width: 36px;
    height: 36px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: none;
    color: var(--dim);
    font-size: 15px;
  }
  @media (prefers-reduced-motion: reduce) {
    .h-handled {
      animation: none;
    }
  }
  /* Item 995: the proposals' line — words only, nothing to press on the phone. */
  .h-else-line {
    margin: 0;
    cursor: default;
  }
  /* Item 945: Nightshift's held blockers — one quiet line under Needs you. */
  .h-else {
    display: flex;
    align-items: baseline;
    gap: 8px;
    width: 100%;
    padding: 10px 2px 4px;
    border: 0;
    background: none;
    color: var(--dim);
    font: inherit;
    font-size: 13px;
    text-align: left;
  }
  .h-else-n {
    margin-left: auto;
    font-size: 11px;
    opacity: 0.75;
  }
  .h-empty {
    margin: 2px 0 6px 18px;
    color: var(--dim);
    font-size: 14px;
  }
  .h-row {
    display: block;
    width: 100%;
    margin: 6px 0;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid var(--line);
    background: var(--raised, var(--well));
    color: var(--ink);
    text-align: left;
    font: inherit;
  }
  .h-row.need {
    border-color: var(--accent-soft, var(--line));
  }
  .h-row.link:disabled {
    opacity: 0.8;
  }
  .h-row-top {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }
  .h-row-title {
    flex: 1;
    min-width: 0;
    font-weight: 600;
    font-size: 15px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .jobs .h-row-title {
    flex: none;
  }
  .jobs .h-line {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  .h-kind {
    flex: none;
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 6px;
    background: var(--well);
    color: var(--dim);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .h-kind.approval,
  .h-kind.question,
  .h-kind.stuck,
  .h-kind.job,
  .h-kind.blocker {
    background: var(--accent-soft, var(--well));
    color: var(--accent-ink, var(--accent));
  }
  .h-kind.bad {
    color: var(--failed, var(--ink));
  }
  .h-kind.ok {
    color: var(--done, var(--ink));
  }
  .h-kind.run {
    color: var(--live, var(--accent));
  }
  .h-when {
    flex: none;
    font-size: 12px;
    color: var(--dim);
  }
  .h-line {
    display: block;
    margin: 4px 0 0;
    font-size: 14px;
    line-height: 1.4;
    color: var(--dim);
    overflow-wrap: anywhere;
  }
  .h-acts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 8px;
  }
  .h-acts .h-dim {
    flex: 1;
    min-width: 0;
    font-size: 13px;
  }
  .h-btn {
    min-height: 34px;
    padding: 6px 14px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--well);
    color: var(--ink);
    font-size: 14px;
  }
  .h-btn.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--on-accent, #fff);
  }
  .h-btn.quiet {
    background: none;
  }
  .h-btn:disabled {
    opacity: 0.5;
  }
  .h-reply textarea,
  .tell textarea {
    display: block;
    width: 100%;
    margin-top: 8px;
    padding: 8px 10px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--well);
    color: var(--ink);
    font: inherit;
    font-size: 16px;
    resize: vertical;
  }
  .h-scan {
    font-size: 14px;
    line-height: 1.5;
    padding: 4px 12px 2px;
    border-left: 2px solid var(--accent-soft, var(--line));
    overflow-wrap: anywhere;
  }
  .h-scan :global(p),
  .h-scan :global(ul),
  .h-scan :global(ol) {
    margin: 4px 0;
  }
  .h-scan :global(ul),
  .h-scan :global(ol) {
    padding-left: 18px;
  }
  .h-scan :global(pre) {
    overflow-x: auto;
    max-width: 100%;
  }
  .h-scan :global(h1),
  .h-scan :global(h2),
  .h-scan :global(h3) {
    font-size: 15px;
    margin: 8px 0 4px;
  }
  .tell {
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid var(--line);
    background: var(--raised, var(--well));
  }
  .h-tell-label {
    font-weight: 650;
    font-size: 15px;
  }
  .jobs {
    max-width: 760px;
    margin: 10px auto 0;
  }
  .h-dim {
    color: var(--dim);
  }
  .h-ellip {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .h-toast {
    position: fixed;
    left: 50%;
    bottom: calc(16px + env(safe-area-inset-bottom, 0px));
    transform: translateX(-50%);
    z-index: 2;
    max-width: calc(100vw - 32px);
    width: max-content;
    padding: 8px 16px;
    border-radius: 999px;
    background: var(--ink);
    color: var(--paper);
    font-size: 13px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.3);
  }
  .h-foot {
    height: calc(32px + env(safe-area-inset-bottom, 0px));
  }
</style>
