// Moved out of state.svelte.ts by item 641 (pure move; state.svelte.ts re-exports every name it exported).
import { asideSignedOut } from "../replyFooter";
import { limitLine } from "../pickerGroups";
import type { AsideSize } from "../asideFit";
import * as api from "../api";
import { underLog } from "../browse";
import { offReason } from "../engineCaps";
import { noteChatProject } from "../handoff.svelte";
import type { AsideFold, FoldRecord } from "../asideFold";
import { bumpDraft, nextAttachmentId, readDraft, setDraftAttachments, setDraftText, hasDraft, discardDraft, markDelivered } from "../drafts.svelte";
import { keepsBox, offerRewound } from "../rewindDraft.svelte";
import { asideCarryText, asideQuestion, type AsideParent, type AsideQuote } from "../asideQuote";
import { type AsideAnchor, MAX_OPEN_ASIDES, foldTheOldest } from "../asideCard";
import { chatAsideReads, type AsideRead } from "../cache";
import { asideDraftKey, asideLabel, ensureAsideUid, loadAsides, nextAsideId } from "../asides";
import { loadCouncilPrefs, type CouncilPrefs } from "../council";
import * as tabs from "../tabs";
import type { TabContent } from "../tabs";
import { pdfFileName, pdfRoute } from "../attachKinds";
import type { Attachment, AsidePinOut, AsidePinRequest, AsideResult, AsideSendOptions, SessionEvent, TurnEvent } from "../types";
import { chatChoice } from "./connection.svelte";
import { mainReplies, updatesBlock, updatesSince, withUpdates } from "../asideUpdates";
import { branchTurn } from "../asideBranch";
import { carriedExchanges, endedEmpty, possiblyUnheard } from "../asideStopped";
import { deliveredNotice } from "../midTurn";
import { type Segment, app, closeThinking, applyToSegments, chatNameFor } from "../state.svelte";
import { findCall } from "./segments.svelte";
import { applyLiveNotice, contentArrived, subagentSpawnNotice } from "./liveNotices";
import { markRetryStopping } from "../retryLine";
import { limitPauseFrom, type LimitPause } from "../limit";
import { addToast } from "./toasts.svelte";
import { isMiss, lastPrompt, missToastFor } from "../cacheCost";
import { missPrice } from "../cacheRates.svelte";
import { cleanChanges, type AsideChange } from "../asideNotes";
import { addAsideNote, addSharedChange, markAsideTold, takeAsideShared } from "../asideNotes.svelte";
import { pickDocuments } from "../pick";
import { asideTick, scheduleAsideSave } from "../asides.svelte";
import { noteAsidesMovedOff } from "../asideServer.svelte";
import { versionAsideHolders } from "../versions";
// Item 1054: a question of the thread dismissed with its card's X is told to the model with the next follow-up.
import { takeDismissNote } from "../askDismiss.svelte";
import { extractAsk } from "../askTag";
import { asideAskKey } from "../askDismiss";
import { asideStartModel, phoneAsideEnd, phoneAsideStart, tellPhoneAside } from "../asidePhone";
// Item 1287: an aside's turn end schedules its `<continue-later>` and its limit pause as a chat's does.
import { noteAsideTurnEnd } from "./resumes.svelte";

/** Item 1121: asides run on a Claude chat and a ChatGPT chat (`engineCaps`' `asides`), on the same
 *  `ask_aside` command; the API engine still has none. */
function asidesOn(engine: string | null | undefined = app.connection?.engine): boolean {
  return offReason(engine, "asides") === null;
}

/** Item 1274: the thread is a stashed chat's (not the open chat's). */
function inStash(a: Aside): boolean {
  for (const list of asideStash.values()) if (list.includes(a)) return true;
  return false;
}


/** One exchange of the open chat's aside (backlog 081; streamed since
 *  backlog 128; a thread of them since backlog 130) — see `app.aside`. */
export interface AsideTurn {
  /** Tells this exchange's deltas and result from a cancelled or replaced
   *  one's: the backend echoes it on every `aside-delta`. */
  seq: number;
  /** His question as typed — not the framed string the backend gets. */
  question: string;
  /** The answer as it streams (backlog 128): what has arrived so far,
   *  drawn as it lands; equal to `answer` once that is set. */
  partial: string;
  /** The whole answer, once the backend's result is in; null while asking. */
  answer: string | null;
  error: string | null;
  /** × pressed mid-stream: the partial text stays on the card, marked. */
  cancelled: boolean;
  cacheRead: number;
  /** What the question carried from the composer (backlog 283), drawn in
   *  his bubble as the chat's are. In memory with their bytes (a follow-up
   *  sends them again, blocker 960); the store keeps names and kinds only. */
  attachments?: Attachment[];
  /** The model that answered and its tokens (backlog 283), for the reply's
   *  header and footer; absent while asking and on a stored turn. */
  model?: string | null;
  usage?: { input_tokens: number; output_tokens: number; cache_read_tokens?: number };
  /** Until item 675 (2026-11-12) the aside's spend (item 605) — but what
   *  it held was the CLI's `total_cost_usd`, which on an aside's fork is
   *  the **whole chat's** running cost plus the answer's: three easy
   *  answers on a $12 chat read "$40.47". Kept only as a stored turn read
   *  it back; nothing sums it. */
  cost?: number;
  /** What this answer itself added, at API prices (item 675): the CLI's
   *  estimate less the chat's running cost its fork restored. The aside
   *  tab's bar and column sum these; absent while asking, when none came,
   *  and on a turn answered before 675. */
  added?: number;
  /** The newest round's prompt plus output (item 675): what the next
   *  follow-up carries. `usage` sums the answer's rounds, each of which
   *  sends the chat's prefix again. Absent on a turn answered before 675. */
  context?: number;
  /** Item 674: the answer's share of the plan, estimated from `added` at
   *  the fitted rates (`ask_aside`'s `plan_est`); kept by the store. */
  planEst?: { five_hour: number | null; seven_day: number | null; replies: number };
  /** Blocker 2694: the helpers this answer called — its footer's cost chip. */
  helpers?: import("../helperSpend").HelperRun[];
  /** Item 674: the plan's usage limit stopped this answer — the shared
   *  transcript's limit card stands under it, with Continue. ~~In memory
   *  only: after a relaunch the error text stands.~~ Item 1290 (2026-12-15): written with the exchange, so the card
   *  (not a bare "the aside failed") stands after a relaunch. */
  limit?: LimitPause;
  /** Item 674: Continue (was Ask again) was pressed before the window reset — it goes at
   *  this time (ms epoch) while the aside is on screen. In memory only. */
  limitAskAt?: number | null;
  /** Item 1290: on a kept version's first exchange (`versions.tails[k][0]`): the CLI session that held that tail, so
   *  ‹ › back to it pins the thread to it again (a switch used to let every session go). */
  pinSession?: string;
  /** Item 1296: Claude Code refused it because it is signed out — drawn as the chat's signed-out notice (Sign in,
   *  Retry), never the CLI's sentence twice. Kept with the exchange. */
  signedOut?: boolean;
  /** Item 1297d: its stream ended before its result, and why — the chat's "cut off · <why>" footer (a stand-in
   *  "No reply: <why>" when nothing was said). Kept with the exchange. */
  cutOff?: string;
  /** When the answer ended (ISO), for the footer's time. */
  at?: string;
  /** Item 677: when the aside's request went out (ms epoch) and what its
   *  newest round read from cache — an answer that read the chat's cache
   *  restarts the cache's hour (`cacheState`'s `asides`). Absent on a turn
   *  answered before 677, which then moves nothing. */
  readAt?: number;
  roundRead?: number;
  /** Item 1057 (1052's fix 3): the first round's own cache read and write.
   *  A later round reads back what the first wrote, so only the first says
   *  whether the aside found the chat's cache warm or rebuilt it. Absent on
   *  a turn answered before 1057, and when no round reported. */
  firstRead?: number;
  firstWrite?: number;
  /** Item 959: the backend's `marks_chat` — this answer wrote the chat's
   *  prefix on its own model, so a switch of the chat to it is warm. */
  marksChat?: boolean;
  /** Clock when it was asked (backlog 309): the running list's elapsed.
   *  In memory only; a stored turn is never running. */
  startedAt?: number;
  /** How long the answer took (item 639), kept by the store so a stored
   *  turn's "This turn" clock survives a relaunch; `startedAt` is not kept. */
  tookMs?: number;
  /** The turn as the chat's live reply holds it (item 403): its thinking,
   *  calls and text in order, built by the chat's own `applyToSegments`
   *  from `aside-delta` and `aside-turn-event`, so `AssistantMessage`
   *  draws an aside's turn as it draws the chat's — the thinking block's
   *  arrival, the activity rows, the working moon. ~~In memory only; a
   *  stored turn is its text (`partial`)~~ — kept by the store, trimmed,
   *  since item 674 step 6 (`asides.ts` `storeSegs`); a turn stored
   *  before has none and is its text. */
  segments?: Segment[];
  /** Where it stands before it runs (item 404): `queued` while the
   *  chat's own turn holds the agent, `running` once the aside has it.
   *  Item 1265: `held` — a pinned aside of a chat with no finished turn to branch from yet. */
  phase?: "queued" | "running" | "held";
  /** Item 1265: asked pinned (a Claude Code aside, its own session) — it never waits on the chat's turn or on
   *  another aside. In memory only; a stored turn is never asking. */
  pinned?: boolean;
  /** Item 1265: what a pinned answer read — `chat`: its first question forked the chat's tip, so it refreshed the
   *  chat's cache; `own`: the thread's own session (or a parent aside's), which leaves the chat's cache alone.
   *  Absent on an unpinned answer (as before 1265). Written with the thread. */
  pinRead?: "chat" | "own";
  /** Item 1265: the labelled main-chat updates he added to this message (sent before his words). Written with the
   *  thread, so a re-made thread carries them again in order. */
  updates?: string;
  /** When anything of it last arrived (item 404): the stalled notice
   *  counts from here (`asideWait`). */
  heardAt?: number;
  /** Item 775: the files this answer changed (its edit calls, and what a
   *  shell command moved), and the name its note to the main chat goes by
   *  (`asideNotes.svelte.ts`) — the thread's line says whether the main
   *  chat has heard yet. Written with the thread. */
  changes?: AsideChange[];
  noteId?: string;
  /** Item 1056 (blocker 2392): asked with Council — the seats' blocks and the council's record (`<council-seat …>`,
   *  `<council>`), drawn after the chair's answer as a chat's council turn draws them; written with the thread. The
   *  chair's answer alone stays `answer`, which is what a follow-up carries. */
  council?: string[];
  /** Item 1044, phase 2: asked on the away server — that exchange's id there, so the pull's fold
   *  (`asideAway.ts`) takes it once. */
  awayId?: string;
  /** Item 1192c: the chat's ‹ n/N › in an aside — this exchange's other versions (an Edit or Ask again in place
   *  kept what it replaced), each the exchange at this place and the ones after it then. `n` (1-based) is the
   *  shown one's place among all `tails.length + 1`, oldest first. On the first exchange of the shown tail only. */
  versions?: { tails: AsideTurn[][]; n: number };
  /** Item 1192c: the ChatGPT plan-limit line when that limit stopped this exchange (a ChatGPT chat's aside). */
  planLimit?: string;
  /** Item 1192d: the images its tool calls returned, by call id — kept from the stream (the fork writes no session
   *  file); the aside's tool rows draw them (`seedToolImages`). In memory, as `planLimit`: the store's size cap. */
  toolImages?: Record<string, { images: { media_type: string; data: string }[]; skipped: number }>;
}

/** A moved card's place (item 734), in the chat column's px — `asideMove.ts`. */
export interface AsideMoved {
  left: number;
  top: number;
  width: number;
  from: "passage" | "column";
}

/** The open chat's aside (backlog 081, the passage form backlog 107) — see
 *  `app.aside`. */
export interface Aside {
  /** The thread's own id (backlog 176): several are open at once, and a
   *  tab or the side panel shows the one it names. Per window. */
  id: number;
  /** Folded to its head row (blocker 318): past `MAX_OPEN_ASIDES` open
   *  cards the oldest fold; a click on the strip opens it again. */
  folded?: boolean;
  /** Minimized by his click (item 735, blocker 2008): the card in the
   *  main chat is one small line — its first words — until he clicks it
   *  open again, in the same place. Unlike `folded` (the crowd rule's),
   *  his to set; written with the thread, so a chat switch and a relaunch
   *  keep it. */
  minimized?: boolean;
  /** An answer landed while minimized (item 735): the line carries a dot
   *  until he opens it. Written with the thread. */
  newReply?: boolean;
  /** The highlighted passage the thread is about, if any. */
  quote: AsideQuote | null;
  /** Opened from a selection and not yet asked: the card is the question box. */
  draft: boolean;
  /** The exchanges in order; the last one is the live one. Empty only
   *  while a draft. */
  turns: AsideTurn[];
  /** Where the passage is in the transcript (backlog 141): the floating
   *  card opens under it and the text stays marked. Null for a composer
   *  aside, which has no passage; the card then sits above the composer
   *  (blocker 225). */
  anchor: AsideAnchor | null;
  /** Item 1359: a composer aside's branch point — the log index of the chat's turn it was first asked after (its
   *  last finished reply then), so its card is drawn under that turn in every state, not at the chat's foot
   *  (`asideBranch.ts`). Absent for a passage aside (its `anchor` is its place) and for one asked in an empty chat.
   *  Written with the thread. */
  branch?: number | null;
  /** ~~Where he moved the floating card, in window px (backlog 156): kept
   *  while the thread is open, never saved — a relaunch puts the card back
   *  under its passage.~~ (struck 2026-11-16, item 734: in window px the
   *  card was fixed to the screen and stopped scrolling with the chat.)
   *  Where he moved the card, in the chat column's own px (item 734), so it
   *  scrolls with the text as an unmoved card does: `left` from the
   *  column's left edge; `top` from the passage's top when `from` is
   *  "passage" (it follows its passage through reflows and turns drawn
   *  above), else from the column's content top. Written with the thread,
   *  so a chat switch and a relaunch keep it (`asides.ts`). Absent or
   *  null: the card is at its home. See `asideMove.ts`. */
  moved?: AsideMoved | null;
  /** Item 1055: the size he gave the floating card by an edge or a corner, in CSS px (`asideFit.ts`); written with
   *  the thread, so a chat switch and a relaunch keep it. Absent or null: sized by its content up to its room. */
  size?: AsideSize | null;
  /** Item 1205: the thread's length right after a rewind (or the newest exchange's Remove) took exchanges out:
   *  while it still has that many, the question its last answer ended on is not the live card nor waiting on him
   *  (`asidePendingAsk`) — his rewound question is back in its box. A new exchange, an Undo or a sync changes the
   *  length and lifts it. Written with the thread (`asides.ts`). */
  rewoundAt?: number;
  /** Text typed in the thread's box and not yet sent (backlog 228): the
   *  question in a draft's box, or the follow-up under an answered
   *  thread — the two never show at once. Kept here, not in the card, so
   *  a chat switch, a closed tab or a relaunch does not lose it
   *  (`asides.ts` writes it); a close with text in it asks first
   *  (`requestDismissAside`). */
  unsent?: string;
  /** The name he gave the thread (item 265), written with it by
   *  `asides.ts`; absent when unnamed (`asideLabel` then calls it by its
   *  first question). Set through `renameAside` (`asides.svelte.ts`). */
  name?: string;
  /** *Fold into thread* under way (nightshift backlog 282): the picker,
   *  the running turn, or the summary to review — written with the thread
   *  by `asides.ts`, so closing the card or a relaunch keeps the text. */
  fold?: AsideFold;
  /** Each time this aside was folded into a thread's log.md (282), for
   *  the "already folded at …" warning. */
  foldedInto?: FoldRecord[];
  /** A stable name for the thread (backlog 283), written with it: the key
   *  its composer's chips and held messages live under in the drafts store
   *  (`asideDraftKey`), which must outlive a relaunch, as `id` does not. */
  uid?: string;
  /** His model / effort for this aside (backlog 283), picked in its
   *  composer; absent or null is the chat's own. */
  model?: string | null;
  effort?: string | null;
  /** Item 1056 (blocker 2392): "Fork helpers from here" on this aside — the exchange (index into `turns`) a
   *  checkpoint helper it starts forks from: the chat, then this thread up to the end of that exchange. Absent or
   *  null: from its newest exchange (the whole thread, as the question carries it). Written with the thread. */
  forkAt?: number | null;
  /** Item 1044, phase 2: the away server's key for this thread, when the phone asked in it there. */
  away?: string;
  /** Item 1056 (blocker 2392): the aside's own predicted next prompt — its box's ghost line, from its newest
   *  answer (`ask_aside`'s `suggestion`), as the chat's box shows the chat's. In memory only, as the chat's is;
   *  cleared by a send in the aside, Tab (taken) or Esc. */
  suggestion?: string | null;
  /** Item 1220: asked from inside another aside (an aside of an aside) — the asides it branches from, as they stood
   *  when it was asked; every question it sends carries them first (`asideCarryText`). Written with the thread. */
  parent?: AsideParent | null;
  /** Item 1265: a pinned (Claude Code) aside's own place — its saved CLI session, where it branched, the main
   *  chat's context there, and how many main replies it has seen (`sync`: the count at the branch, or when he last
   *  added updates). Written with the thread. */
  cli?: AsideCli;
  /** Item 1265: "add main chat updates" ticked for the message he is about to send — off by default, cleared by
   *  each send. In memory only. */
  addUpdates?: boolean;
}

/** Item 1265: a pinned aside's place (`Aside.cli`). */
export interface AsideCli {
  /** Its own CLI session, from its last answer's `pin.session`. */
  session?: string;
  /** The session it branched from (the chat's, or a parent aside's) and the message it branched at. */
  baseSession?: string;
  baseAt?: string;
  /** The main chat's prompt context where it branched (for the cost record). */
  baseTokens?: number;
  /** How many finished main-chat replies are in its context (`asideUpdates.ts`). */
  sync?: number;
  /** Opened while a main turn ran: branched at the main chat's last finished reply. */
  midTurn?: boolean;
}

/** Item 1265: asides of a Claude Code chat are pinned; ChatGPT and Gemini asides keep the old path.
 *  Item 1274: the aside's own chat's engine (`engine`), not the open chat's, when the caller has it. */
export function asidePinOn(engine: string | null | undefined = app.connection?.engine): boolean {
  return engine === "claude-code";
}

/**
 * Item 1274 (his words, 2026-12-14: "why the fcuk would the main chat have to be 'open' for this to send in either the
 * pining assides or normal???"): an aside sends from its own chat, whatever chat is open. Where a thread lives: the open
 * chat when it is among the open chat's threads, else the chat whose stash holds it; null for New chat's.
 */
export function asideChatOf(a: Aside | null): string | null {
  if (!a) return null;
  if (app.asides.includes(a)) return app.activeSessionId;
  return [...asideStash].find(([, list]) => list.includes(a))?.[0] ?? null;
}

/** Item 1274: what an aside's send needs of its own chat — never read from whichever chat is open. */
export interface AsideHost {
  chat: string | null;
  /** That chat is the open one (its events and connection are in memory). */
  open: boolean;
  /** Its project (`chatHome`); undefined when not known in this launch. */
  project: string | null | undefined;
  /** Its engine: the open chat's connection, else the engine its last connect recorded (`chatChoice`). */
  engine: string | null | undefined;
}

/** Item 1274: the aside's chat and what is known of it without a read. `named`: the chat a box was opened for. */
export function asideHost(a: Aside | null, named: string | null = null): AsideHost {
  const chat = named ?? asideChatOf(a);
  const open = chat === app.activeSessionId;
  if (open) return { chat, open, project: app.project?.id ?? null, engine: app.connection?.engine };
  const choice = chat ? chatChoice.choices.chats[chat] : undefined;
  const home = chat ? chatHome.get(chat) : undefined;
  return {
    chat,
    open,
    project: home ? home.project : undefined,
    engine: choice?.engine ?? chatChoice.choices.default?.engine ?? app.connection?.engine,
  };
}

/** Item 1274: the aside's chat's events and whether its turn runs — the open chat's from memory, a running one off
 *  screen from its live record, else its log read now (empty when it cannot be read: no updates are offered then). */
export async function asideHostEvents(h: AsideHost): Promise<{ events: SessionEvent[]; busy: boolean }> {
  if (h.open || !h.chat) return { events: app.events, busy: app.busy };
  const bg = app.background[h.chat];
  // Item 1334 (review): a record sent off screen whose log was never read is the message alone — read the log now.
  if (bg?.logPending) {
    try {
      return { events: underLog(await api.peekSession(h.chat), bg.events), busy: bg.live !== null };
    } catch {
      // not readable here: the record as it stands
    }
  }
  if (bg) return { events: bg.events, busy: bg.live !== null };
  const kept = app.paneLogs[h.chat];
  if (kept) return { events: kept, busy: false };
  try {
    return { events: await api.transcript(false, h.chat), busy: false };
  } catch {
    return { events: [], busy: false };
  }
}

/** Item 1265: the thread's saved session no longer matches its exchanges (a rewind, an edit, a version switch, a
 *  removed exchange): it is let go — the base stays — so the next question re-forks where it branched and carries
 *  the thread as text once. Returns the session let go. */
export function forgetAsideSession(a: Aside, gone?: readonly AsideTurn[]): string | null {
  // Item 1295: exchanges that never reached the session (refused before it ran — "Not sent — …") are not in it:
  // removing only those keeps it. A refused Continue, then asked again, re-forked his PoC 7 thread from its branch.
  if (gone && gone.length > 0 && gone.every(neverReachedSession)) return null;
  const s = a.cli?.session ?? null;
  if (s && a.cli) delete a.cli.session;
  return s;
}

/** Item 1295: an exchange the backend refused before its CLI ran — an error, nothing streamed or answered, no usage,
 *  not stopped by him (a stopped one may have reached the session). */
export function neverReachedSession(t: AsideTurn): boolean {
  // Item 1296: refused at sign-in. Measured 2026-12-15 4:26 PM: the CLI did write his question and its failure line
  // to the session (5cde5bca), but no answer — the thread's place is kept; Retry asks again on it.
  if (asideSignedOut(t)) return true;
  return t.error !== null && !t.cancelled && t.answer === null && !t.partial.trim() && !t.usage && t.added == null;
}

/** Item 1265: what `runAside` sends and keeps for a pinned question. */
export interface PinSend {
  req: AsidePinRequest;
  /** The thread's first question. */
  first: boolean;
  /** Main replies added to this message. */
  updates: number;
  /** The main chat's finished-reply count and prompt context at the send. */
  count: number;
  tokens: number;
}

/** The aside's live exchange — the last turn while it is still asking. */
export function asideAsking(a: Aside | null): AsideTurn | null {
  const t = a?.turns[a.turns.length - 1] ?? null;
  return t && t.answer === null && t.error === null && !t.cancelled ? t : null;
}

/**
 * Whether a chat's aside thread is showing in a tab of its own (backlog
 * 130 part 2) or in the side panel (backlog 141 pass 2): the transcript
 * hides its card while one is, and shows it again when the tab or the
 * panel closes — the thread itself never moves (blocker 194).
 */
export function asideInTab(session: string | null, thread?: number): boolean {
  if (session === null) return false;
  // Several threads per chat (backlog 176): with `thread`, only that
  // thread's tab or panel counts; a tab or panel naming no thread shows
  // the chat's front one.
  const front = asideOf(session)?.id;
  const shows = (named: number | null | undefined) => thread === undefined || (named ?? front) === thread;
  if (app.asidePanel === session && shows(app.asidePanelThread)) return true;
  return tabs
    .allTabs(app.tabs)
    .some((t) => t.content.kind === "aside" && t.content.session === session && shows(asideTabThread(t.content)));
}

/** The thread an aside tab names (backlog 176); absent on a tab made
 *  before threads had ids. Read loosely so `tabs.ts` may name it or not. */
export function asideTabThread(content: TabContent): number | undefined {
  const t = (content as { thread?: unknown }).thread;
  return typeof t === "number" ? t : undefined;
}

/**
 * Every answered aside's read of the chat's cache (item 677), for
 * `cacheState`: an aside is a fork of the chat on its cache, so one that
 * read it refreshed it. ~~A cancelled or failed turn, and one answered
 * before 677, gives none.~~ Item 786 (2026-11-17): a stopped one counts
 * when its read arrived — measured, a stopped aside had read the whole
 * prefix before its first word (`cache.ts` `stoppedUnsure`'s note). A
 * failed turn, a stop before any read, and one answered before 677 give none.
 */
export function asideReads(session: string | null | undefined, chatModel?: string | null): AsideRead[] {
  if (!session) return [];
  // Item 933: with the chat's model, only the asides on it (`chatAsideReads`).
  return chatAsideReads(asidesOf(session), chatModel);
}

/** A chat's aside threads, oldest first: the open chat's cards, or a
 *  stashed chat's list (backlog 176). */
export function asidesOf(session: string): Aside[] {
  if (session === app.activeSessionId) return app.asides;
  return asideStash.get(session) ?? [];
}

/**
 * The aside thread a tab shows: the open chat's card, or the stashed
 * thread of a chat that is not open (read-only there — the backend forks
 * the open chat, so a follow-up needs the chat in front).
 */
export function asideOf(session: string, thread?: number | null): Aside | null {
  const list = asidesOf(session);
  // Since backlog 176: the thread named, else the chat's front (newest).
  if (thread !== undefined && thread !== null) return list.find((a) => a.id === thread) ?? null;
  return list[list.length - 1] ?? null;
}

/**
 * Ask a side question of the open chat without adding to it (backlog 081):
 * the answer comes from the chat's context off its warm cache, and neither
 * the question nor the answer is in the log or the CLI's session. ~~One at
 * a time~~ — several threads may be open since backlog 176 (2026-09-23),
 * each its own card; the backend's lock still lets **one ask at a time**
 * (blocker 317's default), so a second question waits, its card marked
 * (`asideWaiting`), and a running turn is waited for as before.
 *
 * `draft` is the card's own draft thread when a passage's question box
 * asks: that thread becomes the asked one, in place. Without it a quote
 * opens a new card.
 */
let asideSeq = 0;
/**
 * What the aside's composer sends besides the words (backlog 283): the
 * chips — kept on the exchange, so his bubble shows them as the chat's
 * do — and the thread's own model / effort, absent for the chat's.
 */
export interface AsideAsk {
  attachments?: Attachment[];
  /** Item 1056 (blocker 2392): ask it of a council — the seats answer it from the chat's cache plus this thread's
   *  exchanges (the words sent), the aside's fork chairs. */
  council?: CouncilPrefs | null;
  /** Where a new card about `quote` opens (item 694): the message box's
   *  held passage brings the anchor the pill's Ask aside would have. */
  anchor?: AsideAnchor | null;
  /** Item 1220: asked from inside this aside (its box's Ask aside) — a new aside that starts from its context: the
   *  chat, then this aside's passage and exchanges (`asideParentOf`). */
  parent?: Aside | null;
  /** Item 1220: told the new thread as soon as it opens (before its answer), so the asker can show it. */
  onOpen?: (a: Aside) => void;
  /** Item 1274: told once the new exchange is on its thread (after its chat's log is read when that chat is not the
   *  open one) — Ask again keeps the replaced exchanges as a version then. */
  onPlaced?: () => void;
}

/** Item 1220: what a branch of `p` carries — `p`'s own line (any depth), then `p` as it stands now: its passage and
 *  its answered exchanges. A snapshot: the branch's context stays what he branched from. Pure; exported for the suite. */
export function asideParentOf(p: Pick<Aside, "uid" | "name" | "quote" | "turns" | "parent">): AsideParent {
  // Item 1272: a stopped exchange with no text keeps its question in what the branch carries.
  const turns = carriedExchanges(p.turns, ATTACHMENTS_ONLY);
  const label = asideLabel(p, 60);
  const out: AsideParent = { label, chain: [...(p.parent?.chain ?? []).map((c) => ({ ...c, turns: [...c.turns] })), { label, quote: p.quote ? { ...p.quote } : null, turns }] };
  if (p.uid) out.uid = p.uid;
  return out;
}

/**
 * Item 1299b: the thread a plain question from the composer (no passage, no draft, no parent) continues — the newest
 * composer thread (no passage, not a draft) when it has an answer and is not asking; else null, and a new card opens.
 * One rule for `askAside` and the phone's aside with no thread named (`runAsideOp`), which gates the thread it picks.
 */
export function composerAsideThread(): Aside | null {
  const on = [...app.asides].reverse().find((a) => a.quote === null && !a.draft) ?? null;
  return on && !asideAsking(on) && on.turns.some((t) => t.partial.trim()) ? on : null;
}

export async function askAside(
  question: string,
  quote: AsideQuote | null = null,
  draft: Aside | null = null,
  ask: AsideAsk = {},
): Promise<void> {
  const q = question.trim();
  const chips = ask.attachments ?? [];
  // Item 1274: a thread's own draft asks from its own chat, open or not (a stashed chat's pinned tab, its card).
  const own = draft && draft.draft && (app.asides.includes(draft) || inStash(draft)) ? draft : null;
  // A new card opens on the open chat; a draft's chat is its own.
  const host = own ? asideHost(own) : asideHost(null, app.activeSessionId);
  if ((!q && !quote && chips.length === 0) || !asidesOn(host.engine)) return;
  // Item 1220: from inside an aside — its context (the chat, then the aside) is the new one's.
  const parent = !own && ask.parent ? asideParentOf(ask.parent) : null;
  // From the composer, with an answered thread on the card (backlog 137,
  // blocker 201): the question continues that thread rather than
  // replacing it — the thread is written nowhere else. With several open
  // (backlog 176, blocker 319): the newest composer thread, the one with
  // no passage; a passage's thread is about its passage, not this. Not
  // when a thread's own composer asks (283): its draft is the thread.
  const on = !own && !parent && !quote && q ? composerAsideThread() : null;
  if (on) {
    await followUpAside(q, on, ask);
    return;
  }
  // About a passage (backlog 107): the highlighted text rides inside the
  // one string the backend takes, framed as a selection and quoted
  // exactly (`asideQuestion`); the card keeps his words and the quote
  // apart. The backend is 081's, untouched.
  const words = q || ATTACHMENTS_ONLY;
  const from = own?.parent ?? parent;
  // Item 1292: what other chats of its project changed that its chat had not heard (the fork never knew) — at the
  // end, on the wire only; marked heard by the thread once it exists.
  const others = takeAsideShared(host.chat, hostProject(host), null, Date.now());
  const sharedNote = others ? `\n\n${others.text}` : "";
  const carried = (from ? asideCarryText({ quote, parent: from }, [], words) : quote ? asideQuestion(quote, words) : words) + sharedNote;
  const seq = ++asideSeq;
  const turn: AsideTurn = { seq, question: q, partial: "", answer: null, error: null, cancelled: false, cacheRead: 0, startedAt: Date.now() };
  // Item 1265: a Claude Code aside is pinned where it branches — the chat's last finished reply, or (item 1220) the
  // parent aside's own session; then its words alone go (the parent's carry only when that session is gone).
  let pin: PinSend | null = null;
  let sent = carried;
  // Item 1274: the aside's own chat's log, never the open one's (in memory when it is the open one).
  const hev = asidePinOn(host.engine) ? (host.open ? { events: app.events, busy: app.busy } : await asideHostEvents(host)) : null;
  if (hev) {
    turn.pinned = true;
    const replies = mainReplies(hev.events, hev.busy);
    const tokens = lastPrompt(hev.events);
    const base = own?.cli?.baseSession ?? ask.parent?.cli?.session ?? undefined;
    const bare = (quote ? asideQuestion(quote, words) : words) + sharedNote;
    sent = from && !base ? carried : bare;
    const req: AsidePinRequest = { main_tokens: tokens, base_tokens: tokens };
    if (base) req.base_session = base;
    if (from) req.carry = carried;
    pin = { req, first: true, updates: 0, count: replies.length, tokens };
  }
  if (chips.length > 0) turn.attachments = chips.map((c) => ({ ...c }));
  // ~~A running exchange is replaced (one at a time): cancelled on the
  // backend~~ — nothing is replaced since backlog 176: the other cards
  // keep their threads, and a running one runs on.
  let thread: Aside;
  if (own) {
    // The card's draft (backlog 141): asked under its passage, in place.
    own.quote = quote;
    own.draft = false;
    own.turns.push(turn);
    thread = own;
    ask.onPlaced?.();
  } else {
    thread = openAsideThread({ id: nextAsideId(), quote, draft: false, turns: [turn], anchor: quote ? (ask.anchor ?? null) : null });
    if (parent) thread.parent = parent;
    // Item 1265: an aside of an aside starts where its parent stands — its session, its main-chat mark.
    if (ask.parent?.cli?.session) thread.cli = branchCli(ask.parent);
    ask.onOpen?.(thread);
  }
  // Item 1359: a composer thread's first question fixes where it branched, so its card stays under that turn.
  if (!thread.quote && !thread.anchor && thread.branch == null) {
    const at = hev ?? (host.open ? { events: app.events, busy: app.busy } : null);
    const b = at ? branchTurn(at.events, at.busy) : null;
    if (b !== null) thread.branch = b;
  }
  if (pin) {
    const cli = (thread.cli ??= {});
    // From the chat: it has seen every finished reply; from a parent aside: what the parent had seen.
    if (!pin.req.base_session) {
      cli.sync = pin.count;
      cli.baseTokens = pin.tokens;
    } else if (cli.baseTokens != null) pin.req.base_tokens = cli.baseTokens;
  }
  if (others) {
    ensureAsideUid(thread);
    if (thread.uid) markAsideTold(thread.uid, others.ids);
  }
  try {
    await runAside(turn, sent, thread, chips, ask.council ?? null, pin, host);
  } catch (e) {
    if (others && thread.uid) markAsideTold(thread.uid, others.ids, false);
    throw e;
  }
}

/** Item 1292: a chat's project for its asides' strip — its known home, else the open project's for the open chat. */
export function asideChatProject(chat: string): string | null {
  const h = chatHome.get(chat);
  if (h) return h.project;
  return chat === app.activeSessionId ? (app.project?.id ?? null) : null;
}

/** Item 1292: an aside's chat's project — its own when known, else the open one's for the open chat. */
function hostProject(host: AsideHost): string | null {
  return (host.project ?? (host.open ? app.project?.id : null)) ?? null;
}

/** Item 1265: a branch of `p` starts from `p`'s own session and has seen what `p` had seen of the main chat. */
function branchCli(p: Aside): AsideCli {
  const out: AsideCli = {};
  if (p.cli?.session) out.baseSession = p.cli.session;
  if (p.cli?.sync != null) out.sync = p.cli.sync;
  const ctx = [...p.turns].reverse().find((t) => typeof t.context === "number")?.context;
  out.baseTokens = ctx ?? p.cli?.baseTokens;
  return out;
}

/**
 * Item 1056 (blocker 2392): "Fork helpers from here" on an aside — exchange `i` is where the helpers it starts fork
 * from. An unanswered exchange is no point to fork from (false). Kept with the thread; the next question carries it.
 */
export function forkAsideAt(a: Aside, i: number): boolean {
  const t = a.turns[i];
  if (!t || !t.partial.trim() || (t.answer === null && !t.cancelled && t.error === null)) return false;
  a.forkAt = i;
  scheduleAsideSave();
  addToast("Helpers this aside starts fork from here: the chat, then this aside up to this exchange.");
  return true;
}

/** Item 1056: what a checkpoint helper an aside starts carries in front of its task — the thread up to its fork
 *  point (`forkAt`, clamped to what is there; absent, the whole thread), framed as `asideFollowUp` frames a
 *  follow-up. Null with nothing answered yet. Pure; exported for the suite. */
export function asideForkCarry(a: Pick<Aside, "turns" | "quote" | "forkAt">): string | null {
  const last = a.turns.length - 1;
  const at = a.forkAt == null ? last : Math.min(a.forkAt, last);
  // Item 1272: a stopped exchange with no text keeps its question.
  const prior = carriedExchanges(a.turns.slice(0, at + 1), ATTACHMENTS_ONLY);
  if (prior.length === 0) return null;
  const head =
    "Before your task: you start from the chat above and a side conversation (an aside) held beside it, up to the point the user picked. The aside so far:";
  const passage = a.quote ? `\n\nThe aside is about this passage of the chat:\n\n> ${a.quote.text.split("\n").join("\n> ")}` : "";
  const turns = prior.map((p, i) => `Question ${i + 1}: ${p.question}\n\nAnswer ${i + 1}: ${p.answer}`).join("\n\n");
  return `${head}${passage}\n\n${turns}\n\nYour task follows.`;
}

/** The words sent for a question that is chips alone (backlog 283): the
 *  CLI takes no empty prompt. His bubble shows the chips, not this. */
export const ATTACHMENTS_ONLY = "(The user sent only the attachments above.)";

/** A new card for the open chat (backlog 176): appended, the newest, and
 *  the oldest folded past `MAX_OPEN_ASIDES` (blocker 318). */
function openAsideThread(a: Aside): Aside {
  // Its drafts-store name (backlog 283), before anything keys by it.
  ensureAsideUid(a);
  app.asides.push(a);
  const live = app.asides[app.asides.length - 1]!;
  foldCrowd(live);
  syncFrontAside();
  return live;
}

/** Fold the oldest open cards past the cap, never `keep` (blocker 318). */
function foldCrowd(keep: Aside | null): void {
  const list = app.asides;
  const idx = keep ? list.indexOf(keep) : -1;
  // Item 735: a minimized card takes no room, so it is not one of the open.
  for (const i of foldTheOldest(list.map((a) => a.folded === true || a.minimized === true), idx < 0 ? null : idx, MAX_OPEN_ASIDES)) {
    list[i]!.folded = true;
  }
}

/** A folded card's strip clicked (blocker 318): open, and the oldest other
 *  open card folds if that makes one too many. */
export function unfoldAside(a: Aside): void {
  a.folded = false;
  foldCrowd(a);
}

/** Item 735: his minimize click — the card becomes one line in place.
 *  Nothing in it is dropped: the box's text lives in the drafts store and
 *  the thread itself, not in the card. */
export function minimizeAside(a: Aside): void {
  a.minimized = true;
}

/** Item 735: the line clicked — the card opens again where it was, the
 *  new-reply dot cleared; the oldest other open card folds if that makes
 *  one too many (blocker 318's rule). */
export function expandAside(a: Aside): void {
  a.minimized = false;
  a.newReply = false;
  a.folded = false;
  foldCrowd(a);
}

/** Item 735: an answer (or its error) landed on the turn `seq`: a
 *  minimized thread's line gets its dot — in the open chat or a stashed
 *  one. */
export function noteAsideReply(seq: number): void {
  const lists = [app.asides, ...asideStash.values()];
  for (const list of lists) {
    const a = list.find((x) => x.turns.some((t) => t.seq === seq));
    if (a) {
      if (a.minimized) a.newReply = true;
      return;
    }
  }
}

/** `app.aside`, the front thread, kept equal to the newest of `app.asides`
 *  (backlog 176) for what still reads one card. */
function syncFrontAside(): void {
  app.aside = app.asides[app.asides.length - 1] ?? null;
}

/**
 * Whether the thread's live exchange is waiting for another aside to
 * finish (backlog 176, blocker 317): the backend answers one aside at a
 * time, in the order asked, so an exchange is waiting while an earlier
 * one — on any card, in any chat — is still asking.
 */
export function asideWaiting(a: Aside | null): boolean {
  const t = asideAsking(a);
  // Item 1265: a pinned aside runs on its own session — it waits on no other aside (nor holds one up).
  if (!t || t.pinned) return false;
  const all = [...app.asides, ...[...asideStash.values()].flat()];
  return all.some((b) => {
    const u = asideAsking(b);
    return u !== null && !u.pinned && u.seq < t.seq;
  });
}

/**
 * Run one exchange of the aside to its end (backlog 128): the deltas land
 * through the `aside-delta` listener in `init` while this awaits the
 * result; the result's text then stands in for the partial, so the card
 * shows the whole answer even where a delta was lost. A turn cancelled
 * from the card keeps its partial text and ignores the late result.
 */
async function runAside(
  turn: AsideTurn,
  sent: string,
  thread: Aside | null = null,
  chips: Attachment[] = [],
  council: CouncilPrefs | null = null,
  pin: PinSend | null = null,
  host: AsideHost | null = null,
): Promise<void> {
  const live = () => findAsideTurn(turn.seq);
  // Item 1228: the phone sees every aside of the chat, the Mac's own too — its start here, its end below.
  // Item 1274: the aside's own chat, whatever is open.
  const chat = host ? host.chat : app.activeSessionId;
  const told = chat && thread ? { chat, thread: thread.id } : null;
  // Item 1297a: with the model it asks with, so the phone's live head names the aside's, not the chat's.
  if (told) tellPhoneAside(phoneAsideStart(told.chat, told.thread, turn, asideStartModel(thread, turn.seq)));
  // Item 1134: a restart (`joinAsideAsking`) asks again as this was asked.
  if (council) askedCouncil.set(turn.seq, council);
  asideRuns.add(turn.seq);
  try {
    await runAsideInner(turn, sent, thread, chips, council, live, pin, host);
  } finally {
    asideRuns.delete(turn.seq);
    delete asideStops[turn.seq];
    askedCouncil.delete(turn.seq);
    if (told) tellPhoneAside(phoneAsideEnd(told.chat, told.thread, turn.seq, live()));
  }
}

async function runAsideInner(
  turn: AsideTurn,
  sent: string,
  thread: Aside | null,
  chips: Attachment[],
  council: CouncilPrefs | null,
  live: () => AsideTurn | null,
  pin: PinSend | null = null,
  host: AsideHost | null = null,
): Promise<void> {
  // Item 1056: a new question retires the thread's old prediction, as a send does the chat's.
  if (thread) thread.suggestion = null;
  // Item 699: the context the aside resumes — it forks the chat's session,
  // so the newest live reply's prompt; 0 (no toast) before the first.
  // Item 1265: a pinned question resumes its own session (its newest answer's context) or where it branched — the
  // miss test measures against that, never the main chat's newer context.
  const resumed = pin && thread ? pinResumed(thread, turn, pin) : host && !host.open ? 0 : lastPrompt(app.events);
  // Item 775: the chat it forks, whose next message hears what it changed. Item 1274: its own chat, open or not.
  const chat = host ? host.chat : app.activeSessionId;
  try {
    const wire = asideWire(thread, chips);
    // Item 1056 (blocker 2392): the fork point he picked on this aside rides with the question, for the helpers it
    // starts (only when he picked one: otherwise a helper forks from the chat's checkpoint, as before).
    if (thread && thread.forkAt != null) {
      const carry = asideForkCarry(thread);
      if (carry) wire.fork = carry;
    }
    // Item 1056 (blocker 2392): the council's roster and mode for this question, as the chat's send carries them.
    if (council) wire.council = { seats: council.seats, mode: council.mode, areas: [] };
    // Item 1265: pinned — the thread's own session and where it branched.
    if (pin) wire.pin = pin.req;
    // Item 1274: the backend asks of this chat (and its project), never whichever chat is open by then.
    if (chat) {
      wire.chat = chat;
      const project = host?.project;
      if (project !== undefined) wire.project = project;
    }
    const res = await api.askAside(sent, turn.seq, wire);
    // Item 1265: the thread's session is kept even when the card was closed or the answer stopped meanwhile.
    if (pin && thread && res.pin) applyPin(thread, turn, res.pin, pin);
    // Item 775: changed files wait for the main chat even when the card was
    // dismissed meanwhile — the files changed all the same.
    const changes = cleanChanges(res.changes);
    const noteId = changes.length > 0 ? `${thread?.uid ?? "aside"}:${turn.seq}:${Date.now()}` : null;
    if (chat && noteId) addAsideNote(chat, noteId, turn.question || "(attachments)", changes);
    // Item 1292: and for the other chats of its project, named by this chat.
    if (chat && noteId) addSharedChange(host ? hostProject(host) : (app.project?.id ?? null), chat, chatNameFor(chat), true, changes, `shared:${noteId}`);
    const t = live();
    if (!t) {
      // Dismissed or replaced meanwhile. Item 1287: a waiting continuation of the thread ends with it.
      if (thread) noteAsideTurnEnd(thread, host, null);
      return;
    }
    if (pin && res.pin && !res.is_error) t.pinRead = turn.pinRead;
    if (t.cancelled) {
      // Item 1272: a stopped answer is drawn under the model that wrote it, never "aside".
      if (res.model) t.model = res.model;
      // Item 786: stopped — the text stands as it was, but the request's
      // read of the chat's cache (reported on the CLI's way out, measured
      // on 2.1.326) restarts the chat's countdown as an answer's does.
      stoppedRead(t, res);
      // Item 1287: his stop ends a waiting continuation, as a turn that ran in a chat does.
      if (thread) noteAsideTurnEnd(thread, host, null);
      return;
    }
    settleAsideSegments(t, res.answer);
    // Item 1056: a council exchange's seat blocks and record, drawn after the chair's answer.
    if (Array.isArray(res.council_blocks) && res.council_blocks.length > 0) t.council = [...res.council_blocks];
    t.answer = res.answer;
    t.partial = res.answer;
    t.error = res.is_error ? (res.notices.join("; ") || "the aside failed") : null;
    t.cacheRead = res.cache_read;
    // Backlog 283: drawn as a reply, under its model, with its figure.
    if (res.model) t.model = res.model;
    if (res.output_tokens !== undefined)
      t.usage = { input_tokens: res.input_tokens ?? 0, output_tokens: res.output_tokens, cache_read_tokens: res.cache_read };
    // Item 605: the aside's spend, for its tab's bar and column. Item
    // 675: what this answer added (the backend takes the chat's running
    // cost off), and the context its last round left.
    if (typeof res.cost_usd === "number") t.added = res.cost_usd;
    if (typeof res.context_tokens === "number") t.context = res.context_tokens;
    // Item 674: the plan share the shared footer shows, and the limit card.
    if (res.plan_est) t.planEst = { ...res.plan_est };
    if (res.helpers && res.helpers.length > 0) t.helpers = res.helpers.map((r) => ({ ...r }));
    if (res.limit) t.limit = limitPauseFrom({ limit: res.limit }, null) ?? undefined;
    // Item 1296: signed out — the chat's notice, with Sign in and Retry (`asideEvents`).
    if (res.signed_out) t.signedOut = true;
    // Item 1297d: cut off before its result — the chat's footer note (`asideEvents`).
    if (typeof res.cut_off === "string" && res.cut_off) t.cutOff = res.cut_off;
    // Item 1192c: the ChatGPT plan's limit stopped it — the chat's plan-limit line, under this exchange (in memory,
    // as the chat keeps its own until its next message).
    if (res.codex_limit) t.planLimit = limitLine(res.codex_limit) ?? undefined;
    // Item 1192d: the screenshots its tools returned, for its tool rows.
    if (res.tool_images && Object.keys(res.tool_images).length > 0) t.toolImages = res.tool_images;
    // Item 677: the answer's read of the chat's cache, for the cache bar.
    if (!res.is_error && typeof res.sent_ms === "number" && typeof res.round_read === "number") {
      t.readAt = res.sent_ms;
      t.roundRead = res.round_read;
      // Item 1265: a pinned thread's own session is not the chat's prefix — no mark on the chat.
      if (res.marks_chat && t.pinRead !== "own") t.marksChat = true;
    }
    if (typeof res.first_read === "number" && typeof res.first_write === "number") {
      t.firstRead = res.first_read;
      t.firstWrite = res.first_write;
    }
    if (noteId) {
      t.changes = changes;
      t.noteId = noteId;
    }
    t.at = new Date().toISOString();
    // Item 1056 (blocker 2392): the aside's own next-prompt prediction, for its box's ghost line.
    if (thread && !t.error && typeof res.suggestion === "string" && res.suggestion.trim()) thread.suggestion = res.suggestion;
    noteAsideReply(turn.seq);
    // Item 1287: its `<continue-later>` or its limit pause gets the thread's own entry, sent by the chat's clock.
    if (thread) noteAsideTurnEnd(thread, host, res);
    // Item 1055 (1054's leftover): an answer that ends on a question for him is a question on the phone too — the
    // chat's own push, named as its aside (the backend sends nothing while he is at the Mac).
    if (!t.error && chat && extractAsk(res.answer)) pushAsideQuestion(chat);
    // Item 699: its first round read under 80% of that — what the miss cost.
    // Item 1260: priced at its first round's re-write (the aside model's
    // cache rates), not the aside's whole run.
    if (!res.is_error && res.first_read != null && isMiss(res.first_read, resumed)) {
      const read = res.first_read;
      const written = res.first_write ?? 0;
      void missPrice(res.model ?? t.model ?? null, app.connection, read, written).then((p) => {
        const miss = missToastFor({ what: "aside", read, context: resumed, written, ...p });
        if (miss) addToast(miss);
      });
    }
  } catch (e) {
    const t = live();
    if (t && !t.cancelled) {
      t.error = String(e);
      noteAsideReply(turn.seq);
    }
    if (thread) noteAsideTurnEnd(thread, host, null);
  }
}

/**
 * Item 1265: a pinned answer's place, onto its thread — its own session (the next question continues it), where it
 * branched, its main-chat mark, and what its read touched (`pinRead`). Its notice (the thread lost its place and was
 * re-made) is a toast. Exported for the suite.
 */
export function applyPin(thread: Aside, turn: AsideTurn, out: AsidePinOut, sent: PinSend): void {
  const cli = (thread.cli ??= {});
  if (out.session) cli.session = out.session;
  if (out.base_session) cli.baseSession = out.base_session;
  const at = out.base_at ?? null;
  // A follow-up that came back branched somewhere new (an older thread's first pinned question, or its branch
  // point gone): its context is the chat as it stood at the send.
  if (!sent.first && at !== (sent.req.base_at ?? null)) {
    cli.sync = sent.count;
    cli.baseTokens = sent.tokens;
  }
  if (at) cli.baseAt = at;
  if (sent.updates > 0) cli.sync = sent.count;
  if (cli.sync == null) cli.sync = sent.count;
  if (sent.first && out.mid_turn) cli.midTurn = true;
  turn.pinRead = sent.first && out.mode === "pinned" && !sent.req.base_session ? "chat" : "own";
  if (out.notice) addToast(out.notice);
  scheduleAsideSave();
}

/** Item 1265: the context a pinned question should find warm: its thread's newest earlier answer's (continuing its
 *  session), else where it branched (`base_tokens`). 0 (no miss toast) when unknown. */
function pinResumed(thread: Aside, turn: AsideTurn, pin: PinSend): number {
  if (pin.req.session) {
    const prev = thread.turns.filter((t) => t.seq !== turn.seq && typeof t.context === "number");
    const ctx = prev[prev.length - 1]?.context;
    if (typeof ctx === "number") return ctx;
  }
  return pin.req.base_tokens ?? 0;
}

/** Item 1055: tell the phone an aside of `chat` asks him something (its Needs you lists it under the chat). */
function pushAsideQuestion(chat: string): void {
  try {
    const row = app.sessions.find((x) => x.id === chat);
    const name = (row?.title ?? row?.first_user ?? "").trim() || "a chat";
    void api.pushNote("question", chat, `Aside of ${name.slice(0, 60)}`, app.project?.id ?? null).catch(() => {});
  } catch {
    // Outside the app (a test, a harness): nothing to tell.
  }
}

/**
 * A stopped exchange's figures (item 786): when the CLI reported the
 * request's read before it ended (`first_read` set — the backend's round
 * usage), its send time and read go on the turn, so `asideReads` restarts
 * the chat's countdown and the aside's bar shows what it read. Its text is
 * left as it stood. No report (stopped before the request was answered, or
 * killed): nothing is claimed. Exported for the suite.
 */
export function stoppedRead(
  t: AsideTurn,
  res: Pick<AsideResult, "is_error" | "sent_ms" | "round_read" | "first_read" | "cache_read" | "context_tokens" | "cost_usd" | "marks_chat">,
): void {
  if (res.is_error || res.first_read == null || typeof res.sent_ms !== "number" || typeof res.round_read !== "number") return;
  t.readAt = res.sent_ms;
  t.roundRead = res.round_read;
  if (res.marks_chat && t.pinRead !== "own") t.marksChat = true;
  t.cacheRead = res.cache_read;
  if (typeof res.context_tokens === "number") t.context = res.context_tokens;
  if (typeof res.cost_usd === "number") t.added = res.cost_usd;
  scheduleAsideSave();
}

/**
 * The wire form of an aside's question (backlog 283): its chips split as
 * a turn's are, and the thread's own model / effort when he picked one.
 * A chip without bytes (one read back from the store, names only) is not
 * sent. Pure; exported for the suite.
 */
export function asideWire(thread: Pick<Aside, "model" | "effort" | "uid"> | null, chips: readonly Attachment[]): AsideSendOptions {
  const out: AsideSendOptions = {};
  const live = chips.filter((c) => c.data && !c.pending);
  const images = live.filter((c) => c.kind === "image").map(({ media_type, data }) => ({ media_type, data }));
  // A long PDF goes by path (item 491): an aside always runs on Claude Code.
  const byPath = (c: Attachment) => pdfRoute(c, "claude-code") === "path";
  const documents = live
    .filter((c) => c.kind === "document" && !byPath(c))
    .map(({ media_type, name, data }) => ({ media_type, name, data }))
    .concat(pickDocuments(live));
  const files = [
    ...live.filter((c) => c.kind === "file").map(({ name, data }) => ({ name, data })),
    ...live.filter(byPath).map(({ name, data, pages }) => ({ name: pdfFileName(name), data, pages })),
  ];
  if (images.length) out.images = images;
  if (documents.length) out.documents = documents;
  if (files.length) out.files = files;
  if (thread?.model != null && thread.model !== "") out.model = thread.model;
  if (thread?.effort != null) out.effort = thread.effort;
  // Item 919: its own browser tab and approval cards.
  if (thread?.uid) out.aside = thread.uid;
  return out;
}

/**
 * A follow-up in the aside's own thread (nightshift backlog 130): the
 * card's reply box. The CLI's aside is single-shot, so the thread so far
 * — each earlier question and the answer as he saw it, the passage first
 * when there is one — travels inside the new question (`asideFollowUp`),
 * and the chat's context is the fork's as before. The new exchange is
 * appended to the card; nothing enters the chat or the CLI's files.
 *
 * Chips (backlog 283; blocker 960's default): the earlier exchanges'
 * chips go again with the new question, as their words do — the fork
 * never saw them otherwise — so "the image above" means something. Only
 * chips still holding their bytes: one read back after a relaunch is a
 * name, and the words say it was there.
 */
export async function followUpAside(question: string, thread: Aside | null = null, ask: AsideAsk = {}): Promise<void> {
  const q = question.trim();
  const chips = ask.attachments ?? [];
  // The card's own thread (backlog 176); the front one when none is named.
  const a = thread ?? app.aside;
  // Item 1274: its own chat — open or not; its engine, its log, its notes.
  const host = asideHost(a);
  if ((!q && chips.length === 0) || !a || a.draft || asideAsking(a) || !asidesOn(host.engine)) return;
  // Item 1265: an earlier message's main-chat updates ride with its words when the thread is carried as text.
  // Item 1272: a stopped exchange with no answer text keeps its question (its answer said to be missing) — it was
  // dropped, so the next reply never saw a message Send now had stopped.
  const kept = a.turns.filter((t) => t.partial.trim() || endedEmpty(t));
  const prior = carriedExchanges(kept, ATTACHMENTS_ONLY).map((p, i) => ({ question: withUpdates(kept[i]!.updates ?? "", p.question), answer: p.answer }));
  // Item 1054: the thread's question he dismissed (its card's X) — the follow-up ends with the chat's note
  // (blocker 2379's block), after his words, so the model does not ask it again; the question shown stays his.
  const dismissed = takeDismissNote(asideAskKey(host.chat, a));
  // Item 1292: what other chats of its project changed since it last heard — at the very end, on the wire only.
  ensureAsideUid(a);
  const others = takeAsideShared(host.chat, hostProject(host), a.uid ?? null, a.turns[0]?.startedAt ?? Date.now());
  const note = (dismissed ? `\n\n${dismissed.text}` : "") + (others ? `\n\n${others.text}` : "");
  const words = q || ATTACHMENTS_ONLY;
  // Item 1265 (his decision, 2026-12-14): a pinned thread sends only his words — with the main chat's replies since
  // its mark in front, labelled, when he ticked "add main chat updates" for this message (off by default, cleared
  // by the send). Its own session holds the rest; the carry is used only when that session is gone.
  let pin: PinSend | null = null;
  let block = "";
  if (asidePinOn(host.engine)) {
    // Item 1274: the aside's own chat's log — in memory when open, else its running record or its log on disk.
    const hev = host.open ? { events: app.events, busy: app.busy } : await asideHostEvents(host);
    if (asideAsking(a)) return; // another send started this thread's answer during the read
    const replies = mainReplies(hev.events, hev.busy);
    const add = a.addUpdates ? updatesSince(replies, a.cli?.sync) : [];
    block = updatesBlock(add);
    const tokens = lastPrompt(hev.events);
    const cli = a.cli ?? {};
    const req: AsidePinRequest = { main_tokens: tokens };
    if (cli.session) req.session = cli.session;
    if (cli.baseSession) req.base_session = cli.baseSession;
    if (cli.baseAt) req.base_at = cli.baseAt;
    if (cli.baseTokens != null) req.base_tokens = cli.baseTokens;
    if (add.length > 0) req.updates = add.length;
    // Item 1272: questions stopped before any reply text — the backend puts any its session lacks before his words.
    const unheard = possiblyUnheard(a.turns);
    if (unheard.length > 0) req.unheard = unheard;
    pin = { req, first: false, updates: add.length, count: replies.length, tokens };
  }
  a.addUpdates = false;
  // Item 1220: a branched aside carries the asides it came from first.
  const carried = asideCarryText(a, prior, withUpdates(block, words)) + note;
  // Item 1265: without its own session (an older thread, or one whose session was let go by a rewind) the thread
  // goes as text this once — where it branched, or from the chat as it stands — and is pinned from then on.
  const sent = pin && a.cli?.session ? withUpdates(block, words) + note : carried;
  if (pin) pin.req.carry = carried;
  const earlier = a.turns.flatMap((t) => t.attachments ?? []).filter((c) => c.data);
  const turn: AsideTurn = { seq: ++asideSeq, question: q, partial: "", answer: null, error: null, cancelled: false, cacheRead: 0, startedAt: Date.now() };
  if (chips.length > 0) turn.attachments = chips.map((c) => ({ ...c }));
  if (pin) turn.pinned = true;
  if (block) turn.updates = block;
  a.turns.push(turn);
  ask.onPlaced?.();
  try {
    await runAside(turn, sent, a, [...earlier, ...chips], ask.council ?? null, pin, host);
  } catch (e) {
    // Never asked: the changes wait for its next question.
    if (others && a.uid) markAsideTold(a.uid, others.ids, false);
    throw e;
  }
}

/**
 * Rewind an aside to before exchange `index` (backlog 283, the message
 * menu's Rewind): that exchange and every later one leave the thread, and
 * his question goes back into the aside's box — in front of anything
 * typed there, as the chat's rewind puts his message back (247) — with its
 * chips. Returns what left, for Undo (`restoreAsideTurns`). With no
 * exchange left the thread is a question box again (`draft`).
 */
export function rewindAside(a: Aside, index: number, intoBox = true): AsideTurn[] {
  if (index < 0 || index >= a.turns.length || asideAsking(a)) return [];
  const gone = a.turns.splice(index);
  const first = gone[0]!;
  // Item 1265: its saved session still holds what left — let go, kept for an Undo.
  const was = forgetAsideSession(a, gone);
  if (was) rewoundSessions.set(first, was);
  if (a.turns.length === 0) a.draft = true;
  // Item 1205: the question the exchange before ended on stays settled (no live card) until the thread moves.
  a.rewoundAt = a.turns.length;
  if (intoBox) {
    const key = asideDraftKey(a);
    const now = readDraft(key).text;
    const q = first.question;
    // Item 724: a draft in the box stays there; the question goes to the
    // box's drafts, offered alone above its drafts button.
    if (q && keepsBox({ text: now })) {
      bumpDraft(key, q);
      offerRewound(key, q);
    } else setAsideUnsent(a, q ? (now ? `${q}\n${now}` : q) : now);
    const chips = (first.attachments ?? []).filter((c) => c.data).map((c) => ({ ...c, id: nextAttachmentId() }));
    if (chips.length > 0) setDraftAttachments(key, [...readDraft(key).attachments, ...chips]);
  }
  return gone;
}

/** Item 1192c: the versions of exchange `at` — its place `n` of `total` — or null when it was never asked again. */
export function asideVersions(a: Aside, at: number): { n: number; total: number } | null {
  const v = a.turns[at]?.versions;
  return v && v.tails.length > 0 ? { n: v.n, total: v.tails.length + 1 } : null;
}

/** Item 1192c: what an exchange asked again in place keeps — the replaced tail (`gone`, as `rewindAside` returned
 *  it) joins the versions, the new exchange is the newest. Call once the new exchange is at `at`. */
export function keepAsideVersion(a: Aside, at: number, gone: readonly AsideTurn[]): void {
  const now = a.turns[at];
  const head = gone[0];
  if (!now || !head || now === head) return;
  const prior = head.versions;
  // The replaced tail, its head without the list (the list moves to the new head). Item 1290: with the session that
  // held it (the one the rewind let go), so ‹ › back to it re-pins it.
  const held = rewoundSessions.get(head) ?? head.pinSession;
  const tail = [{ ...head, versions: undefined, pinSession: held }, ...gone.slice(1)];
  const all = prior ? [...prior.tails.slice(0, prior.n - 1), tail, ...prior.tails.slice(prior.n - 1)] : [tail];
  now.versions = { tails: all, n: all.length + 1 };
}

/** Item 1192c: show version `m` of exchange `at` (the chat's ‹ ›): the shown tail and the picked one swap places.
 *  Not while the aside answers. `false` when there is no such version. */
export function showAsideVersion(a: Aside, at: number, m: number): boolean {
  const head = a.turns[at];
  const v = head?.versions;
  if (!head || !v || asideAsking(a) || m === v.n || m < 1 || m > v.tails.length + 1) return false;
  // Item 1290: the shown tail keeps the session that holds it, for a switch back.
  const shown = [{ ...head, versions: undefined, pinSession: a.cli?.session }, ...a.turns.slice(at + 1)];
  const all = [...v.tails.slice(0, v.n - 1), shown, ...v.tails.slice(v.n - 1)];
  const picked = all[m - 1]!;
  const rest = all.filter((_, i) => i !== m - 1);
  // Item 1265: the saved session holds the shown tail, not the picked one. Item 1290: the picked tail's own session
  // (when it was kept) is the thread's again — its next question continues it, never a re-fork carried as text.
  forgetAsideSession(a);
  const own = picked[0]!.pinSession;
  if (own) (a.cli ??= {}).session = own;
  a.turns.splice(at, a.turns.length - at, { ...picked[0]!, versions: { tails: rest, n: m }, pinSession: undefined }, ...picked.slice(1));
  a.draft = false;
  return true;
}

/** Undo a rewind (backlog 283): the exchanges back at the thread's end,
 *  in order, when nothing was asked since; `false` when the thread moved on. */
export function restoreAsideTurns(a: Aside, at: number, turns: AsideTurn[]): boolean {
  if (turns.length === 0 || a.turns.length !== at || asideAsking(a)) return false;
  a.turns.push(...turns);
  a.draft = false;
  // Item 1265: the session let go by the rewind holds exactly these again.
  const was = rewoundSessions.get(turns[0]!);
  if (was && a.cli && !a.cli.session) a.cli.session = was;
  rewoundSessions.delete(turns[0]!);
  return true;
}

/** Item 1265: the session a rewind let go, by the first exchange it took out (for its Undo). */
const rewoundSessions = new WeakMap<AsideTurn, string>();

/**
 * The aside thread of each chat left open (backlog 130): a chat switch
 * used to clear the card; now the thread is kept under the chat's id, the
 * way drafts are kept (backlog 065), and comes back when the chat does —
 * ~~never written anywhere~~ written to localStorage since backlog 137
 * (2026-09-17, `asides.ts` / `asides.svelte.ts`: text only, debounced,
 * read back here at launch — a relaunch used to drop every thread). A
 * plain map, read once per switch. An exchange still streaming when the
 * chat is left keeps streaming into the stashed thread (`findAsideTurn`
 * looks here too), so the answer is whole when he returns.
 */
/** Items 1213 + 1214: a stashed chat's list as live state, so a tab showing it redraws. An already-live list (the
 *  open chat's `app.asides`) comes back as itself. */
function liveList(list: Aside[]): Aside[] {
  const live = $state(list);
  return live;
}
/** Items 1213 + 1214: every list put in the stash is live state. A plain list (read from localStorage at launch,
 *  from disk, or folded from Away) left a tab on a chat that is not open drawing a stale thread: Rewind went
 *  through — toast, save — and the exchanges stayed on screen. */
class LiveStash extends Map<string, Aside[]> {
  override set(key: string, list: Aside[]): this {
    return super.set(key, liveList(list));
  }
}
export const asideStash: Map<string, Aside[]> = new LiveStash(
  typeof localStorage === "undefined" ? [] : loadAsides(localStorage),
);

/**
 * The council roster and mode each chat last used (nightshift backlog
 * 149, blocker 239): the Settings default until the popover changes it
 * for a chat, then that chat's, for the life of the window — the drafts
 * pattern, never persisted. The pending chat (no id yet) shares one slot.
 */
const councilByChat: Map<string, CouncilPrefs> = new Map();

/** Each chat opened in this launch, and the project it was opened in
 *  (backlog 309): where a stashed aside's chat lives. Plain, per window. */
export const chatHome: Map<string, { project: string | null; name: string | null }> = new Map();
const PENDING_COUNCIL = "\u0000pending";
export function councilFor(chat: string | null): CouncilPrefs {
  return councilByChat.get(chat ?? PENDING_COUNCIL) ?? loadCouncilPrefs();
}
export function setCouncilFor(chat: string | null, prefs: CouncilPrefs): void {
  councilByChat.set(chat ?? PENDING_COUNCIL, structuredClone(prefs));
}

/** Stash the open chat's threads and take the next chat's, if any —
 *  every open thread, not only the front one (backlog 176; 137's FE4).
 *  Exported for the suite; the chat openers call it. */
export function switchAside(next: string | null): void {
  // The project the chat being opened lives in (backlog 309): its asides,
  // stashed when he leaves it — for another project, maybe — are listed
  // under it in the running list.
  if (next !== null) chatHome.set(next, { project: app.project?.id ?? null, name: app.project?.name ?? null });
  // 545: the project layer of its hand-off mark.
  noteChatProject(next, app.project?.id ?? null);
  const from = app.activeSessionId;
  if (from !== null) {
    if (app.asides.length > 0) asideStash.set(from, app.asides);
    else asideStash.delete(from);
  }
  app.asides = next === null ? [] : (asideStash.get(next) ?? []);
  syncFrontAside();
}

/**
 * Item 1165: the open asides of another version of the open chat — the chat
 * an edit or a Fork before a message left, which no chat tab shows now — come
 * to the open chat, and their tabs and the side panel follow. An aside sends
 * only from the open chat's context (the gate in `Composer`), so left on the
 * old version they could never send. Returns the chats taken from.
 */
export function adoptVersionAsides(): string[] {
  const open = app.activeSessionId;
  if (open === null || asideStash.size === 0) return [];
  const tabbed = new Set<string>();
  for (const t of tabs.allTabs(app.tabs)) if (t.content.kind === "chat" && t.content.session) tabbed.add(t.content.session);
  const holders = [...asideStash.keys()].filter((k) => (asideStash.get(k)?.length ?? 0) > 0);
  const from = versionAsideHolders(app.sessions, open, holders, tabbed);
  if (from.length === 0) return [];
  const moved: Aside[] = [];
  for (const s of from) {
    moved.push(...(asideStash.get(s) ?? []));
    asideStash.delete(s);
    noteAsidesMovedOff(s);
  }
  app.asides = [...app.asides, ...moved];
  syncFrontAside();
  const gone = new Set(from);
  for (const t of tabs.allTabs(app.tabs)) {
    if (t.content.kind === "aside" && gone.has(t.content.session)) t.content = { ...t.content, session: open };
  }
  if (app.asidePanel !== null && gone.has(app.asidePanel)) app.asidePanel = open;
  asideTick.n++;
  scheduleAsideSave();
  return from;
}

/** The exchange with `seq`, on a card or in a stashed thread. */
/** Item 1195: the chat an exchange's aside belongs to — the open chat's threads, or the
 *  stashed chat's — so its subagents' rows join that chat's Running tasks. */
export function findAsideChat(seq: number): string | null {
  if (app.asides.some((a) => a.turns.some((t) => t.seq === seq))) return app.activeSessionId;
  for (const [chat, list] of asideStash) {
    if (list.some((a) => a.turns.some((t) => t.seq === seq))) return chat;
  }
  return null;
}

export function findAsideTurn(seq: number): AsideTurn | null {
  for (const a of app.asides) {
    const t = a.turns.find((t) => t.seq === seq);
    if (t) return t;
  }
  for (const list of asideStash.values()) {
    for (const a of list) {
      const t = a.turns.find((t) => t.seq === seq);
      if (t) return t;
    }
  }
  return null;
}

/**
 * Open the aside card as a question box about a highlighted passage
 * (backlog 107): the quote is shown, nothing is sent until he asks.
 * ~~A running or answered aside is replaced — one at a time~~ — since
 * backlog 176 (2026-09-23) a new passage opens a **new card** beside the
 * others and replaces nothing; the new card's box takes the caret.
 * Returns the new thread (null off the Claude Code engine).
 */
export function draftAside(quote: AsideQuote, anchor: AsideAnchor | null = null, parent: Aside | null = null): Aside | null {
  if (!asidesOn()) return null;
  // ~~One floating card at a time (backlog 141): a second passage
  // replaces the first's card~~ — each passage its own card (176).
  // Item 1220: a passage of an aside's reply — the draft branches from that aside (its context comes first).
  const a = openAsideThread({ id: nextAsideId(), quote, draft: true, turns: [], anchor, ...(parent ? { parent: asideParentOf(parent) } : {}) });
  // Item 1265: it will fork the parent aside's own session, where the parent stands now.
  if (parent?.cli?.session) a.cli = branchCli(parent);
  app.asideFocus = a.id;
  return a;
}

/**
 * Item 1284 (finishing 1274's "Ask aside on a passage needs the chat open"): a passage of an aside's reply asks a new
 * aside branched from it in the parent's OWN chat, open or not — the open chat's list when it is the open one, else
 * that chat's stashed list (as `asidesOf` reads it). The caller gates on the parent's chat's engine (`askFrom`).
 */
export function draftAsideIn(chat: string, quote: AsideQuote, parent: Aside): Aside | null {
  if (chat === app.activeSessionId) return draftAside(quote, null, parent);
  const a: Aside = { id: nextAsideId(), quote, draft: true, turns: [], anchor: null, parent: asideParentOf(parent) };
  if (parent.cli?.session) a.cli = branchCli(parent);
  ensureAsideUid(a);
  const list = asideStash.get(chat) ?? [];
  list.push(a);
  asideStash.set(chat, list);
  asideTick.n++;
  scheduleAsideSave();
  return list[list.length - 1]!;
}

/**
 * An empty aside of the open chat, its box ready (item 704): what an
 * aside tab whose thread is gone shows instead of a blank page. A draft
 * with no passage — asked in place, as a passage's draft is — that the
 * store does not keep and no card shows while it holds nothing of his
 * (`blankDraft`). Null with no chat open or off the Claude Code engine.
 */
export function blankAside(): Aside | null {
  if (app.activeSessionId === null || !asidesOn()) return null;
  return openAsideThread({ id: nextAsideId(), quote: null, draft: true, turns: [], anchor: null });
}

/** A thread holding nothing of his (item 704): a draft with no passage,
 *  no exchange and an empty box — `blankAside`'s, drawn only in its tab. */
export function blankDraft(a: Aside): boolean {
  return a.draft && a.quote === null && a.turns.length === 0 && !asideHasDraft(a);
}

/**
 * The card's ×. An aside still `asking…` is cancelled on the backend too
 * (whole-project review F13, `cancel_aside`): before this it was only
 * hidden, and the CLI ran its `--max-turns 2` out behind the card.
 * Mid-stream (backlog 128) the card stays, with what had arrived and a
 * mark that it was cut short — his reading is not thrown away with the
 * process; the next × dismisses. Nothing had arrived: the card goes at
 * once, as before.
 */
export function dismissAside(thread: Aside | null = null): void {
  // The card's own thread since backlog 176; the front one when none is
  // named. Its own exchange is the one cancelled, by `seq`, and no other.
  const a = thread ?? app.aside;
  if (!a) return;
  const t = asideAsking(a);
  if (t) {
    void api.cancelAside(t.seq).catch(() => {});
    // What arrived stays, and so does a card whose box holds his next
    // words (backlog 283: the box is there while it answers).
    if (t.partial.trim() || asideHasDraft(a)) {
      t.cancelled = true;
      return;
    }
    // Nothing arrived: marked cancelled too, so a late result is dropped.
    t.cancelled = true;
  }
  // Night batch B (item 229): the chat the thread belongs to, for the
  // past-asides history told below.
  const closedIn = app.asides.includes(a)
    ? app.activeSessionId
    : ([...asideStash].find(([, list]) => list.includes(a))?.[0] ?? null);
  const i = app.asides.indexOf(a);
  if (i >= 0) {
    app.asides.splice(i, 1);
    syncFrontAside();
  } else {
    // A stashed chat's thread (its tab's ×): out of that chat's list.
    for (const [k, list] of asideStash) {
      const j = list.indexOf(a);
      if (j < 0) continue;
      list.splice(j, 1);
      if (list.length === 0) asideStash.delete(k);
    }
  }
  // Item 1125: a Gemini chat's aside session is let go (Rust does nothing on other engines' chats).
  if (a.uid) void api.closeAside(a.uid).catch(() => {});
  if (app.asidePanelThread === a.id) app.asidePanelThread = null;
  if (app.asideFocus === a.id) app.asideFocus = null;
  if (app.asideDiscard === a) app.asideDiscard = null;
  // Its composer's entry goes with it (backlog 283): every close with
  // anything in the box went through the Discard question; the words go
  // to the box's ring of earlier drafts on the way, as a send's do.
  discardDraft(asideDraftKey(a), closedIn ?? undefined);
  if (closedIn !== null) for (const fn of asideClosedListeners) fn(closedIn, a);
}

/** Item 1134: the council a running exchange was asked of, by its seq (a restart asks the same way). */
const askedCouncil = new Map<number, CouncilPrefs>();

/**
 * Item 1134 (his words: "why was this not able to send early? … i snt it before any output was generated"): whether
 * the aside's running exchange has shown him nothing yet — no text, no tool call (still "reading the chat", or
 * thinking). Only then can a new message join it: the answer restarts with both, and nothing it did is lost.
 */
export function asideRestartable(t: AsideTurn | null): boolean {
  if (!t || t.answer !== null || t.error !== null || t.cancelled) return false;
  if (t.partial.trim()) return false;
  return !(t.segments ?? []).some((s) => s.kind !== "thinking" && s.kind !== "redacted");
}

/**
 * Item 1134: a message sent in an aside before its answer has shown any text goes into that answer — the running
 * exchange is stopped and dropped, and one exchange asks his questions in order (the first's words, then this one's,
 * each exchange's chips kept; a council ask stays a council ask). A second and third message before text join the
 * same way. False (nothing done) once the answer has shown something: the message queues as before.
 */
export async function joinAsideAsking(a: Aside, question: string, ask: AsideAsk = {}): Promise<boolean> {
  const t = asideAsking(a);
  if (!t || !asideRestartable(t) || a.draft || asideHost(a).engine !== "claude-code") return false;
  // ~~Only an aside of the open chat (review 2, finding 5)~~ — item 1274 (2026-12-14): a stashed chat's thread asks
  // again in place too (`askAside` takes a stashed draft as its own, in its own chat); a thread found nowhere does not.
  if (!app.asides.includes(a) && !inStash(a)) return false;
  const i = a.turns.indexOf(t);
  if (i < 0) return false;
  const council = ask.council ?? askedCouncil.get(t.seq) ?? null;
  void api.cancelAside(t.seq).catch(() => {});
  t.cancelled = true;
  a.turns.splice(i, 1);
  const words = joinAsideQuestions(t.question, question);
  const chips = [...(t.attachments ?? []), ...(ask.attachments ?? [])];
  const next: AsideAsk = { attachments: chips, council };
  if (a.turns.length === 0) {
    // The thread's first question: asked again in place, under its passage.
    a.draft = true;
    await askAside(words, a.quote, a, next);
  } else {
    await followUpAside(words, a, next);
  }
  return true;
}

/** Item 1134: his questions as one, in the order he sent them. Pure; exported for the suite. */
export function joinAsideQuestions(first: string, then: string): string {
  return [first.trim(), then.trim()].filter(Boolean).join("\n\n");
}

/** Stop the thread's answer where it is (backlog 283, the aside
 *  composer's Stop): what arrived stays, marked; the card stays. */
export function stopAside(a: Aside): void {
  const t = asideAsking(a);
  if (!t) return;
  // Item 1297 (#10): pressed, its Stop stays pressed ("Stopping…") until the exchange's process has ended.
  if (asideRuns.has(t.seq) && asideStops[t.seq] === undefined) asideStops[t.seq] = performance.now();
  // Full review (mac-ui #5): the Stop's own call failed — the button is a Stop again (the chat's `releaseStop`), so a
  // hung ask never leaves the box with a pressed Stop and no Send.
  const seq = t.seq;
  void api.cancelAside(seq).catch(() => {
    delete asideStops[seq];
  });
  t.cancelled = true;
  if (t.segments) closeThinking(t.segments);
  // Full review (mac-ui nit 7): a retry line says "stopping" from here, as the chat's does (item 441).
  markRetryStopping(t.segments);
}

/** Item 1297 (#10): exchanges whose ask is awaited now (`runAside`), and when his Stop was pressed on one
 *  (`performance.now()`), until its ask returns. */
const asideRuns = new Set<number>();
const asideStops = $state<Record<number, number>>({});

/** Item 1297 (#10): when his Stop on the thread's newest exchange was pressed, while its process still runs; null
 *  otherwise — the aside's Stop is the chat's pressed "Stopping…" until then (item 466). */
export function asideStoppingSince(a: Pick<Aside, "turns"> | null | undefined): number | null {
  const t = a?.turns[a.turns.length - 1];
  return t ? (asideStops[t.seq] ?? null) : null;
}

/**
 * One event of an aside's stream into its exchange (item 403): text onto
 * `partial` as before, and every drawn event into `segments` by the chat's
 * own `applyToSegments`, so the thread draws it with the chat's pieces.
 * An exchange that has its answer, or was stopped, takes nothing more.
 * Exported for the suite.
 */
export function asideTurnEvent(t: AsideTurn, ev: TurnEvent, now = Date.now()): void {
  if (t.answer !== null || t.cancelled) return;
  if (!t.segments) t.segments = [];
  // Item 1297a: the chat's live lines — retry, still running, relayed, woke, budget wake, round limit, the model's
  // compaction — by the chat's own `applyLiveNotice`. No `turn` on the still-running line: its Stop would tell the
  // open chat's session (`stop_subagents`); the aside box's Stop ends the answer.
  const chat = findAsideChat(t.seq) ?? app.activeSessionId; // its helper rows' key (`asideSubagentEvent`)
  contentArrived(t.segments, ev);
  // Item 1195: a subagent's event goes under the call that spawned it, as in the chat's live reply.
  if (ev.type === "subagent") {
    subagentSpawnNotice(t.segments, ev, chat);
    const parent = findCall(t.segments, ev.parent_tool_use_id);
    if (parent) applyToSegments((parent.children ??= []), ev.event);
  } else if (applyLiveNotice(t.segments, ev, { chat })) {
    // Drawn above.
  } else if (ev.type === "message_delivered") {
    // Item 1273: his message joined the running answer (a pinned aside's own session, as the chat's turn takes
    // one): its queue row leaves, and the reply shows it in place — where the model read it.
    markDelivered(ev.id);
    closeThinking(t.segments);
    t.segments.push({ kind: "notice", text: deliveredNotice(ev.after, ev.text), delivered: { text: ev.text, after: ev.after } });
  } else applyToSegments(t.segments, ev);
  if (ev.type === "text_delta") t.partial += ev.text;
  t.heardAt = now;
  t.phase = "running";
}

/** The backend's word on where an exchange stands (item 404); `running`
 *  starts the stalled clock. Exported for the suite. */
export function asidePhase(t: AsideTurn, phase: "queued" | "running" | "held", now = Date.now()): void {
  if (t.answer !== null || t.cancelled) return;
  if (phase === "running" && t.phase !== "running") t.heardAt = now;
  t.phase = phase;
}

/**
 * The answer's end on its segments (item 403): an open thinking block
 * closes, and the text drawn is the result's — the whole answer, where a
 * delta was lost or none came (the result alone carried it). The thinking
 * and calls stay where they were, the text after them. Exported for the
 * suite.
 */
export function settleAsideSegments(t: AsideTurn, answer: string): void {
  const segs = t.segments;
  if (!segs) return;
  closeThinking(segs);
  const text = segs.flatMap((s) => (s.kind === "text" ? [s.text] : [])).join("");
  if (text === answer) return;
  for (let i = segs.length - 1; i >= 0; i--) if (segs[i]!.kind === "text") segs.splice(i, 1);
  if (answer) segs.push({ kind: "text", text: answer });
}

/** The text typed in a thread's box, into app state (backlog 228). Since
 *  backlog 283 the box is the chat's composer, whose text lives in the
 *  drafts store under the thread's key; `unsent` is kept equal to it, for
 *  the store's keep rule, the discard question and the lists. */
export function setAsideUnsent(a: Aside, text: string): void {
  a.unsent = text;
  setDraftText(asideDraftKey(a), text);
}

/** Whether the thread's composer holds anything of his (backlog 283):
 *  text, a chip, or a held message. */
export function asideHasDraft(a: Aside): boolean {
  return !!(a.unsent ?? "").trim() || hasDraft(asideDraftKey(a));
}

/**
 * A close from the card, its Cancel, its Escape or a tab's × (backlog
 * 228, practices §7 — only an explicit Discard drops his text, and a
 * Discard confirms): a thread whose box holds unsent text asks first,
 * through `app.asideDiscard`; anything else closes as `dismissAside`
 * always did. A thread still asking has no box, so its × stops the
 * answer at once, as before.
 */
export function requestDismissAside(thread: Aside | null = null): void {
  const a = thread ?? app.aside;
  if (!a) return;
  if (!asideAsking(a) && asideHasDraft(a)) {
    // The box keeps the caret otherwise, and its Enter and Escape would
    // act on the card behind the dialog.
    if (typeof document !== "undefined") (document.activeElement as HTMLElement | null)?.blur?.();
    app.asideDiscard = a;
    return;
  }
  dismissAside(a);
}

/** The dialog's answer: Discard closes the thread, text and all. */
export function answerAsideDiscard(discard: boolean): void {
  const a = app.asideDiscard;
  app.asideDiscard = null;
  if (discard && a) dismissAside(a);
}

/**
 * Night batch B (item 229, 2026-09-26): who hears of a thread closed by
 * its ×, so `asideHistory.svelte.ts` can keep it under the chat's Past
 * list instead of it being gone. A listener, not an import, so the state
 * does not import the history (which imports the state).
 */
const asideClosedListeners = new Set<(chat: string, a: Aside) => void>();
export function onAsideClosed(fn: (chat: string, a: Aside) => void): () => void {
  asideClosedListeners.add(fn);
  return () => asideClosedListeners.delete(fn);
}

/** A past thread back as an open card of the open chat (item 229): under
 *  its passage, folding the oldest past the crowd rule as a new one does.
 *  Returns the live thread; null with no chat open. */
export function reopenAside(a: Aside): Aside | null {
  if (app.activeSessionId === null) return null;
  return openAsideThread({ ...a, draft: false, folded: false, moved: null });
}
