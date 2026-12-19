<script lang="ts">
  import { WITHDRAWN, withdraw } from "../lib/helperCards";
  import { actToast } from "./uncutNote";
  import { compactOutcome, compactToast, type PhoneCompactOutcome } from "./compactPhone1362";
  import { isImeKey } from "../lib/imeKey";
  import { pasteLinks } from "../lib/linkPaste";
  import { viewable } from "../lib/pictureOpen";
  import { BY_HOME_TIP } from "../lib/homeRoutes";
  import { adoptsRead, holdsEnded } from "../lib/turnEndView";
  import { rereadUntilHeld } from "./endedRead";
  import { asideLoadPoll, chatLineHost, phoneLoad, phoneWhere, startingNote } from "../lib/startingNote";
  import { takeBlockKey } from "../lib/codeBlockKeys";
  /**
   * The phone page (nightshift backlog 091, Shape B; redesigned in item 246
   * toward the Claude app): a top bar (menu, the chat's title, new chat), a
   * drawer of projects and their chats, the transcript with the live turn
   * folded from the event stream, a pinned composer that grows, sheets for
   * a chat's actions and for the new chat's project, the three approval
   * cards, and a queue for messages typed while the Mac is unreachable.
   * Served by the listener in the desktop process at the Mac's tailnet
   * address; added to the home screen.
   *
   * First screen (item 246, blocker 576's default; before it blocker 174's
   * chat list): the chat the Mac has open — what the Mac is on — with the
   * list one tap away in the drawer; with no chat open, a new chat.
   */
  import { onMount, tick, untrack } from "svelte";
  import { phoneLocalLinkTap } from "./phoneLocalLinks";
  import { stallLine, stalls } from "./stall";
  import { fade, fly } from "svelte/transition";
  import { COPIED_MS, copyIconSvg } from "../lib/copyIcon";
  import { cubicOut } from "svelte/easing";
  import {
    ApiError,
    Client,
    KEEP_PLANNING,
    Unreachable,
    SEND_DEADLINE_MS,
    backoffMs,
    streamDead,
    cardKind,
    draftKey,
    emptyTurn,
    fitSize,
    foldTurnEvent,
    hasFeature,
    imageFromDataUrl,
    rowTarget,
    loadDraft,
    loadQueue,
    newQueued,
    questionAnswer,
    saveDraft,
    saveQueue,
    shortWhen,
    tokenFromHash,
    transcriptRows,
    damp,
    dismissVerdict,
    foldAside,
    parseAsideEvent,
    parseAsideAsk,
    parseAsideStart,
    takeAsideStart,
    limitedFromList,
    asideContinueWords,
    askingFromList,
    phoneCardExtras,
    parseCacheEvent,
    pastAsides,
    searchGroupLabel,
    searchSummary,
    PULL_AT,
    type Aside,
    type AsideEvent,
    type CouncilSend,
    type NoteScope,
    type PastAside,
    type AsideThread,
    type AsideRow,
    type SearchResult,
    type SearchScope,
    type ChatAction,
    type ChatRow,
    type LiveTurn,
    type Rail,
    type RailPatch,
    type Row,
    type Running,
    type TextPart,
    type Usage,
    type ProjectRow,
    type Queued,
    type RemoteState,
    type ToolRow,
    budgetAction,
    budgetCard,
    budgetHeld,
    type BudgetLedger,
    RESUME_MARGIN_MS,
    canOp,
    clock12,
    limitCard,
    nonceFor,
    resetMs,
    replyLine,
    replyStop,
    replySizes,
    liveFlags,
    shortModel,
    pillText,
    resumeAction,
    speakText,
    type ExtraOp,
    type Try,
  } from "./client";
  import { loadCardDrafts, saveCardDrafts } from "./cardDrafts";
  import { renderMarkdown } from "../lib/markdown";
  import PhoneRefCards from "./PhoneRefCards.svelte";
  import { installDraftEmails } from "../lib/draftEmails.svelte"; // Item 1259: the email draft card
  import { phoneDraftDeps } from "./phoneDraftEmails";
  import { plainHit } from "../lib/plainMd"; // Items 999 + 1014: a search hit's passage without Markdown marks or raw LaTeX
  import { scopeWhere } from "../lib/search"; // Item 1004: the scope's place, named
  import { renderStreamingMarkdown } from "../lib/streamBlocks";
  import MathText from "../lib/MathText.svelte";
  import PhoneUserText from "./PhoneUserText.svelte";
  // Item 820: pictures and video a reply names, under its text.
  import ReplyMedia from "../lib/ReplyMedia.svelte";
  import { mediaKindOf } from "../lib/replyMedia";
  import { replyMediaInline, stripMedia } from "../lib/replyMediaInline";
  import { setMediaLoader } from "../lib/replyMediaStore.svelte";
  import AskQuestions from "../lib/AskQuestions.svelte";
  // Items 974 + 977: a digit focuses a card's button n (Enter presses it); the tool-call view.
  import { keyPicks } from "../lib/cardKeys";
  import { filterToolRows, phoneTools } from "./toolView.svelte";
  // Wave 8B F2 (item 300): replies in order, code blocks, the keyboard.
  import { aimAction, asideSegments, checkpointAction, chatEngineOf, queuedNote, retryStopping, sentOf, gsheetsOf } from "./client";
  // Item 966: the app's slash commands, the table the Mac's boxes read.
  import { effortLevel, newKind, parseCommand, pickRow, type TypedCommand } from "../lib/appCommands";
  import { retryText } from "../lib/retryLine";
  import { parseRan } from "../lib/shellRun";
  import { parseHandoffMessage } from "../lib/handoffBubble";
  import { shownHandoffTexts } from "../lib/handoffTag";
  import { KIND_WORD, chaptersOf, currentChapter, logEdits, phoneContents, placeOnRows, withEdits, type ShownChapter } from "../lib/chapters";
  /** Item 515: a file card's badge on the phone, as the Mac's. */
  const fileBadgeOf = (name: string) => extOf(name).slice(0, 5).toUpperCase() || "FILE";
  import { sentExt, type SentFile } from "../lib/sentFiles";
  // Item 1263: a sent spreadsheet draws as the Mac's sheet card (asides mirror the chat).
  import SheetCard from "../lib/SheetCard.svelte";
  import { sheetKind } from "../lib/sheetRead";
  import { googleFile } from "../lib/googleSheet";
  import { codeBlocks } from "./codeBlocks";
  // Item 770: a page a reply wrote, drawn where its block stands (a settled reply; a live one says it is coming).
  import { replyPages } from "../lib/replyPages";
  import { trackViewport } from "./viewport";
  import { isSend } from "../lib/sendGuard";
  import { helperNote, helperOf } from "../lib/helperCard";
  import { isIncognitoRead } from "../lib/incognitoRead";
  import { subagentCalls } from "../lib/subagent";
  import { arrive, launch, reducedMotion, takeLaunch } from "../lib/sendMotion";
  // Item 1311: the Mac's mid-reply send flight (924, 1084, 1286) on the phone.
  import { flyJoinedFrom, joinedCount, landJoined, midLine, PHONE_QUEUED, stillWaiting, type MidSent } from "./phoneJoinFlight";
  import { endedMid, midShownLine, restartMid } from "./midHeld";
  import { drawnLive, liveBaseOf, type JoinedSeen, type LiveBase } from "./midTurnRead";
  import { noteLeft } from "../lib/midBrighten";
  import { drawerDecode } from "./drawerDecode";
  import type { ApprovalRequest, AskQuestion, DocumentInput, ImageInput, SessionEvent, TurnEvent } from "../lib/types";
  import { badgeOf, extOf, looksLikeText, MAX_TEXT_BYTES, notebookText, routeOf } from "../lib/attachKinds";
  import MessageMenu from "./MessageMenu.svelte";
  import PassStatusView from "./PassStatus.svelte";
  import { passEvent, passRunningRead, passStarted, type PassStatus } from "./passStatus";
  import RailSheet from "./RailSheet.svelte";
  import PushRow from "./PushRow.svelte";
  import { browserEnv, pushHost, refreshPush, supportHere, syncBadge, watchPushTaps } from "./push";
  import { VIEW_BEAT_MS, ViewingTracker, viewSay, viewedChat } from "./viewing";
  import { Hand, atEnd } from "./hand";
  import { sendJumps } from "../lib/sendScroll";
  import { chatPlaceOf, loadChatPlaces, saveChatPlaces, withChatPlace } from "./chatPlaces";
  import { installSwipeOpen } from "./swipeOpen";
  import { boxAfterRewind, rewoundText } from "./rewindBack";
  import JumpLatest from "./JumpLatest.svelte";
  import { jumpLook } from "./jumpLook.svelte";
  import { NEVER_STARTED, loadUnsettled, sameCount, saveUnsettled, settle, withOut, type Unsettled } from "./unsettled";
  import { NOTIFICATIONS_ROW, PUSH_SHEET, pushOpened } from "./pushSheet";
  import ContextSheet from "./ContextSheet.svelte";
  import RunningSheet from "./RunningSheet.svelte";
  import JobsSheet from "./JobsSheet.svelte";
  import Dock from "./Dock.svelte";
  import HapticTap from "./HapticTap.svelte";
  import HapticOver from "./HapticOver.svelte";
  import P2Icon from "./P2Icon.svelte";
  import HomeSources from "./HomeSources.svelte";
  import { chipGroups, dockBadges, drawerGroups, groupChats, loadShell, projectHue, relWhen, saveShell, treeGroups, type PhoneTab } from "./phoneShell";
  import { hapticsOn, setHaptics } from "./haptics";
  // Item 800: saved prompts after a `/` in the chat's, an aside's and a job's box.
  import { promptBox, setPhonePrompts } from "./promptBox";
  import { typedMathBox } from "../lib/typedMathBox.svelte"; // Item 1250: typed maths, as the Mac's composer
  // Item 763 H8: Home, the phone's first screen.
  import HomeFirst from "./HomeFirst.svelte";
  import NewChatCard from "./NewChatCard.svelte"; // Item 1065: New chat 1 (his round-2 pick)
  import { LANES, churnAt, dropIn, emptyLanes, joinParts, laneCount, laneDone, laneSoFar, searchingPlaces, loadRecentSearches, otherWithHits, pushRecentSearch, saveRecentSearches, modeOf, type CardRow } from "./screens1065";
  import JobChatCard from "./JobChatCard.svelte";
  import { parseRepeat, parseWatch, type WatchPrefill } from "./jobs";
  import UsageLine from "./UsageLine.svelte";
  // Item 824: the Context and Plan card (design B, Dials) as a bottom sheet.
  import PlanDials from "../lib/PlanDials.svelte";
  import { dialWindow, staleTag, stopLine, type DialFigures } from "../lib/planDials";
  import { codexChip, engineDials, enginePlan } from "../lib/codexPlan";
  import MicButton from "./voice/MicButton.svelte";
  // Item 334: the speech test panel, behind a link in the Hosts sheet.
  import SpeechTest from "./voice/SpeechTest.svelte";
  import NotesSheet from "./NotesSheet.svelte";
  import NightshiftSheet from "./NightshiftSheet.svelte";
  import FeedbackSheet from "./FeedbackSheet.svelte";
  import AsideSheet from "./AsideSheet.svelte";
  import BackgroundWait from "../lib/BackgroundWait.svelte"; // Item 1285: the Mac's background-step card.
  // Item 1294b: the Mac's L2 limit card (his pick, blocker 2722) and the sent Continue drawn as a card.
  import LimitCardView from "../lib/LimitCard.svelte";
  // Item 1294d: the card's brackets and stroked icons, which the Mac gets from app.css.
  import "./limitPhone.css";
  // Item 1294e: app.css's button grammar (`.ns-btn`) for every Mac component the phone mounts.
  import "./nsBtnPhone.css";
  import { parseResumeMessage } from "../lib/resumeBubble";
  import type { LimitCard as MacLimitCard } from "../lib/transcriptSource.svelte";
  import { liveGrowth, phoneBgWait } from "./bgWaitPhone";
  import { OLDER_MAC_CONTINUE, phoneAsideLimitModel, phoneChatLimitModel, phoneLimitNote } from "./limitModel"; // full review should-fix 3
  import PendingPhone from "./PendingPhone.svelte";
  import BatchRows from "./BatchRows.svelte";
  import { asideRunsOf, runsFor, type BatchRun } from "../lib/batchRun";
  import CouncilSheet from "./CouncilSheet.svelte";
  import ChangesSheet from "./ChangesSheet.svelte";
  import { changesLine, turnChanges, type FileChange } from "./turnChanges";
  import ChatMenu from "./ChatMenu.svelte";
  import { readNever, setNeverOn } from "./autoCompactPhone"; // item 1063
  import { answerSwap, readSwap } from "./busySwapPhone"; // item 1271
  import { SWAP_AT, newestContext, swapDetail, swapTip, swapTitle, type BusyOffer } from "../lib/busySwap";
  import { liveCompactLine, undoGoesTo, undoneToast, type ChatFloor } from "../lib/autoCompact"; // item 1063
  // Item 1173: a compacted chat seen two ways on the phone too — the Summary the model started from, or every turn.
  import { liveCompaction } from "../lib/autoCompact";
  import { partsOf, setView, viewOf, wholeOf, type ChatView } from "../lib/fullHistory.svelte";
  // Item 1356 (phone): each view keeps its own place, by turn, as on the Mac.
  import { nearestTurn, placeIn, saveViewPlace, topFor, viewPlaceOf, type ViewPlace } from "../lib/viewPlace";
  import CompactSummary from "../lib/CompactSummary.svelte";
  import ContextViewSwitch from "../lib/ContextViewSwitch.svelte";
  import RulesSheet from "./RulesSheet.svelte";
  import { asideKey, connectorWords, type RuleForm } from "./rules";
  import { chatSheetSub, escapeLayer, fitVisual } from "./sheetLayout";
  import Hosts from "./Hosts.svelte";
  import { PLAYWRIGHT_BUTTONS, PLAYWRIGHT_DECLINED, playwrightAction } from "../lib/playwright";
  import { stuckView } from "../lib/stuck";
  import { SECRET_DECLINED, secretView, type BwApi } from "../lib/secret";
  import { DRIVE_DECLINED, DRIVE_HEAD, DRIVE_NO_WHY, DRIVE_PHONE, driveWhy } from "../lib/drive";
  import SecretAsk from "./SecretAsk.svelte";
  // Item 1032: the X on a reply's open question (the phone's form of the Mac's question card's X).
  import { loadPhoneDismissed, phoneAskX, savePhoneDismissed, toggled } from "./askDismissPhone";
  import { droppedSinceLastWord } from "../lib/askTag";
  import { phoneStaged, type PhoneCardActs } from "./phoneAskCard";
  // Item 1056 (blocker 2407): the running turn's question form gets the X too — folded, then answered "dismissed".
  import { FORM_DISMISSED_REASON, makeFormDismisser } from "../lib/askFormDismiss";
  // Item 300 (wave 8B F1): the drawer follows the finger; Recents and Projects.
  import { dragAxis, drawerX, fingerSpeed, settleOpen } from "./client";
  import { UNFILED, lastActive as chatWhen, projectSummaries, recentRows } from "./recents";
  import ProjectsSheet from "./ProjectsSheet.svelte";
  // Item 572 (Filament IV stage 11): the phone's own look, the context dial.
  import { applyLook, cacheLeft, contextLine, hostLook, kTokens, loadCtxLimits, loadLook, saveCtxLimits, saveLook, type ContextLine, type Look } from "./look";
  // Wave O: the cache chip's price and tooltip, as the Mac's.
  import { newestReply, phoneCache } from "./cacheChip";
  import { phoneCarryTokens } from "../lib/asideCarry";
  import { nextIsPinned, nextUpdates, updatesLabel } from "./asideUpdates";
  import { draftSendTokens } from "../lib/draftCost";
  import type { CacheRatesWire } from "../lib/cachePrice";
  import ContextDial from "../lib/ContextDial.svelte";
  import { fixedPrefixOf, MEASURED_NEXT, rememberPrefix } from "../lib/prefixEstimate";
  import ProjectPage from "./ProjectPage.svelte";
  import {
    PROBE_MS,
    chooseHost,
    forgetHost,
    guessRole,
    hostName,
    loadHosts,
    whereLine,
    missingSentence,
    mixedBlocked,
    nextHeldFor,
    offlineLine,
    order,
    pair,
    pairLink,
    routeFor,
    saveHosts,
    settleRole,
    type HostEntry,
    type HostRole,
    type Hosts as HostMap,
    type Tried,
  } from "./hosts";
  import { halvesFromHash, keepStored, manifestHref, setManifest } from "./homeScreen";
  import { HOME_PLACE, heldTap, joinDraft, loadPlace, placeFromHash, placeHash, plainError, samePlace, savePlace, triable, type Place } from "./place";
  import { NO_PROJECT, callProject, notesProject, openedProject, placeProject, resolveAsk, unresolvedAsk } from "./screenProject";
  import { calmNotice, LATE_NOTICE_MS, NEW_CHAT_TURN, noticeFor, turnEndedFor, type EndedTurn } from "./turnNotice";
  import { unsavedDrafts, writesInFlight } from "./client";
  import {
    atRisk,
    keptSheet,
    saveAwayResume,
    saveResume,
    schemeVerdict,
    scrollBy,
    scrollPlace,
    takeAwayResume,
    takeResume,
    unkeptText,
    type NotesPlace,
    type Resume,
    type RowBox,
    type Scheme,
    type ScrollPlace,
  } from "./schemeReload";

  // ---- the hosts and the connection (wave 3: the Mac and Away) ------------
  /** The page's own origin; empty outside a browser. */
  const origin = typeof location === "undefined" ? "" : location.origin;
  /** The paired hosts, each a base URL and its own token (`hosts.ts`). */
  let hosts = $state<HostMap>({});
  // Item 604: the Home Screen icon starts with every paired host (its
  // manifest's start_url, `homeScreen.ts`), kept up as pairings change.
  $effect(() => {
    if (typeof document !== "undefined") setManifest(document, manifestHref(hosts, origin));
  });
  /** The host answering now: the state, the stream and the lists are its. */
  let active = $state<HostRole | null>(null);
  /** What the last host choice found on the hosts it did not take. */
  let tried = $state<Tried[]>([]);
  /** The host being tried right now, for the offline bar. */
  let trying = $state<HostRole | null>(null);
  const paired = $derived(order(hosts));
  /** Voice talks to the page's own host (its socket is built from the
   *  page's address), so the mic is offered only when that host answers. */
  const micToken = $derived(active && hosts[active]?.base === origin ? hosts[active]!.token : null);
  let box = $state<HTMLTextAreaElement | null>(null);
  let paste = $state("");
  /** One client per paired host. */
  const clients = $derived.by(() => {
    const out: Partial<Record<HostRole, Client>> = {};
    for (const r of paired) out[r] = new Client(hosts[r]!.token, hosts[r]!.base === origin ? "" : hosts[r]!.base);
    return out;
  });
  // Item 1259: an email the model drafted is the Mac's card in the phone's replies and asides; its Save and Send run
  // on the Mac through the listener, signed by this phone (`phoneDraftEmails.ts`).
  if (typeof document !== "undefined") installDraftEmails(phoneDraftDeps(() => clients.mac ?? null));
  /** Item 739: every paired host's push routes (`push.ts`). */
  const pushHosts = $derived(paired.map((r) => pushHost(r, { token: hosts[r]!.token, base: hosts[r]!.base === origin ? "" : hosts[r]!.base })));
  /** Item 739, at the page's open and each time it is shown again: hand
   *  the subscription to the hosts again if he turned push on here (a key
   *  the away server took since, a host paired since), and set the icon's
   *  badge from their counts. Asks nothing; nothing where push is not on. */
  function pushCatchUp(refresh: boolean) {
    if (supportHere() !== "ok" || pushHosts.length === 0) return;
    const env = browserEnv();
    if (!env.remembered()) return;
    void (refresh ? refreshPush(env, pushHosts) : Promise.resolve(null)).then(() => syncBadge(env, pushHosts)).catch(() => {});
  }
  /** Item 1170: the chat he is looking at, told to every paired host so it sends no push for it. */
  let pageVisible = $state(typeof document === "undefined" || document.visibilityState === "visible");
  let pageFocused = $state(typeof document === "undefined" || document.hasFocus());
  const viewing = new ViewingTracker(() => paired.map((r) => viewSay({ token: hosts[r]!.token, base: hosts[r]!.base === origin ? "" : hosts[r]!.base })));
  $effect(() => {
    viewing.set(viewedChat({ chat: chatId, home, visible: pageVisible, focused: pageFocused }));
  });
  $effect(() => {
    const seen = () => {
      pageVisible = document.visibilityState === "visible";
      pageFocused = document.hasFocus();
    };
    const t = setInterval(() => {
      seen();
      viewing.beat();
    }, VIEW_BEAT_MS);
    const gone = () => (pageVisible = false);
    document.addEventListener("visibilitychange", seen);
    window.addEventListener("focus", seen);
    window.addEventListener("blur", seen);
    window.addEventListener("pagehide", gone);
    window.addEventListener("pageshow", seen);
    return () => {
      clearInterval(t);
      document.removeEventListener("visibilitychange", seen);
      window.removeEventListener("focus", seen);
      window.removeEventListener("blur", seen);
      window.removeEventListener("pagehide", gone);
      window.removeEventListener("pageshow", seen);
      viewing.set(null);
    };
  });
  /** Item 993f: why a card's action cannot reach the Mac now (it runs only there), else null. */
  const refOffline = () =>
    !clients.mac
      ? "Your Mac is not paired with this phone, so nothing can be sent from here."
      : link !== "online" || active !== "mac"
        ? "Your phone is not reaching your Mac right now, so nothing can be sent from here. Your words are kept."
        : null;
  /** The active host's client. */
  const client = $derived(active ? (clients[active] ?? null) : null);
  // Item 800: the host's saved prompts, read on connect and when the page
  // comes back (he may have added one on the Mac meanwhile).
  $effect(() => {
    const c = client;
    if (!c) return;
    const read = () => void c.savedPrompts().then(setPhonePrompts).catch(() => setPhonePrompts([]));
    read();
    const back = () => document.visibilityState === "visible" && read();
    document.addEventListener("visibilitychange", back);
    return () => document.removeEventListener("visibilitychange", back);
  });
  /** `online` while the event stream is open; `off` after every paired
   *  host answered 401 (the token is wrong — a new scan is the way back). */
  let link = $state<"connecting" | "online" | "offline" | "off">("connecting");
  /** Item 1096: hosts whose reads have gone 3 s without an answer (`stall.ts`); the bar says so at once. */
  let stalledBases = $state<string[]>([]);
  $effect(() => stalls.subscribe((now) => (stalledBases = [...now])));
  let failures = 0;
  let abort: AbortController | null = null;
  /** Item 1042: an event stream is open, and when it last said anything. */
  let streamOpen = false;
  let streamAt = 0;
  /** Item 1043: a burst of `synced` events (one per file of a push) re-reads once. */
  const SYNCED_SETTLE_MS = 800;
  let syncedSoon: ReturnType<typeof setTimeout> | null = null;
  /** Bumped to end a stream loop (a new pairing, Try again). */
  let loopId = 0;
  /** Wakes the loop from its wait between tries (Try again). */
  let wake: (() => void) | null = null;
  /** The host the drawer's lists were last read from. */
  let lastActive: HostRole | null = null;
  /** When the preferred host was last probed while another answered. */
  let lastPreferProbe = 0;

  // ---- what the Mac says ---------------------------------------------------
  let remote = $state<RemoteState>({ project: null, active_chat: null, busy: false, connected: false, engine: null, pending: [] });
  /** The state of the host whose chat is on screen when that is not the
   *  answering host (wave 3 B2, 132 finding g): polled while one of its
   *  chats is shown, so its approval prompts and limit pause show here. */
  let otherState = $state<RemoteState | null>(null);
  let projects = $state<ProjectRow[]>([]);
  /** Chats by project id; `""` is the open project's when the Mac has
   *  none (its unfiled chats). */
  let chatsBy = $state<Record<string, ChatRow[]>>({});
  let expanded = $state<Record<string, boolean>>({});

  // ---- what the phone shows -------------------------------------------------
  /** The chat on screen, or `null` for a new chat. */
  let chatId = $state<string | null>(null);
  /** The project of the chat on screen when it is not the one open on the
   *  Mac (read-only here: sending would switch his desktop's project). */
  let chatProject = $state<string | null>(null);
  /** The chat's own project, named on every call for it (item 300, A29;
   *  blocker 1092's default: the phone keeps its own place). `chatProject`
   *  above is the display's "not the host's active one"; this never
   *  follows the host. `null` only where the host lists no id (the Mac's
   *  unfiled chats). */
  let chatPid = $state<string | null>(null);
  /** Item 303: the project a chat was opened with that could not be read
   *  yet (`unfiled` before the project list loaded), resolved by the
   *  `$effect` below once the list arrives (`resolveAsk`). */
  let asked: { chat: string; project: string } | null = null;
  /** The host whose chat is on screen (wave 3): a chat belongs to the host
   *  that listed it, and its sends, actions and reads go there even when
   *  the other host is the one answering. Null for a new chat. */
  let chatHost = $state<HostRole | null>(null);
  /** The chat's label as the drawer had it, for when its host's list is
   *  not the one loaded. */
  let chatLabel = $state<string | null>(null);
  /** The project a new chat starts in; `null` is the Mac's open project. */
  let newProject = $state<string | null>(null);
  /** A new chat was sent and the Mac has not yet named its id. */
  let pendingNew = $state<{ before: string | null } | null>(null);
  /** Set once he picks a screen, so the first state read does not move him. */
  let chose = false;
  /** Item 763 H8: Home, the phone's first screen, is showing (over the chat). */
  let home = $state(false);
  /** The page's URL named no place when it opened (an icon launch, a
   *  pairing link): it opens on Home. A reload keeps the chat it was on. */
  let startHome = false;
  /** Item 1348: the kept chat was put on screen at mount, before any read, so the first frame is it (not Home,
   *  not an empty new chat); the first `openChat` still reads it in full. */
  let preOpened = false;
  /** The chat he was in before Home, for its "Back to" row. */
  let homeResume = $state<{ chat: string; project: string | null; label: string | null } | null>(null);
  let events = $state<SessionEvent[]>([]);
  let live = $state<LiveTurn | null>(null);
  /** Item 1184: the live turn that ended, still drawn until a read of the log has it. */
  let endedLive: LiveTurn | null = null;
  /** Item 1283: the screen when that turn ended — a read holds the turn when it moves past this (`holdsEnded`). */
  let endedShown: SessionEvent[] = [];
  /** Item 1283: the screen when the running turn's first event came (before any of its record): the base a read
   *  must move past to hold it — a mid-turn read may already have drawn part of it. */
  let turnBase: SessionEvent[] | null = null;
  /** Item 1316 (1): the log when the live fold started (its chat's, else null), whether the fold saw the turn from
   *  its start with no gap since, and the messages it took with when the phone heard them — what a mid-turn read
   *  leaves out (`midTurnRead.ts`), so nothing the live reply draws is drawn twice. */
  let liveBase = $state<LiveBase | null>(null);
  let liveWhole = $state(false);
  let joinedSeen = $state<JoinedSeen[]>([]);
  /** The live fold starts here (a send from this page, or a turn's first event). */
  function startLiveFold(whole: boolean, chat: string | null) {
    liveBase = chatId !== null && chat === chatId ? liveBaseOf(chatId, events) : null;
    liveWhole = whole;
    joinedSeen = [];
  }
  /** Item 1283: ended replies whose record had not landed when a new turn started in the chat — drawn, finished,
   *  above the new one until a read holds them (~~the new turn's first event dropped them~~), as the Mac holds its. */
  let heldEnded = $state<{ chat: string; turn: LiveTurn; shown: SessionEvent[] }[]>([]);
  /** Item 1283: the turn's-end re-read that owns the chat now; a newer turn's end takes over. */
  let endedLoop: symbol | null = null;
  /** The chat whose turn the page started (300 A16/B2): the turn-end toast
   *  asks this, not the host's current chat, which a send moves before the
   *  page reads it again. A turn started elsewhere (the Mac, a curl) leaves
   *  it null, and the host's current chat at the end names it. */
  let turnChat: string | null = null;
  /** 300 review 2: a turn the state read saw end before its notice came,
   *  and when a notice last came (one that came first leaves none). */
  let endedTurn: EndedTurn | null = null;
  let noticedAt = 0;
  let toast = $state<string | null>(null);
  /** The chat a toast opens on a tap (300 A16), or null. */
  let toastChat = $state<string | null>(null);
  let error = $state<string | null>(null);
  /** The host's full sentence behind `error`, shown on a tap (A14). */
  let errorDetail = $state<string | null>(null);
  let showDetail = $state(false);
  /** The held message whose ✕ asks where it goes (A36). */
  let heldAsk = $state<string | null>(null);
  let draft = $state("");
  let queue = $state<Queued[]>(loadQueue());
  /** Item 1170: his messages sent from here and not yet in the chat's log (`unsettled.ts`). */
  let unsettled = $state<Unsettled[]>(loadUnsettled());
  /** The host's last words about a turn (a `turn-notice` other than "the turn ended"): a failed send's reason. */
  let lastNotice: { text: string; at: number } | null = null;
  let scroller = $state<HTMLElement | null>(null);
  /** Rows at or past this index arrived while he watched and rise in. */
  let enterFrom = $state(0);
  let drawer = $state(false);
  let search = $state("");
  let sheet = $state<
    | null
    | "chat"
    | "rename"
    | "project"
    | "message"
    | "rail"
    | "running"
    | "jobs"
    | "delete"
    | "notes"
    | "aside"
    | "council"
    | "newproject"
    | "hosts"
    | "compact"
    | "nightshift"
    | "speech"
    | "changes"
    | "rules"
    | "feedback"
    | "dials"
    | "chapters"
    | "push"
  >(null);
  /** Item 743: the rule form he left open in the rules sheet, by chat
   *  (`""` with no chat open) — kept while the page lives, so a dismissed
   *  sheet reopens on the same half-made rule. */
  let ruleForms = $state<Record<string, RuleForm | null>>({});
  function openRules() {
    sheet = "rules";
    sheetTall = true;
  }
  /** Item 743: calls he answered "Not now — carry on", by chat, so the
   *  card that returns says it is the one he set aside. */
  let setAside = $state<Record<string, string[]>>({});
  /** Item 742: the reply whose Changes sheet is open (chat + its first
   *  event), and per reply the file he was on and the files opened to
   *  every line — kept while the page lives, so reopening lands there. */
  let changesKey = $state<string | null>(null);
  let changesAt = $state<Record<string, number>>({});
  let changesAll = $state<Record<string, string[]>>({});
  const changesFiles = $derived.by(() => {
    if (sheet !== "changes" || !changesKey) return [];
    // Item 1297c: an aside's Changes row (its key `aside:<chat>:<seq>`, an earlier aside's `aside-past:<chat>:<i>`).
    const ak = asideChangesTools(changesKey);
    if (ak) return turnChanges(ak);
    const r = rows.find((x) => x.kind === "assistant" && `${chatId}:${x.indexes[0]}` === changesKey);
    return r && r.kind === "assistant" ? turnChanges(r.tools) : [];
  });
  function openChanges(key: string) {
    // Full review should-fix 4: an aside's Changes comes back to the aside where he was (every view keeps its place).
    if (sheet === "aside") asideReturn = { tall: sheetTall, top: sheetEl?.scrollTop ?? 0 };
    changesKey = key;
    sheet = "changes";
    sheetTall = true;
  }
  /** The `.sheet` scroller (its content swaps; the element stays while a sheet is up). */
  let sheetEl = $state<HTMLElement | null>(null);
  /** Full review should-fix 4: the aside sheet's height and scroll when its Changes was opened, put back on return. */
  let asideReturn: { tall: boolean; top: number } | null = null;
  /** Back from an aside's Changes: the same sheet, its lists as they were (no blank re-read), at the same scroll. */
  async function backToAside(): Promise<void> {
    const back = asideReturn;
    asideReturn = null;
    changesKey = null;
    sheetTall = back?.tall ?? false;
    sheet = "aside";
    await tick();
    if (back && sheetEl) sheetEl.scrollTop = back.top;
    // Fresh rows after (the place is kept: the re-read only changes what moved).
    if (chatId) void readAsidePast(chatId);
  }
  /** Item 1297c: the calls behind an aside's Changes row, by its key; null for a chat reply's key. */
  function asideChangesTools(key: string): ToolRow[] | null {
    const live = /^aside:(.+):(\d+)$/.exec(key);
    if (live) {
      const a = asides[live[1]];
      return a && String(a.seq) === live[2] ? (a.tools ?? []) : [];
    }
    const past = /^aside-past:(.+):(\d+)$/.exec(key);
    if (past) return past[1] === chatId ? (asidePast?.[Number(past[2])]?.tools ?? []) : [];
    return null;
  }
  // ---- wave 2C: notes, asides, council, new project, search, gestures ----
  /** The notes sheet opens on this note (a search hit), else its list. */
  let notesStart = $state<{ scope: NoteScope; name: string } | null>(null);
  /** The project the notes sheet works in, fixed when it opens (300 B1):
   *  the project on screen, never the host's open one, which a turn
   *  elsewhere moves while he types. `null`: the host lists no projects. */
  let notesPid = $state<string | null>(null);
  /** A note open or edited: the sheet takes more of the screen. */
  let sheetTall = $state(false);
  /** The aside asked from this page, per chat; folded from `aside-event`s. */
  let asides = $state<Record<string, Aside>>({});
  /** Item 1217: the card each aside waits on, by its exchange's number (the Mac's `aside-ask`, relayed). */
  let asideCards = $state<Record<number, ApprovalRequest>>({});
  let asidePast = $state<PastAside[] | null>(null);
  /** Item 1266: the sheet's thread list as the host sent it, for what the next ask re-sends. */
  let asideList = $state<(AsideThread | AsideRow)[] | null>(null);
  /** Deltas whose exchange this page has not been told the number of yet
   *  (one can arrive a moment before the 202 does; 2A's note): kept a few
   *  seconds, then dropped — the end's whole answer heals any gap. */
  let asideEarly: { ev: AsideEvent; at: number }[] = [];
  let asideProblem = $state<string | null>(null);
  let councilProblem = $state<string | null>(null);
  let projName = $state(loadDraft("newproject:name"));
  let projInstructions = $state(loadDraft("newproject:instructions"));
  let projProblem = $state<string | null>(null);
  let projBusy = $state(false);
  let searchScope = $state<SearchScope>("all");
  /** Item 1065: the New chat card's open row (a composer chip opens its row too). */
  let ncOpen = $state<CardRow | null>(null);
  /** Bumped each time the New chat page comes up (it stays mounted under Home): the card's lock-on, its headline's
   *  decode and the page's rise replay then, not at page load. */
  let ncKey = $state(0);
  let ncWas = false;
  $effect(() => {
    const on = !home && chatId === null;
    if (on && !ncWas) ncKey++;
    ncWas = on;
  });
  /** Item 1065, Search 2: every scope searched at once — one lane per tile, each with its own answer. */
  let lanes = $state(emptyLanes());
  // Item 1353: a lane still reading its parts has no whole answer yet; its parts show as "so far" (`soFar`).
  const found = $derived<SearchResult | null>(laneDone(lanes[searchScope]));
  const searching = $derived(lanes[searchScope].busy);
  const searchProblem = $derived(lanes[searchScope].problem);
  /** Item 1352 issue 21: hits a place that answered first can show while the tile he is on still scans. */
  const soFar = $derived(laneSoFar(searchScope, lanes));
  /** The list drawn: the tile's own answer, else what has come in so far. */
  const listed = $derived<SearchResult | null>(found ?? soFar?.result ?? null);
  const placesBusy = $derived(LANES.filter((l) => lanes[l.scope].busy).length || 3);
  let recentSearches = $state<string[]>(loadRecentSearches());
  /** The scanning tiles' churning digits: a clock that runs only while a lane scans. */
  let churnT = $state(0);
  $effect(() => {
    if (!LANES.some((l) => lanes[l.scope].busy)) return;
    const t0 = performance.now();
    const id = setInterval(() => (churnT = performance.now() - t0), 70);
    return () => clearInterval(id);
  });
  let searchTimer: number | null = null;
  let searchAbort: AbortController | null = null;
  /** A pull-to-refresh in progress: how far, and where. */
  let pullBy = $state(0);
  let pullWhere = $state<"chat" | "drawer">("chat");
  let refreshing = $state(false);
  /** A drag on the sheet (down, to dismiss). */
  let sheetDy = $state(0);
  /** What the message menu is open on (wave 1C). */
  let menuOn = $state<{ row: Row; part: TextPart | null; tool: ToolRow | null } | null>(null);
  /** The rail as the Mac last said, and why it could not be read. */
  let rail = $state<Rail | null>(null);
  /** The Context page (wave 2B), full screen over the chat. */
  let contextOn = $state(false);
  let railProblem = $state<string | null>(null);
  let running = $state<Running | null>(null);
  /** Item 1013: the Dream / Capture he pressed here — working, then its result until he closes it. */
  let passStatus = $state<PassStatus | null>(null);
  let runningProblem = $state<string | null>(null);
  let usage = $state<Usage | null>(null);
  /** Photos in the composer, scaled and base64'd (wave 1C). Page state
   *  only: a photo is too big for localStorage, so a reload drops it —
   *  his text, which is small, is the draft that persists. */
  let photos = $state<{ id: number; image?: ImageInput; doc?: DocumentInput; url: string }[]>([]);
  /** The wire halves of what is in the composer (item 277: files too). */
  const imagesOf = (list: typeof photos) => list.flatMap((p) => (p.image ? [p.image] : []));
  const docsOf = (list: typeof photos) => list.flatMap((p) => (p.doc ? [p.doc] : []));
  let photoSeq = 0;
  let picker = $state<HTMLInputElement | null>(null);
  /** The chat just moved to the trash, offered back until dismissed. */
  let trashed = $state<{ id: string; label: string; project: string | null; host: HostRole | null } | null>(null);
  let renameText = $state("");
  let openTools = $state<Record<string, boolean>>({});
  // Item 977: boxes whose hidden calls he asked to see.
  let revealedTools = $state<Record<string, boolean>>({});
  /** The gap the chat's pull opens above the first message (300 A6). */
  const pullGap = $derived(pullWhere === "chat" ? (refreshing ? 52 : Math.round(pullBy)) : 0);
  /** Agent cards whose subagent steps are open (300 A1), by call id. */
  let openSteps = $state<Record<string, boolean>>({});

  const activePid = $derived(projects.find((p) => p.active)?.id ?? "");
  /** Item 556: the chats whose turns run on the host, from `/api/running`
   *  (read again each time the drawer or the Projects page opens); the
   *  desktop's open chat by the live `busy` flag, which is never stale. */
  const runningIds = $derived.by(() => {
    const ids = new Set((running?.chats ?? []).flatMap((c) => (c.chat ? [c.chat] : [])));
    if (remote.active_chat) {
      if (remote.busy) ids.add(remote.active_chat);
      else ids.delete(remote.active_chat);
    }
    return ids;
  });
  $effect(() => {
    if (!(drawer || projectsView) || link !== "online") return;
    untrack(() => {
      if (client && hasFeature(remote, "running")) void refreshBudget();
    });
  });
  /** The host lists No project as a project (serve, Away); the Mac's own
   *  listener does not, and refuses `unfiled` on its chat routes. */
  const listsUnfiled = $derived(projects.some((p) => p.id === NO_PROJECT));
  /** A chat in No project on a host that cannot address it while another
   *  project is open (300 review 1): read-only, no "new chat there". */
  const unaddressable = $derived(chatProject === NO_PROJECT && !listsUnfiled);
  // Item 1316 (1): ~~`transcriptRows(events)`~~ — a read that lands mid-turn holds what the live reply draws; those
  // rows are left out while it is drawn (`midTurnRead.ts`). The log itself (`events`) is unchanged: every count and
  // every action still reads it whole.
  const liveDrawn = $derived.by(() =>
    liveHere && live ? drawnLive(events, { chat: chatId, base: liveBase, joined: joinedSeen, whole: liveWhole, compacted: live.compacted }) : new Set<number>(),
  );
  const rows = $derived(transcriptRows(events, liveDrawn));
  // Item 1205: a rewind (or Remove) since the newest reply's question: its box is not the open card — his
  // rewound answer is back in the box, as on the Mac (`pendingAsk`).
  const askDropped = $derived(droppedSinceLastWord(events));
  // Item 1173: the live compaction's chapter key, the chat's parts (the last reply's usage is the live part), and in
  // Model's view the first row drawn — the first one logged after the live compaction.
  const fhLive = $derived(liveCompaction(events));
  const fhLiveKey = $derived(fhLive ? `hand_off:${fhLive.index}` : null);
  const fhParts = $derived.by(() => {
    const last = [...events].reverse().find((e) => e.event === "assistant_message" && e.usage) as { usage?: { input_tokens: number; output_tokens: number } } | undefined;
    return partsOf(events, last?.usage ? last.usage.input_tokens + last.usage.output_tokens : null);
  });
  const fhFloor = $derived.by(() => {
    if (!fhLive || fhParts.length === 0 || viewOf(chatId) !== "model") return 0;
    const at = rows.findIndex((r) => (r.kind === "user" ? r.index : r.kind === "assistant" ? r.indexes[0] : -1) > fhLive.index);
    return at < 0 ? rows.length : at;
  });
  // Item 842: the chat's chapters (item 799's marks), with the names he gave
  // them on the Mac — read from the chat's log, so both say the same — drawn
  // as dividers between rows (`placeOnRows`); a removed one is not drawn.
  const chapterRows = $derived.by(() => {
    if (!chatId) return { before: new Map<number, ShownChapter[]>(), tail: [] as ShownChapter[] };
    const shown = withEdits(chaptersOf(events, liveFlags(events)), logEdits(events)).filter((c) => !c.removed);
    const ranges = rows.map((r) =>
      r.kind === "user" ? { first: r.index, last: r.index } : r.kind === "assistant" ? { first: r.indexes[0], last: r.indexes[r.indexes.length - 1] } : null,
    );
    return placeOnRows(ranges, shown);
  });
  // Item 799 (2026-11-23): the phone's contents list — the dividers above, in
  // the order they are drawn; a tap scrolls to one (the Mac's Contents pill).
  const chapterList = $derived(phoneContents(chapterRows, rows.length));
  /** The entry the view was in when the list opened (the "you are here" bar). */
  let chapterHere = $state<number | null>(null);
  function chapterTops(): (number | null)[] {
    const el = scroller;
    if (!el) return chapterList.map(() => null);
    const base = el.getBoundingClientRect().top - el.scrollTop;
    return chapterList.map((c) => {
      const d = el.querySelector<HTMLElement>(`[data-chapter="${CSS.escape(c.key)}"]`);
      return d ? d.getBoundingClientRect().top - base : null;
    });
  }
  function openChapters() {
    chapterHere = scroller ? currentChapter(chapterTops(), scroller.scrollTop + 60) : null;
    sheet = "chapters";
  }
  /** Scroll to a chapter's divider (`null`: the top of the chat), clear of the header. */
  function jumpToChapter(key: string | null) {
    closeSheet();
    pinGen++; // a chat still pinning to its end lets go
    void tick().then(() => {
      const el = scroller;
      if (!el) return;
      const d = key === null ? null : el.querySelector<HTMLElement>(`[data-chapter="${CSS.escape(key)}"]`);
      const top = d ? d.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop - 12 : 0;
      el.scrollTo({ top: Math.max(0, top), behavior: reducedMotion() ? "auto" : "smooth" });
    });
  }
  const currentChat = $derived.by(() => {
    if (!chatId) return null;
    const list = chatsBy[chatProject ?? activePid] ?? [];
    return list.find((c) => c.id === chatId) ?? null;
  });
  const title = $derived(chatId ? (currentChat?.label ?? chatLabel ?? "Chat") : "New chat");
  /** The chat on screen is the answering host's (or a new chat). */
  const sameHost = $derived(chatHost === null || chatHost === active);
  /** The host a chat-addressed call goes to, and its client. */
  const chatRole = $derived(routeFor(chatHost, active));
  const chatClient = $derived(chatRole ? (clients[chatRole] ?? null) : null);
  /** Item 300 (A3): the host a chat's words name — "the Mac" or "Away" —
   *  so the page never says "the Mac" while it talks to Away. */
  const hostWord = $derived(hostName(chatRole ?? active ?? "mac"));
  const HostWord = $derived(hostWord === "the Mac" ? "The Mac" : hostWord);
  /** The host the page talks to now (rail, running, search, projects): its words in a sentence's first place. */
  const ActiveWord = $derived(active === "away" ? "Away" : "The Mac");
  const projectName = (pid: string | null) =>
    pid === null || pid === activePid ? (remote.project ?? projects.find((p) => p.active)?.name ?? "Unfiled") : (projects.find((p) => p.id === pid)?.name ?? (pid === NO_PROJECT ? "No project" : "project"));
  /** A wave-1 host takes actions and sends on any chat, opening it on the
   *  Mac first (blocker 665's default); an older one only reads a chat in
   *  another project. */
  const canAct = $derived(hasFeature(remote, "act"));
  const readOnly = $derived(unaddressable || (chatProject !== null && chatProject !== activePid && !hasFeature(remote, "send_project")));
  /** A host from before wave 1 would drop a photo without a word. */
  const canPhoto = $derived(hasFeature(remote, "images"));
  // Item 820: the Mac reads the file; a host without the route shows none.
  const canMedia = $derived(hasFeature(remote, "reply_media"));
  $effect(() => {
    const c = client;
    if (!c) return;
    setMediaLoader(async (path, chat) => {
      if (!chat) throw new Error("no chat");
      const m = await c.replyMedia(chat, path);
      return { kind: mediaKindOf(path) ?? "image", mediaType: m.mediaType, size: m.bytes.size, bytes: m.bytes };
    });
  });
  /** And one that takes documents (item 277): PDFs, text, office files. */
  const canFile = $derived(hasFeature(remote, "documents"));
  /** The chat's project to send with when the Mac has another open. */
  const sendProject = $derived(callProject(chatPid, chatProject, activePid, listsUnfiled));
  /** Why the log cannot be changed now: a turn running (the desktop's
   *  controls hide while one runs; the Mac refuses mid-turn, 665). */
  const actBlocked = $derived(
    link !== "online" ? `${HostWord} is unreachable.` : remote.busy ? `A turn is running on ${hostWord} — wait for it to end.` : null,
  );
  /** The live turn belongs to the desktop's running (or open) chat; another
   *  chat's view shows nothing live and re-reads when the turn ends. */
  const liveHere = $derived(
    live !== null &&
      !readOnly &&
      sameHost &&
      ((chatId !== null && chatId === remote.active_chat) || (chatId === null && pendingNew !== null)),
  );
  /** The state of the chat's own host: the answering host's, or the
   *  other's as last polled (null until read). */
  const chatState = $derived(sameHost ? remote : otherState);
  const pendingHere = $derived(
    readOnly || chatId === null || !chatState || chatId !== chatState.active_chat ? [] : chatState.pending,
  );
  /** The other host's turn may be waiting on an approval in a chat this
   *  page is not showing it for (132 g, "at the least" line). */
  const otherWaiting = $derived(!sameHost && otherState !== null && otherState.pending.length > 0 && pendingHere.length === 0);
  // Item 1278b: the batches chats on the chat's host started — read while a chat is open and the page is seen,
  // faster while one runs. The chat shows its own; the aside sheet its asides'.
  let batchAll = $state<BatchRun[]>([]);
  let batchNow = $state(Date.now());
  const batchVia = $derived((sameHost ? client : chatClient) ?? client);
  $effect(() => {
    const via = batchVia;
    const id = chatId;
    if (!via || !id || !pageVisible) return;
    let alive = true;
    let t: ReturnType<typeof setTimeout> | null = null;
    const read = async (): Promise<void> => {
      let fast = false;
      try {
        const rows = await via.batches(id);
        if (!alive) return;
        batchAll = rows;
        batchNow = Date.now();
        fast = rows.some((r) => r.state === "running");
      } catch {
        // Offline or refused: the rows as they were.
      }
      if (alive) t = setTimeout(() => void read(), fast ? 5000 : 20000);
    };
    void read();
    return () => {
      alive = false;
      if (t) clearTimeout(t);
    };
  });
  const batchHere = $derived(runsFor(batchAll, chatId, null, batchNow));
  const batchAsides = $derived(asideRunsOf(batchAll, chatId, batchNow));
  async function stopBatchHere(id: string): Promise<void> {
    const via = batchVia;
    const chat = chatId;
    if (!via || !chat) return;
    await via.batchStop(id, chat);
    try {
      batchAll = await via.batches(chat);
      batchNow = Date.now();
    } catch {
      // The next read has it.
    }
  }
  /** 300 A27: the chat on this host whose turn waits on his answer while
   *  he reads another — a bar names it and opens it. */
  const waitingIn = $derived.by(() => {
    if (!sameHost || readOnly || remote.pending.length === 0 || pendingHere.length > 0) return null;
    const id = remote.pending[0].chat ?? remote.active_chat;
    return id && id !== chatId ? id : null;
  });
  /** Wave B's buttons: the chat's own host serves the op (`canOp`). */
  const opOk = (op: ExtraOp) => canOp(chatState ?? remote, op);
  const opMissing = (op: ExtraOp, older: string) => (opOk(op) ? null : missingSentence((chatState ?? remote).host, older));
  /** A clock for the cards whose words change with time (the limit's
   *  reset, a held call's deadline). */
  let now = $state(Date.now());
  /** The limit pause on the chat shown (item 164), from its host. */
  const limitHere = $derived(
    chatId !== null && chatState?.limit_pause && chatState.limit_pause.chat === chatId ? chatState.limit_pause : null,
  );
  /** Resume was asked before the reset and the host holds it (per chat). */
  let limitSet = $state<Record<string, number>>({});
  let limitBusy = $state(false);
  /** Item 1294b: when this page first saw each pause (the wire has no hit time) — where the ring's fill starts. */
  const limitSeen = new Map<string, number>();
  /** Item 1294b: the phone's pause as the Mac's card reads it (Jarvis): the same ring, countdown and fold. Resume
   *  is the host's own (`resumeLimit`); once set, the card says when it goes (the phone has no cancel op). */
  const limitL = $derived.by((): MacLimitCard | null => {
    const p = limitHere;
    if (!p || !fil) return null;
    return phoneChatLimitModel(p, {
      nowMs: now,
      seen: limitSeen,
      setAt: chatId ? limitSet[chatId] : undefined,
      missing: opMissing("resume_limit", OLDER_MAC_CONTINUE),
      can: opOk("resume_limit") && !limitBusy && link === "online",
      go: () => void resumeLimit(),
    });
  });
  /** Item 1294c: the aside sheet's pause as the Mac's card reads it (Jarvis) — the same L2 ring, countdown and fold as
   *  the chat's and the Mac aside's; Continue is `continueAside` (the Mac's 1290), held by the Mac once set (no cancel
   *  op on the phone). */
  const asideLimitL = $derived.by((): MacLimitCard | null =>
    fil ? phoneAsideLimitModel(chatId ? asides[chatId] : null, { nowMs: now, seen: limitSeen, busy: asideContinuing, online: link === "online", go: () => void continueAside() }) : null,
  );
  let budgetBusy = $state(false);
  const sizes = $derived(replySizes(events));
  // ---- item 572: Filament IV on the phone ----------------------------------
  /** This phone's look (look.ts); main.ts stamped it before the first paint. Item 1066: the Mac's Settings →
   *  Appearance → Layout picks it (`/api/state.look`); the phone keeps the last one it heard for its next first paint. */
  let look = $state<Look>(loadLook());
  const fil = $derived(look === "filament");
  $effect(() => {
    const l = hostLook(remote.look);
    if (l === null || l === look) return;
    look = l;
    saveLook(l);
    applyLook(l);
  });
  /** The header's context line: the newest reply's prompt size and the
   *  cache's time left, from the chat's own log. */
  const ctxLine = $derived<ContextLine>(chatId ? contextLine(events, liveFlags(events), chatId) : { used: null, warmUntil: null });
  // Item 1300: keep the open chat's measured fixed prefix, for a compacted chat with none of its own.
  $effect(() => {
    if (chatId) rememberPrefix(chatId, fixedPrefixOf(events));
  });
  /** Item 786: the desktop's reckoning of the open chat's cache (its
   *  reply, keep-warm pings, asides' reads), when it has told one; the
   *  later of it and the log's reply. */
  let hostWarm = $state<Record<string, number | null>>({});
  const warmUntil = $derived.by(() => {
    const told = chatId ? hostWarm[chatId] : undefined;
    if (told == null) return ctxLine.warmUntil;
    return ctxLine.warmUntil == null ? told : Math.max(told, ctxLine.warmUntil);
  });
  const cacheText = $derived(cacheLeft(warmUntil, now));
  /** Wave O (776's left-out): the chip's price — the newest reply's model's
   *  rates from the chat's host (`GET /api/cache-rates`), read once per model
   *  and again after ten minutes, as the Mac's; no rates, no price. */
  let cacheRatesBy = $state<Record<string, CacheRatesWire | null>>({});
  const cacheRatesAt: Record<string, number> = {};
  const lastReplyHere = $derived(chatId ? newestReply(events, liveFlags(events)) : null);
  $effect(() => {
    const model = lastReplyHere?.model;
    const via = sameHost ? client : chatClient;
    if (!model || !via || !hasFeature(chatState ?? remote, "cache_rates")) return;
    const key = `${via.base} ${model}`;
    if (cacheRatesAt[key] && Date.now() - cacheRatesAt[key] < 10 * 60_000) return;
    cacheRatesAt[key] = Date.now();
    void via
      .cacheRates(model)
      .then((r) => (cacheRatesBy = { ...cacheRatesBy, [key]: r }))
      .catch(() => {
        // A failed read is no figure; the next reply's model asks again.
        delete cacheRatesAt[key];
      });
  });
  const chipRates = $derived.by(() => {
    const via = sameHost ? client : chatClient;
    return lastReplyHere && via ? (cacheRatesBy[`${via.base} ${lastReplyHere.model}`] ?? null) : null;
  });
  // Item 904: the box's text and photos go with the next send; priced in.
  const photoTokens = $derived(
    draftSendTokens(
      "",
      [...imagesOf(photos).map((i) => ({ kind: "image" as const, ...i })), ...docsOf(photos).map((d) => ({ kind: "document" as const, ...d }))],
      "claude-code",
    ),
  );
  const chip = $derived(phoneCache(lastReplyHere, warmUntil, now, chipRates, photoTokens + draftSendTokens(draft, [], "claude-code")));
  /** Item 1266: what the sheet's next ask re-sends of its own thread (written again every question). */
  // Item 1265: a thread the host pinned holds itself in its own session — nothing of it is re-sent.
  const asideCarry = $derived(nextIsPinned(asideList) ? 0 : phoneCarryTokens(asideList));
  /** Item 1265: the sheet's "add main chat updates" tick — what the next question could add, priced. */
  const asideUpdates = $derived.by(() => {
    const u = nextUpdates(asideList);
    return u ? updatesLabel(u, chipRates) : null;
  });
  /** The aside sheet's price: the chat box's draft does not go with an ask; the thread it continues does (1266). */
  const asideChip = $derived(phoneCache(lastReplyHere, warmUntil, now, chipRates, asideCarry));
  /** The chip's tooltip, shown by a tap on it (a phone has no hover). */
  let chipTip = $state(false);
  let chipTipTimer: ReturnType<typeof setTimeout> | undefined;
  function showChipTip() {
    chipTip = !chipTip;
    clearTimeout(chipTipTimer);
    if (chipTip) chipTipTimer = setTimeout(() => (chipTip = false), 5000);
  }
  /** The window size, once the Context sheet has read it for this chat
   *  (`view.context_limit`); the phone has no other source (blocker 1781).
   *  Item 1352 (17): kept on this phone, so the strip has it from a chat's first paint after a reload. */
  let ctxLimits = $state<Record<string, number>>(loadCtxLimits());
  $effect(() => saveCtxLimits(ctxLimits));
  /**
   * Item 1352 (8): the window was learnt only when the Context sheet itself had been opened, so "Context & plan"
   * read "26k / ?" over an empty ring. The dials (and the header's dial) ask the host's context page for it, once
   * per chat, quietly.
   */
  /** Chats whose window was read in this page's life: a kept window (1352, 17) is still read once, as the model may
   *  have changed since. */
  const ctxAsked = new Set<string>();
  async function learnLimit() {
    const id = chatId;
    if (!id || !chatClient || ctxAsked.has(id)) return;
    ctxAsked.add(id);
    try {
      const got = await chatClient.context(id, chatProject);
      const n = got.view?.context_limit;
      if (n) ctxLimits = { ...ctxLimits, [id]: n };
    } catch {
      // The line stays "/ ?" until a read answers; the next open asks again.
      ctxAsked.delete(id);
    }
  }
  const ctxLimit = $derived(chatId ? (ctxLimits[chatId] ?? null) : null);
  // Item 1352 (17): the window is read when a chat opens (~~only when the dials opened~~), so the strip says
  // "of 1M" without a tap; once per chat (`learnLimit` returns when it is known).
  $effect(() => {
    if (chatId && chatClient && link === "online") untrack(() => void learnLimit());
  });
  /** The model of the newest reply, for the composer's model button. */
  const lastModel = $derived.by(() => {
    for (let i = rows.length - 1; i >= 0; i--) {
      const r = rows[i];
      if (r.kind === "assistant" && r.model) return shortModel(r.model);
    }
    return null;
  });
  const fiveHour = $derived(usage?.plan.five_hour ?? null);
  // Item 1285: a background step the live reply (or the aside's answer) waits on, once it has been quiet 3 s (the
  // Mac's rule: the model's own words after the launch are not a wait) — the Mac's lit-edge card, here too (Jarvis
  // only, as on the Mac; Classic draws the reply as before).
  const liveGrew = $derived(live ? liveGrowth(live.text, live.tools) : "");
  let liveQuiet = $state(false);
  $effect(() => {
    void liveGrew;
    liveQuiet = false;
    const t = setTimeout(() => (liveQuiet = true), 3000);
    return () => clearTimeout(t);
  });
  const liveBg = $derived(fil && liveHere && live && !live.retry && liveQuiet ? phoneBgWait(live.tools, Date.now()) : null);
  const asideLive = $derived(chatId ? asides[chatId] : null);
  const asideGrew = $derived(asideLive?.state === "asking" ? liveGrowth(asideLive.answer, asideLive.tools) : "");
  let asideQuiet = $state(false);
  $effect(() => {
    void asideGrew;
    asideQuiet = false;
    const t = setTimeout(() => (asideQuiet = true), 3000);
    return () => clearTimeout(t);
  });
  const asideBg = $derived(fil && asideLive?.state === "asking" && asideQuiet ? phoneBgWait(asideLive.tools ?? [], Date.now()) : null);
  const busyHere = $derived(remote.busy && !readOnly && sameHost && chatId !== null && chatId === remote.active_chat);
  // Item 1283: when the chat on screen was first seen busy with nothing streamed — the starting line's clock, ticking
  // each second only while it waits.
  let busySince = $state<number | null>(null);
  let startTick = $state(Date.now());
  $effect(() => {
    const quiet = busyHere && live === null;
    if (!quiet) {
      busySince = null;
      return;
    }
    if (busySince === null) busySince = Date.now();
    const id = setInterval(() => (startTick = Date.now()), 1_000);
    return () => clearInterval(id);
  });
  /** Item 1310 review: the waiting lines' wording and load come from the chat's own host, not the active one. */
  const lineHost = $derived(chatLineHost(chatState, chatHost, remote.host));
  const lineLoad = $derived(chatState ? phoneLoad({ ...chatState, host: lineHost }, true) : null);
  const startingHere = $derived(
    busyHere && live === null
      ? startingNote({ since: busySince, now: startTick, started: null, load: phoneLoad(remote, sameHost), on: phoneWhere(lineHost) })
      : null,
  );
  /** Item 1014: the pill says the rail's model (what the next send uses) in short — "haiku 5.5", never cut to
   *  "claude-hai"; the newest reply's model only until the rail is read, or when the rail is on the default. */
  const pillFull = $derived(shortModel(rail?.model) || lastModel || (rail ? "default" : "Model"));
  const pillModel = $derived(pillText(pillFull, fil && chatId !== null && hasFeature(remote, "aside") && busyHere));
  /** The budget hook holds a call in the running chat on screen. */
  const heldHere = $derived(busyHere ? budgetHeld(running?.budget, now) : null);
  const status = $derived(
    link === "off"
      ? "not paired"
      : link !== "online"
        ? paired.length > 1
          ? "no host answering"
          : `${active === "away" || paired[0] === "away" ? "Away" : "Mac"} unreachable`
        : remote.busy
          ? busyHere || pendingNew
            ? "working…"
            : "busy in another chat"
          : remote.connected
            ? "connected"
            : `no engine on ${hostWord}`,
  );

  // Item 1032: the boxes he dismissed here (this page's store), and the Mac told so its next message says it.
  let phoneDismissed = $state<string[]>(loadPhoneDismissed(typeof localStorage === "undefined" ? null : localStorage));
  // Item 1154 on the phone: the open question is the Jarvis card (the Mac's), in the reply's box. Its Send sends
  // the answer as his next message through the box's own send path, his own words in the box kept aside and put
  // back after (with anything that could not go); Add to reply (item 1151) puts the question and answer in the
  // box's text at its caret — the phone's box holds a draft as plain text, not chips.
  const phoneCard: PhoneCardActs = {
    send: (_ask, answer) => void sendAnswer(answer),
    stage: (ask, answer) => {
      const next = phoneStaged(draft, box ? box.selectionEnd : null, ask, answer);
      setDraft(next.text);
      box?.setSelectionRange(next.caret, next.caret);
      note("Answer added to your reply — it goes when you send.");
    },
  };
  async function sendAnswer(answer: string): Promise<void> {
    if (readOnly || !answer.trim()) return;
    const kept = draft;
    // Item 1160: the box's photos and documents are his message's, not this answer's: out of it for the send.
    const keptPhotos = photos;
    photos = [];
    draft = answer;
    try {
      await sendNow(true);
    } finally {
      // Whatever is in the box now (an answer that could not go, or words typed meanwhile) goes after his own.
      const left = draft;
      photos = [...keptPhotos, ...photos];
      setDraft(kept.trim() && left.trim() ? `${kept.trimEnd()}\n\n${left}` : kept.trim() ? kept : left);
    }
  }

  function setPhoneDismiss(key: string, on: boolean, ask: { question: string; options: string[] }) {
    phoneDismissed = toggled(phoneDismissed, key, on);
    savePhoneDismissed(phoneDismissed, typeof localStorage === "undefined" ? null : localStorage);
    const via = sameHost ? client : chatClient;
    const chat = chatId;
    if (via && chat) {
      void via.act(chat, on ? { op: "dismiss_ask", question: ask.question, options: ask.options } : { op: "reopen_ask" }, sendProject).catch(() => {
        // An older Mac (or Away): the phone still hides it; the Mac's card stays.
      });
    }
    if (on) note("Question dismissed — your next message tells Claude you skipped it. Show brings it back.");
  }

  // Item 1056 (blocker 2407): question forms folded by their X, by approval id; Show inside the window brings one
  // back (nothing sent), after it the call is answered with the "dismissed" reason so the turn goes on.
  let formGone = $state<Record<string, true>>({});
  const formDismisser = makeFormDismisser((id, on) => {
    const next = { ...formGone };
    if (on) next[id] = true;
    else delete next[id];
    formGone = next;
  });
  function dismissForm(req: ApprovalRequest): void {
    formDismisser.dismiss(req.id, () => void answer(req, "deny", undefined, undefined, FORM_DISMISSED_REASON));
    note("Question dismissed — Claude is told in a few seconds and carries on. Show brings it back first.");
  }
  function showForm(id: string): void {
    if (!formDismisser.undo(id)) {
      const next = { ...formGone };
      delete next[id];
      formGone = next;
    }
  }

  function note(text: string, open: string | null = null, ms = 4000) {
    toast = text;
    toastChat = open;
    // Item 1075: every toast here is written to the host's toast log too, so one that went before he read it can
    // be read back on the Mac. Best effort: an older host answers 404, a lost host nothing.
    void client?.toastLog(text).catch(() => {});
    setTimeout(() => {
      if (toast === text) toast = null;
    }, ms);
  }

  /** The host's "the turn ended" (300 A16): nothing when the reply is on
   *  screen; when it ended in another chat, a toast naming it that opens
   *  it on a tap. */
  function turnEndedNotice() {
    // A late notice is for the turn the read saw end, not the one a held
    // message has started since (300 review 2).
    const n = noticeFor(endedTurn, turnChat, remote.active_chat, Date.now());
    endedTurn = null;
    noticedAt = Date.now();
    const ran = turnEndedFor(n.turn, n.host, chatId, pendingNew !== null);
    if (!n.late || turnChat === n.turn) turnChat = null;
    if (!ran) return;
    const label = Object.values(chatsBy)
      .flatMap((l) => l ?? [])
      .find((c) => c.id === ran)?.label;
    note(label ? `Reply ready in “${label}”` : "Reply ready in another chat", ran);
  }

  /** A wrong token ends the link; an unreachable Mac marks it offline; any
   *  other failure shows its sentence — unless `quiet`, for the background
   *  reads, whose failure the offline bar already says. */
  function fail(e: unknown, quiet = false, doing: string | null = null) {
    // A host other than the one answering (a chat of the other host's) does
    // not change the link: its call fails with its own sentence, or holds.
    const other = (e instanceof ApiError || e instanceof Unreachable) && client !== null && e.base !== client.base;
    if (e instanceof ApiError && e.status === 401 && !other) {
      // The answering host refused its token: try the other, if paired.
      if (active) tried = [...tried.filter((t) => t.role !== active), { role: active, base: hosts[active]?.base ?? "", why: "refused", message: e.message }];
      showError(e.message, doing);
      abort?.abort();
      return;
    }
    if (e instanceof Unreachable) {
      if (other) {
        if (!quiet) error = `${chatRole === "away" ? "Away" : "The Mac"} is unreachable.`;
        return;
      }
      if (link !== "off") link = "offline";
      return;
    }
    if (!quiet) showError(String(e instanceof Error ? e.message : e), doing);
  }

  /** The banner's line in plain words; the host's sentence behind a tap (A14). */
  function showError(message: string, doing: string | null = null) {
    const p = plainError(message, doing);
    error = p.text;
    errorDetail = p.detail;
    showDetail = false;
  }

  async function refreshState() {
    if (!client) return;
    try {
      const was = remote.busy;
      const wasProject = remote.project;
      remote = await client.state();
      // The host's active project moved (a turn elsewhere, another phone):
      // the drawer's active group is read for it now, not on a pull (A28).
      if (projects.length > 0 && remote.project !== wasProject) {
        await refreshProjects();
        await refreshChats();
      }
      // Item 1004: a search of the project (or its notes) is of the project
      // open now — the Mac's switch searches again, never keeps the old answer.
      if (remote.project !== wasProject && searchOn) void runSearch(); // Item 1065: every lane at once, so "This project" and Notes follow the project
      // A new chat's id is the Mac's once its log exists (item 246).
      if (pendingNew && remote.active_chat && remote.active_chat !== pendingNew.before && chatId === null) {
        const id = remote.active_chat;
        const typed = draft;
        pendingNew = null;
        chatId = id;
        chatHost = active;
        chatProject = null;
        chatPid = newProject ?? (activePid || null);
        if (turnChat === NEW_CHAT_TURN) turnChat = id;
        place();
        // What he typed while it started stays his, under the new chat.
        if (typed.trim()) saveDraft(draftKey(id, null), typed);
        saveDraft(draftKey(null, newProject), "");
        await refreshChats();
      }
      if (was && !remote.busy) await turnEnded();
    } catch (e) {
      fail(e, true);
    }
  }

  async function refreshProjects() {
    if (!client) return;
    try {
      projects = await client.projects();
    } catch (e) {
      // A listener from before item 246 has no /projects: the drawer shows
      // the open project alone.
      if (!(e instanceof ApiError && e.status === 404)) fail(e, true);
    }
  }

  /** Item 763 H5: the chats Home started, for the list's ⌂ mark. */
  let byHome = $state(new Set<string>());
  async function refreshChats() {
    if (!client) return;
    try {
      // By its id when the host names one, so the list and its key agree
      // even when the host's active project moved since `projects` was read.
      const pid = activePid;
      chatsBy = { ...chatsBy, [pid]: await client.chats(pid || null) };
      // Item 763 H5: which chats Home started (the list's mark); an older host has none.
      void client
        .homeRoutes()
        .then((r) => (byHome = new Set(r.started)))
        .catch(() => {});
      for (const p of projects) if (!p.active && expanded[p.id]) void loadProject(p.id);
      // 300 retest: the chat on screen's own project is re-read too, so its
      // title follows a rename or a turn (F1's Recents dropped the expanded
      // groups this used to ride on).
      if (chatPid && chatPid !== pid) await loadProject(chatPid);
    } catch (e) {
      fail(e, true);
    }
  }

  async function loadProject(pid: string) {
    if (!client) return;
    try {
      chatsBy = { ...chatsBy, [pid]: await client.chats(pid) };
    } catch (e) {
      fail(e, true);
    }
  }

  /** Resolves `true` when nothing ended is left waiting for its record (item 1283: the re-read loop's test). */
  async function refreshTranscript(stick = false, ended = false): Promise<boolean> {
    if (!chatClient || !chatId) return false;
    const id = chatId;
    try {
      const got = await chatClient.transcript(id, sendProject);
      if (id !== chatId) return false;
      // Item 1184: the turn's-end read never takes away what the screen
      // shows — a read with fewer recorded entries leaves the view (and the
      // ended reply) as they are; the next read takes over.
      if (ended && !adoptsRead(events, got)) return false;
      const near = nearBottom();
      events = settleMine(id, got, ended);
      // Item 1184: the ended reply leaves in the same flush as its record
      // lands (~~`live = null` before the read~~ — on a slow link or a
      // loaded Mac the reply was gone until the read came back, or for good
      // when it failed). Item 1283: only when this read holds it
      // (~~any read~~: a whole but older read dropped it unrecorded).
      if (endedLive !== null && holdsEnded(endedShown, got)) {
        if (live === endedLive) live = null;
        endedLive = null;
      }
      // Item 1283: a held reply leaves when a read holds it; another chat's goes.
      heldEnded = heldEnded.filter((h) => h.chat === id && !holdsEnded(h.shown, got));
      enterFrom = transcriptRows(got).length;
      // Only follow the end when he was already there (A12): a re-read
      // while he reads higher up leaves him where he is.
      if (stick) pinToEnd();
      else if (near) scrollToEnd();
      return endedLive === null && heldEnded.length === 0;
    } catch (e) {
      fail(e, true);
      return false;
    }
  }

  /** Item 1170: remember a message sent from here until the chat's log has it. */
  function unsettle(chat: string | null, text: string) {
    if (!chat) return;
    const drawn = unsettled.filter((u) => u.chat === chat && u.text.trim() === text.trim()).length;
    unsettled = [...unsettled, { chat, text, host: chatRole ?? null, project: sendProject ?? null, before: Math.max(0, sameCount(events, text) - drawn), at: Date.now() }];
    saveUnsettled(unsettled);
  }

  /** Item 1170: the log read back. Landed messages are forgotten; one still
   *  on its way stays drawn; one whose turn ended without it becomes a held
   *  message that failed — his words, the reason, Retry — never nothing. */
  function settleMine(chat: string, got: SessionEvent[], ended: boolean): SessionEvent[] {
    if (!unsettled.some((u) => u.chat === chat)) return got;
    const running = remote.busy && remote.active_chat === chat;
    const r = settle(unsettled, chat, got, { ended, running, now: Date.now() });
    if (r.failed.length > 0) {
      const t0 = Math.min(...r.failed.map((u) => u.at));
      const why = lastNotice && lastNotice.at >= t0 - 1000 ? lastNotice.text : NEVER_STARTED;
      queue = [
        ...queue,
        ...r.failed.map((u) => ({ ...newQueued(u.chat, u.text, new Date(u.at), u.project, u.host), failed: why })),
      ];
      saveQueue(queue);
    }
    unsettled = r.keep;
    saveUnsettled(unsettled);
    return withOut(got, r.out);
  }

  /** The turn is over: the log on disk is whole, the live fold can go, and
   *  anything held in the queue can leave. */
  async function turnEnded() {
    // Item 1311: a waiting message of the turn that ended goes — taken, it is drawn in the reply; not taken, the end's
    // read (or its own next turn) draws it.
    // Item 1316 (2, 3): ~~`midSent.filter((m) => m.chat !== remote.active_chat && m.chat !== chatId)`~~ — every waiting
    // message is settled (the Mac runs one turn): taken or logged ones go; one the Mac still holds stays, saying so.
    if (midSent.length > 0)
      midSent = endedMid(midSent, {
        joined: live?.joined,
        logged: (m) => m.chat === chatId && sameCount(events, m.text) > m.loggedBefore,
        stoppedAt: stopAskedAt,
        now: Date.now(),
      });
    // Item 1184: ~~`live = null`~~ — the reply stays drawn until the read
    // below lands it (`refreshTranscript`); one with nothing in it goes now.
    if (live !== null && !live.text && live.tools.length === 0) live = null;
    endedLive = live;
    endedShown = turnBase ?? events;
    turnBase = null;
    // The notice may come after the state read that saw the turn end; a
    // chat remembered for a turn whose notice never came is dropped soon.
    const was = turnChat;
    setTimeout(() => {
      if (turnChat === was) turnChat = null;
    }, 5000);
    // Its notice, if it has not come yet, is for this turn (300 review 2).
    if (Date.now() - noticedAt > LATE_NOTICE_MS) endedTurn = { turn: was, host: remote.active_chat, at: Date.now() };
    const chat = chatId;
    const loop = Symbol("ended");
    endedLoop = loop;
    const landed = await refreshTranscript(false, was === null || was === chatId);
    // Item 1283: a short or refused read is asked again until it holds the turn, as the Mac's (1282) — only while
    // this chat is on screen and no newer turn's end has taken it over.
    if (!landed && chat !== null && (endedLive !== null || heldEnded.length > 0)) {
      void rereadUntilHeld(
        () => refreshTranscript(false, true),
        () => endedLoop === loop && chatId === chat,
      );
    }
    await refreshChats();
    await drainQueue();
  }

  async function everything() {
    // Item 572: the header's 5h figure reads the plan's usage (the drawer
    // used to be the only reader).
    void refreshUsage();
    await refreshState();
    // Item 1014: the composer's model pill reads the rail (the model the next send uses), not the last reply's.
    void readRail();
    await refreshProjects();
    await refreshChats();
    const back = startPlace;
    startPlace = null;
    if (!chose && chatId === null && !pendingNew && (startHome || back?.home)) {
      // Item 763 H8: the first screen is Home; the chat he was in is its
      // "Back to" row.
      startHome = false;
      if (back?.chat) {
        homeResume = { chat: back.chat, project: back.project, label: Object.values(chatsBy).flat().find((c) => c.id === back.chat)?.label ?? null };
        // Item 1352 issue 22: the chat stays behind Home over a reload, as it was (~~a New chat behind it~~). Its
        // read runs on; Home goes back up before any paint, and no history entry is written for it.
        const host = back.host && clients[back.host] ? back.host : active;
        navigating = true;
        try {
          void openChat(back.chat, back.project, host);
        } finally {
          navigating = false;
        }
      }
      chose = true;
      home = true;
      place(true);
      await applyResume();
      return;
    }
    if (!chose && (chatId === null || preOpened) && !pendingNew && back) {
      // Item 300 (A21, A37): the screen he was on — a reload, a
      // home-screen launch — not the host's last chat.
      const host = back.host && clients[back.host] ? back.host : active;
      if (back.chat) await openChat(back.chat, back.project, host);
      else startNew(back.project);
      await applyResume();
      return;
    }
    if (!chose && chatId === null && !pendingNew && remote.active_chat) {
      // The first screen: the chat the Mac is on (blocker 576's default).
      chatId = remote.active_chat;
      chatHost = active;
      chatPid = activePid || null;
      place();
      draft = loadDraft(draftKey(chatId, null));
      await refreshTranscript(true);
      void grow();
      await applyResume();
      return;
    }
    if (chatId) await refreshTranscript();
    await applyResume();
    await drainQueue();
  }

  // ---- the event stream -----------------------------------------------------
  function onEvent(name: string, data: string) {
    switch (name) {
      case "hello":
        link = "online";
        failures = 0;
        // Item 1316 (1): a reconnect mid-turn may have missed some of the stream — the fold is not whole any more.
        if (live !== null && live !== endedLive) liveWhole = false;
        void everything();
        break;
      case "turn-event": {
        let ev: TurnEvent;
        try {
          ev = JSON.parse(data);
        } catch {
          return;
        }
        // A turn is running: mark it before the next state poll does.
        if (!remote.busy) remote = { ...remote, busy: true };
        const near = nearBottom();
        // Item 1184: an ended reply still drawn (its read not landed) is not
        // this turn's start — a new turn folds from empty and re-reads.
        const stale = endedLive !== null && live === endedLive;
        // Item 1283: ~~dropped~~ — held, drawn finished above the new turn until a read holds it.
        if (stale && endedLive !== null && chatId !== null) heldEnded = [...heldEnded, { chat: chatId, turn: endedLive, shown: endedShown }];
        if (stale) endedLive = null;
        const first = live === null || stale;
        if (first) turnBase = events;
        const evChatOf = (ev as { chat?: unknown }).chat;
        // Item 1316 (1): the fold is whole only from Claude Code's first event (`agent_init`); its base is the log
        // on screen when that is the turn's chat.
        if (first) startLiveFold(ev.type === "agent_init", typeof evChatOf === "string" ? evChatOf : remote.active_chat);
        // Item 1316 (2, 3): a new turn — the waiting messages of the one before are settled (`restartMid`).
        if (first && midSent.length > 0) midSent = restartMid(midSent);
        live = foldTurnEvent(live === null || stale ? emptyTurn() : live, ev);
        if (ev.type === "message_delivered") joinedSeen = [...joinedSeen, { text: ev.text, atMs: Date.now() }];
        if (near) scrollToEnd();
        // 300 A31: a turn sent from another device — its message is on
        // disk before the first event; read it so it shows above the reply.
        // Item 1043: by the event's own chat too — a turn typed on the Mac in
        // the chat on screen, though the last state named another as open;
        // the state is read now so the live reply shows here at once.
        const evChat = (ev as { chat?: unknown }).chat;
        if (first && chatId !== null && (chatId === remote.active_chat || evChat === chatId)) void refreshTranscript();
        if (first && typeof evChat === "string" && evChat !== remote.active_chat) void refreshState();
        break;
      }
      case "tool-approval": {
        try {
          const req: ApprovalRequest = JSON.parse(data);
          if (!remote.pending.some((p) => p.id === req.id)) remote = { ...remote, pending: [...remote.pending, req] };
        } catch {
          // A payload the phone cannot read is one it cannot answer.
        }
        break;
      }
      case "approval-nudge": {
        // 783: nobody answered. A set-aside takes the card down and is
        // remembered, so the card that returns says so.
        try {
          const n: { id: string; name?: string; stage: "remind" | "set_aside" | "unattended" | "withdrawn" } = JSON.parse(data);
          if (n.stage === WITHDRAWN) {
            // Item 1216d: a helper's card whose helper stopped waiting.
            const w = withdraw(remote.pending, n);
            if (w.note) {
              remote = { ...remote, pending: w.list };
              note(w.note);
            }
          } else if (n.stage === "unattended") {
            // 783's finish: a read-only chat's card in a run nobody was
            // there for — never shown; the reply's end lists it.
            remote = { ...remote, pending: remote.pending.filter((p) => p.id !== n.id) };
            note("Nobody was here to approve it, so it was set aside and did not run");
          } else if (n.stage === "set_aside") {
            const req = remote.pending.find((p) => p.id === n.id);
            if (req) {
              remote = { ...remote, pending: remote.pending.filter((p) => p.id !== n.id) };
              const chat = req.chat ?? chatId ?? "";
              const key = asideKey(req.name, req.input);
              setAside = { ...setAside, [chat]: [...(setAside[chat] ?? []).filter((k) => k !== key), key] };
            }
            note("No answer, so it was set aside — it asks again when the rest is done");
          }
        } catch {
          // Unreadable: the card stays, and answering it says it has gone.
        }
        break;
      }
      case "turn-notice": {
        let said: string;
        try {
          said = JSON.parse(data);
        } catch {
          said = data;
        }
        if (said === "the turn ended") turnEndedNotice();
        else {
          // Item 1352 (3): the engine's "interrupted — …" words for a Stop read as "Stopped".
          said = calmNotice(said);
          lastNotice = { text: said, at: Date.now() };
          note(said);
        }
        break;
      }
      case "pass-event":
        // The Mac's dream or capture pass (wave 3 B1): its own toast on the end — item 1013, held
        // in the pass's own status until he closes it (a malformed event changes nothing).
        passStatus = passEvent(passStatus, data, Date.now());
        break;
      case "lagged":
        // Item 1316 (1): events were dropped — the fold is not whole any more.
        if (live !== null && live !== endedLive) liveWhole = false;
        void everything();
        break;
      case "synced":
        // Item 1043: the away server took a file from the Mac's push —
        // the open chat and the lists are read again, once per burst.
        if (syncedSoon) clearTimeout(syncedSoon);
        syncedSoon = setTimeout(() => {
          syncedSoon = null;
          void refreshChats();
          void refreshTranscript();
        }, SYNCED_SETTLE_MS);
        break;
      case "aside-event":
      case "aside-delta": {
        // Item 1217: an aside's card (a secret it asks for), shown in the phone's aside too.
        const asked = parseAsideAsk(data);
        if (asked) {
          const nextCards = { ...asideCards };
          if (asked.card) nextCards[asked.seq] = asked.card;
          else delete nextCards[asked.seq];
          asideCards = nextCards;
          break;
        }
        // Item 786: the desktop's cache expiry for a chat (pings and asides too).
        const told = parseCacheEvent(data);
        if (told) {
          hostWarm = { ...hostWarm, [told.chat]: told.warmUntil };
          break;
        }
        // Item 1228: an aside the Mac started (his own at the Mac too) — the phone sees every aside of the chat.
        const begun = parseAsideStart(data);
        if (begun) {
          const cur = asides[begun.chat];
          let a = takeAsideStart(cur, begun);
          if (a !== cur) {
            for (const e of asideEarly) a = foldAside(a, e.ev);
            asideEarly = asideEarly.filter((e) => e.ev.seq !== begun.seq);
            asides = { ...asides, [begun.chat]: a };
            // The one it replaces goes to Earlier asides.
            if (sheet === "aside" && chatId === begun.chat) void readAsidePast(begun.chat);
          }
          break;
        }
        // Wave 2C: an aside's answer streaming in (patch note 2C→2A).
        const ev = parseAsideEvent(data);
        if (!ev) break;
        if (!Object.values(asides).some((a) => a.seq === ev.seq)) {
          // Not ours yet (the 202 is on its way), or another aside's.
          const now = Date.now();
          asideEarly = [...asideEarly.filter((e) => now - e.at < 5000).slice(-200), { ev, at: now }];
          break;
        }
        let ended: Aside | null = null;
        const next: Record<string, Aside> = {};
        for (const [chat, a] of Object.entries(asides)) {
          const b = foldAside(a, ev);
          if (a.state === "asking" && b.state !== "asking") ended = b;
          next[chat] = b;
        }
        asides = next;
        // Item 1228: only for one asked here — his asides at the Mac say nothing on the phone.
        if (ended && !ended.mac && sheet !== "aside") note(ended.state === "done" ? "The aside answered — open it from the chat's ⋯" : "The aside stopped");
        // Item 1265: the thread's sync point moved (updates added, or a new pin) — re-read what the tick offers.
        if (ended && sheet === "aside" && chatId === ended.chat && chatClient) {
          const was = ended.chat;
          void chatClient
            .asides(was)
            .then((l) => {
              if (chatId === was) asideList = l;
            })
            .catch(() => {});
        }
        break;
      }
      default:
        break;
    }
  }

  /**
   * Choose the host (wave 3): the Mac first with a 1.5 s deadline, then
   * Away; a host this page cannot call at all (mixed content) is skipped
   * and said. The host that answers carries the state, the stream and the
   * lists; its own word on what it is (`host`) settles which role it is.
   */
  async function choose(run: number): Promise<boolean> {
    const roles = order(hosts);
    if (roles.length === 0) return false;
    const got = await chooseHost(
      roles,
      hosts,
      (role, signal) => clients[role]!.state(signal),
      (role) => mixedBlocked(origin, hosts[role]!.base),
      PROBE_MS,
      (role, sofar) => {
        if (run !== loopId) return;
        trying = role;
        tried = sofar;
      },
    );
    if (run !== loopId) return false;
    trying = null;
    tried = got.tried;
    if (got.role === null) {
      active = null;
      link = got.tried.length > 0 && got.tried.every((t) => t.why === "refused") ? "off" : "offline";
      if (link === "off") error = got.tried.find((t) => t.message)?.message ?? "The token is wrong.";
      return false;
    }
    const settled = settleRole(hosts, got.role, got.state.host);
    if (settled.hosts !== hosts) {
      hosts = settled.hosts;
      saveHosts(hosts, origin);
    }
    active = settled.role;
    if (lastActive !== settled.role) {
      const was = lastActive;
      // The chat on screen keeps its name though its host's list goes.
      if (chatId) chatLabel = currentChat?.label ?? chatLabel;
      lastActive = settled.role;
      // Another host's lists: the drawer reloads from the one answering.
      projects = [];
      chatsBy = {};
      expanded = {};
      if (was !== null) note(settled.role === "away" ? "Now on the away server — the Mac is not answering" : "Back on the Mac");
    }
    remote = got.state;
    return true;
  }

  // A function, not the variable: `fail` sets `link` from under the loop,
  // and a direct read after the assignment is narrowed past that.
  const tokenRefused = () => link === "off";

  async function streamLoop() {
    const run = ++loopId;
    for (;;) {
      if (run !== loopId) return;
      // Item 300 (A34): a page out of sight holds no stream — Safari gives
      // a host six connections, and tabs left open used them all up. It
      // waits here until shown (the visibility handler wakes it).
      while (document.visibilityState === "hidden" && run === loopId) {
        await new Promise<void>((r) => {
          const t = setTimeout(r, 60000);
          wake = () => {
            clearTimeout(t);
            r();
          };
        });
        wake = null;
      }
      if (run !== loopId) return;
      link = failures === 0 ? "connecting" : "offline";
      const ok = await choose(run);
      if (run !== loopId) return;
      if (tokenRefused()) return;
      if (ok && client) {
        abort = new AbortController();
        streamOpen = true;
        streamAt = Date.now();
        try {
          await client.events(onEvent, abort.signal, () => (streamAt = Date.now()));
          // The stream ended cleanly: the listener went off. Try again.
        } catch (e) {
          fail(e, true);
        }
        streamOpen = false;
        if (run !== loopId) return;
      }
      failures += 1;
      link = "offline";
      // A host that dropped: the other is tried at once; only when neither
      // answered does the page wait before the next round.
      if (ok && failures <= 1) continue;
      await new Promise<void>((r) => {
        const t = setTimeout(r, backoffMs(failures));
        wake = () => {
          clearTimeout(t);
          r();
        };
      });
      wake = null;
    }
  }

  /** Item 1042: the page is back (shown again, restored from the
   *  back-forward cache, the network back). A dead stream is opened again —
   *  its `hello` re-reads the state, the open chat and Recents; a live one
   *  stays, and they are re-read now. No reload: place, scroll, sheets and
   *  drafts are untouched. */
  function catchUp() {
    if (link === "off") return;
    if (streamDead(streamOpen, streamAt, Date.now())) {
      failures = 0;
      abort?.abort();
      if (wake) wake();
      return;
    }
    if (client) void everything();
  }

  /** Try every host again now (the offline bar's button). */
  function retry() {
    failures = 0;
    error = null;
    abort?.abort();
    if (wake) wake();
    else void streamLoop();
  }

  /** While a turn runs the stream carries no "done": the state is polled
   *  every three seconds and the flip of `busy` is the end. While a host
   *  other than the preferred one answers, the preferred one is asked
   *  every 30 s, and the page moves back when it answers. */
  /** Item 1310 review: when the open sheet's aside was first seen asking (the poll's cap counts from here). */
  let asideLoadMark: { key: string; at: number } | null = null;
  function pollLoop() {
    setInterval(() => {
      // Item 1042: a stream silent past two heartbeats while shown is dead
      // (a network change, a frozen page) — drop it; the loop opens another.
      if (streamOpen && document.visibilityState === "visible" && streamDead(true, streamAt, Date.now())) abort?.abort();
      // Item 1310: the open sheet's aside asking re-reads it too, so its waiting line's load is fresh — only while
      // shown and visible, and never past the cap (an aside whose end never came).
      const sheetAside = sheet === "aside" && chatId ? asides[chatId] : null;
      const asideKey = sheetAside?.state === "asking" ? `${chatId}:${sheetAside.seq}` : null;
      if (asideKey !== asideLoadMark?.key) asideLoadMark = asideKey === null ? null : { key: asideKey, at: Date.now() };
      const asideAsking = asideLoadPoll({
        sheetOpen: sheetAside !== null,
        asking: asideKey !== null,
        visible: document.visibilityState === "visible",
        since: asideLoadMark?.at ?? null,
        now: Date.now(),
      });
      if (link === "online" && (remote.busy || live !== null || queue.length > 0 || pendingNew || asideAsking)) void refreshState();
      // Wave 3 B2: the other host's state while one of its chats is shown
      // (its approvals, its limit pause), and the running turn's budget
      // ledger while a turn runs in the chat on screen.
      if (link === "online" && !sameHost && chatClient) void refreshOther();
      if (link === "online" && busyHere && hasFeature(remote, "running") && sheet !== "running") void refreshBudget();
      const prefer = paired[0];
      if (link === "online" && prefer && active !== prefer && !mixedBlocked(origin, hosts[prefer]!.base) && Date.now() - lastPreferProbe > 30000) {
        lastPreferProbe = Date.now();
        const ctl = new AbortController();
        const t = setTimeout(() => ctl.abort(), PROBE_MS);
        clients[prefer]
          ?.state(ctl.signal)
          .then(() => {
            clearTimeout(t);
            if (active !== prefer) retry();
          })
          .catch(() => clearTimeout(t));
      }
    }, 3000);
  }

  /** Pair `entry` as `role` (a scanned link, a paste) and connect. */
  function pairHost(role: HostRole, entry: HostEntry) {
    hosts = pair(hosts, role, entry);
    saveHosts(hosts, origin);
    tried = tried.filter((t) => t.role !== role);
    error = null;
    failures = 0;
    abort?.abort();
    void streamLoop();
  }

  function start(t: string) {
    pairHost(guessRole(origin), { base: origin, token: t });
  }

  /** Forget `role`'s token (the hosts sheet, or Scan again on a refusal). */
  function forgetRole(role: HostRole) {
    hosts = forgetHost(hosts, role);
    saveHosts(hosts, origin);
    tried = tried.filter((t) => t.role !== role);
    if (active === role) active = null;
    error = null;
    failures = 0;
    abort?.abort();
    if (paired.length > 0) void streamLoop();
    else {
      loopId += 1;
      link = "connecting";
    }
  }

  /** Scan again after a refusal: every refused token goes. */
  function forget() {
    const refused = tried.filter((t) => t.why === "refused").map((t) => t.role);
    for (const r of refused.length > 0 ? refused : paired) hosts = forgetHost(hosts, r);
    saveHosts(hosts, origin);
    tried = [];
    active = null;
    abort?.abort();
    error = null;
    failures = 0;
    if (paired.length > 0) void streamLoop();
    else {
      loopId += 1;
      link = "connecting";
    }
  }

  onMount(() => {
    hosts = loadHosts(origin);
    const fromHash = tokenFromHash(location.hash);
    // Item 588: the Settings → Phone code carries the Mac too, so one scan
    // of the away server's link pairs both and the page falls over by itself.
    // Item 604: the away server's half too, on a link the Mac's page made;
    // and on the Home Screen icon's own start a host already kept keeps
    // its token (the icon's link may be older than a paste since).
    for (const half of fromHash ? halvesFromHash(location.hash) : []) {
      if (half.role === guessRole(origin) || keepStored(hosts, half.entry.base, location.hash)) continue;
      hosts = pair(hosts, half.role, half.entry);
      saveHosts(hosts, origin);
    }
    const ownKept = fromHash !== null && keepStored(hosts, origin, location.hash);
    // Where he was (A21): the hash's place on a reload, the stored one on
    // a launch — read before the token's hash is cleared.
    startPlace = (fromHash ? null : placeFromHash(location.hash)) ?? loadPlace();
    // Item 1348: Home only on a true first open (no place kept). iOS drops a backgrounded Home Screen app and
    // starts it again at the icon's `start_url` (a token hash): that is a return, not a first open — the chat
    // he left, never Home and its entrance (~~`fromHash !== null || no hash place` → Home on every icon start~~).
    startHome = startPlace === null;
    // Item 1348: the chat on screen at once, before the first paint and any read (its rows come with the read).
    if (startPlace?.chat && !startPlace.home) {
      chatId = startPlace.chat;
      chatHost = startPlace.host;
      draft = loadDraft(draftKey(startPlace.chat, null));
      preOpened = true;
    }
    // Item 302: what the page kept when it reloaded for a scheme change.
    // Item 1348: else what was open when the page last went out of sight — iOS starting the Home Screen app
    // again cold (the icon's token hash) is a return too (~~nothing on a token-hash start~~).
    const awayNote = takeAwayResume(Date.now());
    // Item 1352 (11): on Home too — its drawer, sheet, Notes or Projects page come back (~~only when the kept place
    // was a chat~~); Home's note may name the chat held behind it, which stays held, not opened.
    pendingResume = (fromHash ? null : takeResume(Date.now())) ?? (startPlace && awayNote && (startPlace.home || awayNote.chat === startPlace.chat) ? awayNote : null);
    window.addEventListener("popstate", onPopState);
    // Item 1155: a tap on a link to a file on the Mac never loads it here (an error page); a toast says where it is.
    document.addEventListener("click", phoneLocalLinkTap((t) => note(t)), true);
    if (fromHash) {
      // Off the address bar the moment it is read: a token in the history
      // is a token in a screenshot.
      history.replaceState(null, "", location.pathname + location.search);
      if (ownKept) void streamLoop();
      else start(fromHash);
    } else if (paired.length > 0) void streamLoop();
    pollLoop();
    // Item 739: a notification tapped while the page is alive opens its
    // chat here (a cold start opens it by the place in the URL).
    watchPushTaps((t) => {
      if (client) void openChat(t.chat, t.project, t.host && clients[t.host] ? t.host : active);
    });
    pushCatchUp(true);
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden") {
        // Item 1348: what is open, kept, should iOS drop the page while it is away.
        keepAwayResume();
        // Let the stream go while out of sight (A34); the loop waits.
        abort?.abort();
        return;
      }
      // Item 302: shown again after a scheme change while away — reload
      // now, before the stream and reads start, if nothing is at risk.
      if (considerReload()) return;
      if (link === "off") return;
      // Item 1042: a stream let go on hide is opened again; one that died
      // without a hide (iOS froze the page with it open) too.
      failures = 0;
      catchUp();
      pushCatchUp(false);
    });
    // Leaving or going into the back-forward cache: the stream goes too.
    window.addEventListener("pagehide", () => {
      keepAwayResume();
      abort?.abort();
    });
    window.addEventListener("pageshow", (e) => {
      if (considerReload()) return;
      // Item 1042: back from the back-forward cache, the page catches up.
      if (e.persisted) catchUp();
    });
    // Item 1042: the network is back — a stream cut by it is opened again.
    window.addEventListener("online", () => catchUp());
    // Item 1352 (10): the browser knows the network went — the header says so at once (~~"connected" until the
    // event stream ended, which a cut network can leave open~~); the stream goes, and `online` opens it again.
    window.addEventListener("offline", () => {
      if (link === "off") return;
      link = "offline";
      abort?.abort();
    });
    const clock = setInterval(() => (now = Date.now()), 15000);
    // The phone's own light or dark decides which (blocker 577): read here
    // rather than by a media query, so the palette blocks key on one
    // attribute; a change of the phone's setting follows at once.
    const mq = window.matchMedia("(prefers-color-scheme: light)");
    const scheme = () => {
      document.documentElement.dataset.scheme = mq.matches ? "light" : "dark";
      // Item 302: Safari's bars keep the scheme the page loaded in.
      considerReload();
    };
    loadedScheme = mq.matches ? "light" : "dark";
    document.documentElement.dataset.scheme = loadedScheme;
    mq.addEventListener?.("change", scheme);
    // 300 A15: the page fits what the keyboard leaves (viewport.ts); when
    // it shrinks, the transcript moves up by as much, so the messages he
    // was reading stay above the composer.
    const unfit = trackViewport((fit, was) => {
      if (fit && was && scroller && fit.height < was.height) scroller.scrollTop += was.height - fit.height;
    });
    // Item 1350: a swipe right anywhere opens the drawer with the finger (the left strip's drag, page-wide);
    // the drawer's own drag closes it on a swipe left.
    const unswipe = installSwipeOpen(window, {
      enabled: () => paired.length > 0 && !drawer && !sheet && dragX === null && edgeAxis === null,
      onstart: () => void loadDrawer(),
      onmove: (dx) => (dragX = drawerX(dx, drawerW, false)),
      onend: (_dx, v, cancelled) => {
        const x = dragX;
        dragX = null;
        if (!cancelled && x !== null && settleOpen(x, drawerW, v)) drawer = true;
      },
    });
    return () => {
      clearInterval(clock);
      window.removeEventListener("popstate", onPopState);
      mq.removeEventListener?.("change", scheme);
      unfit();
      unswipe();
    };
  });

  // ---- item 302: a reload on a scheme change, with everything kept ----------
  /** The scheme the page loaded in: the one Safari's bars show. */
  let loadedScheme: Scheme | null = null;
  let reloading = false;
  /** What the page kept before its scheme reload, put back once. */
  let pendingResume: Resume | null = null;
  /** The Notes sheet's tab and note now, and the ones to open on. */
  let notesPlace: NotesPlace | null = null;
  let notesResume = $state<NotesPlace | null>(null);

  const phoneScheme = (): Scheme => (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark");

  /** Whether a reload now would lose something (`schemeReload.atRisk`). */
  function reloadRisk(): boolean {
    const fields = [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("textarea, input")].map((el) => ({
      type: el instanceof HTMLTextAreaElement ? "textarea" : (el.getAttribute("type") ?? ""),
      value: el.value,
      kept: el.hasAttribute("data-kept"),
    }));
    return atRisk({
      attachments: photos.length,
      writes: writesInFlight(),
      unkept: unkeptText(fields),
      held: document.querySelector("[data-reload-hold]") !== null,
      naming: pendingNew !== null,
      unsavedDrafts: unsavedDrafts(),
    });
  }

  /** Reload for the phone's scheme when the verdict says now; `true` when
   *  the page is reloading. */
  function considerReload(): boolean {
    if (reloading) return true;
    if (!loadedScheme) return false;
    const v = schemeVerdict({ loaded: loadedScheme, now: phoneScheme(), visible: document.visibilityState === "visible", atRisk: reloadRisk() });
    if (v !== "now") return false;
    reloadKeeping();
    return true;
  }

  /** The transcript's rows, by where they sit in the view. */
  function rowBoxes(): RowBox[] {
    if (!scroller) return [];
    const top = scroller.getBoundingClientRect().top;
    return [...scroller.querySelectorAll<HTMLElement>("[data-row]")].map((el) => {
      const b = el.getBoundingClientRect();
      return { row: Number(el.dataset.row), top: b.top - top, bottom: b.bottom - top };
    });
  }

  /** The screen's open parts now: the scroll, the drawer, the sheet. */
  function resumeNow(): Resume {
    const notes = sheet === "notes";
    return {
      at: Date.now(),
      chat: chatId,
      scroll: chatId && scroller ? scrollPlace(rowBoxes(), nearBottom()) : null,
      drawer,
      sheet: keptSheet(sheet),
      projects: projectsView ? { page: projectsView.page } : null,
      context: contextOn,
      notesPid: notes ? notesPid : null,
      notes: notes ? notesPlace : null,
    };
  }

  /** Item 1348: kept as the page goes out of sight (hidden, unloaded), for a cold start by iOS. Not before the
   *  first screen is up: a note from a page still opening would undo the one it started from. */
  function keepAwayResume() {
    if (!chose || startPlace !== null) return;
    saveAwayResume(resumeNow());
  }

  /** Keep the screen, the scroll and the sheet, then reload. */
  function reloadKeeping() {
    reloading = true;
    place(true);
    const notes = sheet === "notes";
    saveResume({
      at: Date.now(),
      chat: chatId,
      scroll: chatId && scroller ? scrollPlace(rowBoxes(), nearBottom()) : null,
      drawer,
      sheet: keptSheet(sheet),
      projects: projectsView ? { page: projectsView.page } : null,
      context: contextOn,
      notesPid: notes ? notesPid : null,
      notes: notes ? notesPlace : null,
    });
    abort?.abort();
    location.reload();
  }

  /**
   * Item 1239b (blocker 2613, the Mac's 218/304): the jump to the latest message. Shown while he reads further up
   * than "near the end"; `jumpCount` is what arrived below since he left the end (a reply still coming counts).
   */
  let awayFromEnd = $state(false);
  /** Item 1352 (3): the ⌄ jump button is up, where a dock toast would sit. */
  const jumpUp = $derived(!home && chatId !== null && jumpLook.at !== "none" && awayFromEnd);
  let jumpBase = 0;
  /**
   * Item 1352 issue 19: what is drawn below him — the log's rows and his messages waiting in a running turn
   * (`midHere`, item 1311; held and sending ones sit in the dock, always seen). A Send from further up (313 keeps
   * his place) counts at once, so the ⌄ shows it landed.
   */
  const belowNow = () => rows.length + midHere.length;
  const jumpCount = $derived(awayFromEnd ? Math.max(0, belowNow() - jumpBase) + (liveHere && live ? 1 : 0) : 0);
  function readEnd() {
    const away = !!chatId && !!scroller && !nearBottom();
    if (away && !awayFromEnd) jumpBase = belowNow();
    awayFromEnd = away;
  }
  $effect(() => {
    void rows.length;
    void live?.text;
    void chatId;
    void tick().then(readEnd);
  });
  function jumpToLatest() {
    if (!scroller) return;
    // Item 1352 issue 20: his tap on ⌄ asked for the end — the reply's follow there is not held off by his last scroll.
    finger.release();
    hisPlace = false;
    scroller.scrollTo({ top: scroller.scrollHeight, behavior: reducedMotion() ? "auto" : "smooth" });
  }

  /** Item 1239: each chat's reading place (`chatPlaces.ts`), so switching back lands where he was. */
  let chatPlaces = loadChatPlaces();
  let chatPlaceFrame = 0;
  let chatPlaceSave: ReturnType<typeof setTimeout> | null = null;
  /** The transcript scrolled (by him or the page): this chat's place, once its rows are drawn. */
  function keepChatPlace() {
    if (chatPlaceFrame) return;
    const id = chatId;
    chatPlaceFrame = requestAnimationFrame(() => {
      chatPlaceFrame = 0;
      // Not while a chat's log is still being read (an empty list is no place of his), nor after a switch.
      if (!id || chatId !== id || !scroller || events.length === 0) return;
      chatPlaces = withChatPlace(chatPlaces, id, scrollPlace(rowBoxes(), nearBottom()));
      if (chatPlaceSave) clearTimeout(chatPlaceSave);
      chatPlaceSave = setTimeout(() => saveChatPlaces(chatPlaces), 400);
    });
  }

  /** The transcript back where he was reading: the kept row at its offset,
   *  again as the rows settle, until he touches the list. */
  function restoreScroll(p: ScrollPlace) {
    if (p.atEnd) return;
    // Item 1352 (2): a place he left this chat at is his — 313's rule holds for it.
    hisPlace = true;
    const gen = ++pinGen;
    const el = scroller;
    let mine = true;
    const stop = () => (mine = false);
    el?.addEventListener("touchstart", stop, { once: true, passive: true });
    el?.addEventListener("wheel", stop, { once: true, passive: true });
    let found = false;
    const put = () => {
      if (finger.on(performance.now())) mine = false; // item 1171
      if (!mine || gen !== pinGen || !el || scroller !== el) return;
      const row = el.querySelector<HTMLElement>(`[data-row="${p.row}"]`);
      if (!row) return;
      found = true;
      el.scrollTop += scrollBy(p, row.getBoundingClientRect().top - el.getBoundingClientRect().top);
    };
    void tick().then(() => {
      put();
      // merge9 review: his row is gone (a Rewind or compaction since): the end, as before 1239, never the top.
      requestAnimationFrame(() => {
        put();
        if (!found && mine && gen === pinGen && scroller === el) pinToEnd();
      });
      for (const ms of [120, 400, 900, 1500]) setTimeout(put, ms);
    });
  }

  /** After the reload: the scroll, the drawer, the Projects page, Context
   *  and the sheet, as kept. Once. */
  async function applyResume() {
    const r = pendingResume;
    pendingResume = null;
    if (!r) return;
    if (r.scroll && r.chat !== null && r.chat === chatId) restoreScroll(r.scroll);
    if (r.drawer) drawer = true;
    if (r.projects) openProjects(r.projects.page);
    if (r.context && chatId) contextOn = true;
    switch (r.sheet) {
      case null:
        break;
      case "rail":
        void openRail();
        break;
      case "running":
        void openRunning();
        break;
      case "aside":
        void openAside();
        break;
      case "council":
        void openCouncil();
        break;
      case "nightshift":
        openNightshift();
        break;
      case "feedback":
        openFeedback();
        break;
      case "push":
        openPush();
        break;
      case "newproject":
        openNewProject();
        break;
      case "jobs":
        // Item 746: tall, as the drawer opens it; the form's draft comes back by itself.
        if (hasFeature(remote, "jobs")) openJobs();
        break;
      case "notes":
        // The place goes in with the opening: the sheet reads it once, as it mounts.
        await openNotes(null, r.notesPid, r.notes);
        break;
      case "chat":
        if (chatId) sheet = "chat";
        break;
      default:
        sheet = r.sheet;
    }
  }

  // A card that appears at the foot (the limit's, the budget's) is
  // brought into view when he was already at the end, as a reply is.
  let cardsSeen = "";
  // Before the DOM changes: "at the end" is judged without the new card.
  $effect.pre(() => {
    const key = `${limitHere ? "L" : ""}${heldHere ? "B" : ""}`;
    if (key && key !== cardsSeen && nearBottom()) void tick().then(() => scrollToEnd());
    cardsSeen = key;
  });

  // 300 A31: an approval that arrives is brought into view — it waits on
  // him, wherever he was reading. 300 A35: a held message's row shrinks
  // the list from below; at the end, the end stays in view.
  let asksSeen = new Set<string>();
  let heldSeen = 0;
  $effect.pre(() => {
    const ids = pendingHere.map((r) => r.id);
    const fresh = ids.find((id) => !asksSeen.has(id));
    asksSeen = new Set(ids);
    if (fresh)
      void tick().then(() => {
        // Item 1171: brought into view only when his hands are off the list.
        if (finger.on(performance.now())) return;
        scroller?.querySelector(`[data-approval="${CSS.escape(fresh)}"]`)?.scrollIntoView({ block: "end", behavior: reducedMotion() ? "auto" : "smooth" });
      });
    const held = queue.length;
    if (held > heldSeen && nearBottom()) void tick().then(() => scrollToEnd());
    heldSeen = held;
  });

  // The desktop's palette (blocker 577, `/api/state.palette` from B1): B–D
  // as an attribute the style blocks select; A, none or an unknown id is
  // the default. Serve sends none, so Away draws palette A.
  $effect(() => {
    const p = remote.palette;
    if (p === "B" || p === "C" || p === "D") document.documentElement.dataset.palette = p;
    else delete document.documentElement.dataset.palette;
  });

  // ---- the screens ----------------------------------------------------------
  /** Where to start: the hash's place (a reload), else the stored one (a
   *  home-screen launch). Used once, by the first `everything`. */
  let startPlace: Place | null = null;
  /** Set while Back or Forward moves the page, so it adds no entry. */
  let navigating = false;

  /** Item 300 (A21, A37): the screen in the URL's hash — a history entry
   *  per chat, so Back returns to the chat before — and in storage. */
  function place(replace = false) {
    // Item 1352 issue 22: Home keeps the chat behind it (its "Back to" row), so a reload or relaunch has it too.
    const p: Place = home
      ? homeResume
        ? { chat: homeResume.chat, project: homeResume.project, host: chatId === homeResume.chat ? chatHost : null, home: true }
        : HOME_PLACE
      : chatId
      ? { chat: chatId, project: (asked?.chat === chatId ? asked.project : null) ?? placeProject(chatPid, projects.length > 0), host: chatHost }
      : { chat: null, project: newProject ?? (activePid || null), host: null };
    savePlace(p);
    if (navigating) return;
    const cur = placeFromHash(location.hash);
    if (samePlace(cur, p)) return;
    const url = location.pathname + location.search + placeHash(p);
    try {
      if (cur === null || replace) history.replaceState(p, "", url);
      else history.pushState(p, "", url);
    } catch {
      // A history the browser will not write (rate-limited): the screen still changes.
    }
  }

  /** Back or Forward: show the place the entry names. */
  function onPopState() {
    const p = placeFromHash(location.hash);
    if (!p || !client) return;
    navigating = true;
    try {
      if (p.home) openHome();
      else if (p.chat) void openChat(copies.get(p.chat) ?? p.chat, p.project, p.host && clients[p.host] ? p.host : active);
      else startNew(p.project);
    } finally {
      navigating = false;
    }
  }

  // The chat's own project wins over the display's guess: when the host's
  // active project moves, `chatProject` says whether this chat is in it.
  $effect(() => {
    const pid = activePid;
    if (chatId === null || projects.length === 0) return;
    // Opened before the list loaded (item 303): read its ask again now.
    if (asked) {
      const a = asked;
      asked = null;
      const o = a.chat === chatId ? resolveAsk(a.project, pid, listsUnfiled) : null;
      if (o) {
        chatPid = o.pid;
        chatProject = o.other;
        return;
      }
    }
    // A chat with no project id (the Mac's unfiled ones): not the open
    // project while one is open (300 review 1).
    if (chatPid === null && listsUnfiled) return;
    const want = chatPid === null ? (pid ? NO_PROJECT : null) : chatPid !== pid ? chatPid : null;
    if (chatProject !== want) chatProject = want;
  });

  /** Show `id` (of `project` when it is not the Mac's open one). */
  async function openChat(id: string, project: string | null = null, host: HostRole | null = active) {
    chose = true;
    drawer = false;
    const fromHome = home;
    home = false;
    const pre = preOpened;
    preOpened = false;
    if (!pre && id === chatId && project === chatProject && chatHost === host) {
      if (fromHome) place();
      return;
    }
    chatId = id;
    // Listed by the host answering now: it is that host's chat — or, an
    // Undo of a delete, the host it was deleted on (132 f), set before the
    // transcript is read so the read goes there.
    chatHost = host;
    otherState = null;
    chatLabel = (chatsBy[project ?? activePid] ?? []).find((c) => c.id === id)?.label ?? null;
    // Named now, while the host's active project is the drawer's (A29);
    // `unfiled` from a saved place stays No project (300 review 1).
    const opened = openedProject(project, activePid, listsUnfiled);
    chatProject = opened.other;
    chatPid = opened.pid;
    const ask = unresolvedAsk(project, projects.length > 0);
    asked = ask ? { chat: id, project: ask } : null;
    // Its list, for the title, when the drawer has not read it (a reload, Back).
    if (project && opened.pid && !chatsBy[opened.pid]) void loadProject(opened.pid);
    place();
    pendingNew = null;
    events = [];
    enterFrom = 0;
    draft = loadDraft(draftKey(id, null));
    void grow();
    // Item 1239: where he left this chat — the end (as ever) when he was at it, else his row.
    const kept = chatPlaceOf(chatPlaces, id);
    await refreshTranscript(true);
    if (kept && !kept.atEnd && chatId === id) restoreScroll(kept);
    if (chatHost !== active) void refreshOther();
    // Item 1014: the pill follows a model changed on the Mac since the last read.
    void readRail();
  }

  function startNew(project: string | null = null) {
    chose = true;
    drawer = false;
    home = false;
    sheet = null;
    chatId = null;
    chatHost = null;
    chatLabel = null;
    chatProject = null;
    chatPid = null;
    newProject = project && project !== activePid && !(project === NO_PROJECT && !listsUnfiled) ? project : null;
    place();
    pendingNew = null;
    live = null;
    events = [];
    enterFrom = 0;
    draft = loadDraft(draftKey(null, newProject));
    void grow();
    requestAnimationFrame(() => box?.focus());
  }

  /** Item 763 H8: show Home; the chat he was in stays one tap away. Item 1048: Home is the dock's layer — `tab`
   *  picks which of its four places shows (none: the one he left it on). */
  function openHome(tab?: PhoneTab) {
    if (tab) shell = { ...shell, tab };
    // Item 1065: Home stays mounted while away (no rebuild on the way back); it re-reads its rows as it shows.
    if (!home) homeTick++;
    const was = placeFromHash(location.hash);
    if (was?.chat && !was.home) homeResume = { chat: was.chat, project: was.project, label: chatLabel };
    chose = true;
    drawer = false;
    sheet = null;
    home = true;
    place();
  }

  /** A message Home's boxes could not hand over: the page's queue holds it. */
  function holdFromHome(chat: string, text: string, project: string | null, nonce: string) {
    queue = [...queue, newQueued(chat, text, new Date(), project, active, nonce)];
    saveQueue(queue);
  }

  function openDrawer() {
    drawer = true;
    void loadDrawer();
  }
  /** ~~Item 1048 (finish), mock phone 5 "fold into the tree": Home's
   *  rows flew into the tree as copies~~ (struck 2026-12-01): the copies were drawn at 15 px / 500 over tree rows of
   *  15.5 px / 400 that were hidden and then faded in, so the letters doubled and jumped as the drawer opened — the
   *  "letters glitch" of his demo review. The tree's groups rise in a stagger instead (CSS, `.drawer:not(.closed) .p2-tg`). */

  // ---- Item 1048: the round-2 shell — the dock's tabs, kept across switches and reloads ----
  let shell = $state(loadShell());
  /** Item 1065 (the X jump): Home and the tabs, once shown, stay mounted and are hidden while a chat or New chat is
   *  up — rebuilding them on the way back drew a half-built Home over the page for a few frames. */
  let homeKept = $state(false);
  let homeTick = $state(0);
  $effect(() => {
    if (home && !homeKept) homeKept = true;
  });
  // Item 1065: the drawer's tree read once at the start, so it is whole before the first ☰ (it grew mid-slide).
  let drawerPrimed = false;
  $effect(() => {
    if (drawerPrimed || !client || !active) return;
    drawerPrimed = true;
    void loadDrawer();
  });
  /** Home's Needs-you and running counts, for the dock's badges (item 1048 finish). */
  let homeCounts = $state({ needs: 0, running: 0 });
  /** Tabs he has opened this page load stay mounted (hidden) so each keeps its scroll, form and words. */
  let visited = $state<Record<PhoneTab, boolean>>({ home: true, chats: false, jobs: false, search: false });
  $effect(() => {
    if (home) visited = visited[shell.tab] ? visited : { ...visited, [shell.tab]: true };
  });
  $effect(() => {
    saveShell($state.snapshot(shell));
  });
  function pickTab(t: PhoneTab) {
    if (t === "chats" || t === "search") void loadDrawer();
    if (home && shell.tab === t) {
      // A second tap on the tab on screen goes to its top, as the Claude and ChatGPT apps do.
      document.querySelector<HTMLElement>(`[data-tab-page="${t}"]`)?.scrollTo({ top: 0, behavior: "smooth" });
      if (t === "search") requestAnimationFrame(() => searchBox?.focus());
      return;
    }
    openHome(t);
    if (t === "search") requestAnimationFrame(() => searchBox?.focus());
  }
  let searchBox = $state<HTMLInputElement | null>(null);
  // The Search tab's words come back after a reload (and run once the host is known).
  let searchRestored = false;
  $effect(() => {
    if (searchRestored || !client || !remote.host) return;
    searchRestored = true;
    if (shell.searchText && !search) {
      search = shell.searchText;
      searchTyped();
    }
  });
  $effect(() => {
    const t = search;
    if (searchRestored && shell.searchText !== t) shell = { ...shell, searchText: t };
  });
  function keepTabScroll(t: PhoneTab, e: Event) {
    const top = (e.currentTarget as HTMLElement).scrollTop;
    shell.scroll[t] = Math.round(top);
  }
  /** A tab page's scroll put back when it is first drawn. */
  function keepScrollAt(el: HTMLElement, t: PhoneTab) {
    const at = shell.scroll[t] ?? 0;
    if (at > 0) requestAnimationFrame(() => (el.scrollTop = at));
  }
  let haptics = $state(hapticsOn());
  function flipHaptics() {
    haptics = !haptics;
    setHaptics(haptics);
  }
  function openSettings() {
    drawer = false;
    void openRail();
  }

  // ---- item 300 (wave 8B F1): the drawer, Recents and Projects -----------------------
  /** The drawer's left edge while a finger drags it (0 open, `-drawerW`
   *  closed); null when no finger is on it and it rests open or closed. */
  let dragX = $state<number | null>(null);
  let drawerW = $state(340);
  /** The Projects list, or one project's page (blocker 1090's default). */
  let projectsView = $state<{ page: string | null } | null>(null);
  /** Every chat newest first with its project tag (A23: one stable order,
   *  not groups that move when the host's open project changes). */
  const recents = $derived(recentRows(projects, chatsBy));
  /** Recents has read at least one project's chats. */
  const recentsRead = $derived(Object.keys(chatsBy).length > 0);
  const drawerShown = $derived(drawer || dragX !== null);
  /** How far open the drawer is, 0 to 1, for the scrim. */
  const drawerOpenness = $derived(dragX !== null ? (dragX + drawerW) / drawerW : drawer ? 1 : 0);
  // Item 1048: the drawer's tree, the Chats tab's groups, and when the dock shows.
  const tree = $derived(treeGroups(projects, recents));
  // Item 1352 (1): the Chats tab's chips, busiest first, no empty projects.
  const chips = $derived(chipGroups(tree, shell.chatsFilter));
  const chatGroups = $derived(groupChats(recents, shell.chatsFilter, Date.now()));
  // Item 1065: the dock stays while the drawer opens and leaves with it (`away`, the drawer motion); his 1048 mock.
  const showDock = $derived(home && !!client && sheet === null && !projectsView);
  /** Item 1065 (Lock-on, his 1:15 PM pick): the drawer has just closed — the page, its frame and the dock play their
   *  way back (phoneR2.css `.back` / `.unpushed`) for a little longer than the longest of them (840 ms). */
  const DRAWER_BACK_MS = 900;
  let drawerBack = $state(false);
  let drawerWasShown = false;
  let drawerBackTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const shown = drawerShown;
    clearTimeout(drawerBackTimer);
    if (shown) drawerBack = false;
    else if (drawerWasShown) {
      drawerBack = true;
      drawerBackTimer = setTimeout(() => (drawerBack = false), DRAWER_BACK_MS);
    }
    drawerWasShown = shown;
  });
  /** Item 1065 (Lock-on): the drawer was opened (or is held) by a finger — it then settles at once, without the tapped
   *  open's wait for the page to lock into its card (phoneR2.css `.by-finger`). */
  let drawerByFinger = $state(false);
  $effect(() => {
    if (dragX !== null) drawerByFinger = true;
    else if (!drawer) drawerByFinger = false;
  });

  /** Everything the drawer lists, read fresh: every project's chats by its
   *  id (A28: no group waits on a read nobody started). */
  async function loadDrawer() {
    void refreshUsage();
    await refreshProjects();
    await refreshRecents();
  }

  async function refreshRecents() {
    if (!client) return;
    if (projects.length === 0) return refreshChats();
    const c = client;
    const got = await Promise.all(
      projects.map(async (p) => {
        try {
          return [p.id, await c.chats(p.id)] as const;
        } catch (e) {
          fail(e, true);
          return null;
        }
      }),
    );
    const next = { ...chatsBy };
    for (const g of got) if (g) next[g[0]] = g[1];
    // The host's open project is also read as `activePid` by the chat
    // screen: the same list, so both stay one.
    chatsBy = next;
  }

  function openProjects(page: string | null = null) {
    drawer = false;
    projectsView = { page };
    void loadDrawer();
  }

  function openProjectChat(id: string, pid: string) {
    projectsView = null;
    void openChat(id, pid);
  }

  function newChatIn(pid: string) {
    projectsView = null;
    startNew(pid === UNFILED && !projects.some((p) => p.id === UNFILED) ? null : pid);
  }

  /** Project rename and forget go through the host's routes once the
   *  page's client has them (F3 owns client.ts; patch note 300w8-patch-F1-to-F3). */
  type ProjectOps = { renameProject?: (id: string, name: string) => Promise<unknown>; forgetProject?: (id: string) => Promise<unknown> };
  const projectOps = $derived(client as unknown as ProjectOps | null);

  async function renameProject(pid: string, name: string): Promise<string | null> {
    if (!projectOps?.renameProject) return "This host cannot rename a project yet.";
    try {
      await projectOps.renameProject(pid, name);
      await refreshProjects();
      return null;
    } catch (e) {
      return e instanceof Unreachable ? `${active ? hostName(active) : "The host"} is unreachable — try again.` : "Couldn't rename the project — try again.";
    }
  }

  async function forgetProject(pid: string): Promise<string | null> {
    if (!projectOps?.forgetProject) return "This host cannot forget a project yet.";
    try {
      await projectOps.forgetProject(pid);
      await refreshProjects();
      projectsView = { page: null };
      return null;
    } catch (e) {
      return e instanceof Unreachable ? `${active ? hostName(active) : "The host"} is unreachable — try again.` : "Couldn't forget the project — try again.";
    }
  }

  /** The latest pin of the transcript's scroll; an earlier one stops. */
  let pinGen = 0;
  /** Item 1171: his finger on the transcript — the page's own scrolls wait for it (`hand.ts`). */
  const finger = new Hand();
  /**
   * Item 1352 (2): whether the view stands where HE scrolled it, not where the page put it. 313's one-screen rule
   * (`sendLands`) keeps the place on a Send only for his own; a place the page chose — a long reply's start the follow
   * fell behind on, a re-read that left the foot below — always shows his sent message (orchestrator's decision,
   * 1352 wave 1; the audit's send 3 and 4 sat ~3,000 px under a view he never moved).
   */
  let hisPlace = false;
  $effect(() => {
    const el = scroller;
    if (!el) return;
    const off = finger.attach(el);
    // A scroll while his hands are on the list (or its momentum) is his; the page's own, hands off, is not.
    const mine = () => {
      if (finger.on(performance.now())) hisPlace = true;
    };
    el.addEventListener("scroll", mine, { passive: true });
    return () => {
      off();
      el.removeEventListener("scroll", mine);
    };
  });

  function nearBottom(): boolean {
    if (!scroller) return true;
    return scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 120;
  }

  /**
   * Item 1239: a Send keeps his place unless he is close to the foot — the
   * Mac's rule exactly (`sendJumps`, item 313: within one screen height of
   * the bottom), read just before his bubble is drawn. ~~Every send went to
   * the end~~ (his words: "if i sent a msg then it auto scrolled me down to
   * the bottom"). One that lands goes there at once and holds the foot while
   * what the Send changed settles (`pinToEnd`: the Mac's instant land and
   * its 1206 settle window), until his finger takes the list.
   */
  function sendLands(): boolean {
    if (!scroller) return true;
    if (!hisPlace) return true;
    return sendJumps(scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight, scroller.clientHeight);
  }

  /** After the DOM has the new rows (a tick, not a frame: a page in the
   *  background gets no frames, and it should still land at the end). */
  function scrollToEnd(asked = false) {
    // Item 1352 issue 20: his own Send asked for it — his last scroll's grace does not stop it.
    if (asked) finger.release();
    void tick().then(() => {
      // Item 1171: never under his finger, and never a fresh smooth scroll when already there.
      if (!scroller || finger.on(performance.now()) || atEnd(scroller)) return;
      hisPlace = false;
      scroller.scrollTo({ top: scroller.scrollHeight, behavior: reducedMotion() ? "auto" : "smooth" });
    });
  }

  /** A chat just opened lands on its latest message (300 A33: a long one
   *  opened at the top on the phone — a smooth scroll over the whole log,
   *  cut short while the rows were still laying out). Instant, and again
   *  as the rows settle, until he touches the list himself. */
  function pinToEnd(asked = false) {
    // Item 1352 issue 20: a pin his own Send (or any tap of his off the list) asked for survives the 900 ms grace
    // and a momentum glide still running; only a new touch or wheel on the list after it began stops it.
    if (asked) finger.release();
    const gen = ++pinGen;
    hisPlace = false;
    let mine = true;
    const stop = () => (mine = false);
    const el = scroller;
    el?.addEventListener("touchstart", stop, { once: true, passive: true });
    el?.addEventListener("wheel", stop, { once: true, passive: true });
    const pin = () => {
      // Item 1171: a finger already down when the pin began (no touchstart after it) lets go of it too.
      if (finger.on(performance.now())) mine = false;
      if (mine && gen === pinGen && scroller === el && el) el.scrollTop = el.scrollHeight;
    };
    void tick().then(() => {
      pin();
      requestAnimationFrame(pin);
      for (const ms of [120, 400, 900]) setTimeout(pin, ms);
      setTimeout(() => {
        el?.removeEventListener("touchstart", stop);
        el?.removeEventListener("wheel", stop);
      }, 1000);
    });
  }

  /**
   * Item 1356 (phone; his words: "if I'm on a certain scrollable section of [Whole] Chat, and then I go into model
   * view and then [Whole] chat back, it should be putting me back into the same section of the scroll"). The Mac's
   * rule (`viewPlace.ts`): each view of a chat keeps its own place, by turn (`data-turn`, the log index) and offset, or
   * "at the end" (the phone's own near-the-end, as the ⌄ reads it). Read before the switch redraws; the destination's
   * place put back after it — or, the first time, the place just left. A turn under Model's floor opens Model's view
   * at its top (the Summary); a turn gone since (a compaction, an Undo) falls to the nearest surviving one.
   */
  function pickView(w: ChatView) {
    const id = chatId;
    const was = viewOf(id);
    if (!id || w === was || !scroller) {
      setView(id, w);
      return;
    }
    // His tap on the switch sits inside the list: it asked for this move, so its touch's grace does not cancel it
    // (item 1352 issue 20's rule for a control).
    finger.release();
    const leaving: ViewPlace | null = nearBottom() ? { pinned: true } : placeIn(scroller);
    saveViewPlace(id, was, leaving);
    const back = viewPlaceOf(id, w) ?? leaving;
    setView(id, w);
    if (back) putViewPlace(back);
  }
  /** A view's kept place back, as the rows settle, until he touches the list (`restoreScroll`'s hold). */
  function putViewPlace(p: ViewPlace) {
    if (p.pinned) {
      pinToEnd();
      return;
    }
    // A place he chose: 313's keep on a Send holds for it (item 1352 (2)).
    hisPlace = true;
    const gen = ++pinGen;
    const el = scroller;
    let mine = true;
    const stop = () => (mine = false);
    el?.addEventListener("touchstart", stop, { once: true, passive: true });
    el?.addEventListener("wheel", stop, { once: true, passive: true });
    const put = () => {
      if (finger.on(performance.now())) mine = false; // item 1171
      if (!mine || gen !== pinGen || !el || scroller !== el) return;
      const first = rows[fhFloor];
      const floorTurn = fhFloor > 0 && first ? (first.kind === "user" ? first.index : first.kind === "assistant" ? first.indexes[0] : null) : null;
      if (floorTurn !== null && p.turn < floorTurn) {
        el.scrollTop = 0;
        return;
      }
      const turns = [...el.querySelectorAll<HTMLElement>("[data-turn]")].map((n) => Number(n.dataset.turn)).filter(Number.isFinite);
      const turn = nearestTurn(turns, p.turn, floorTurn);
      const at = turn === null ? null : el.querySelector<HTMLElement>(`[data-turn="${turn}"]`);
      if (!at) return;
      el.scrollTop = topFor(el, at, turn === p.turn ? p.offset : 0);
    };
    void tick().then(() => {
      put();
      requestAnimationFrame(put);
      for (const ms of [120, 400, 900]) setTimeout(put, ms);
      setTimeout(() => {
        el?.removeEventListener("touchstart", stop);
        el?.removeEventListener("wheel", stop);
      }, 1000);
    });
  }

  /** The composer grows with its text to 40 % of the screen, then scrolls. */
  async function grow() {
    await tick();
    if (!box) return;
    box.style.height = "auto";
    box.style.height = `${Math.min(box.scrollHeight, Math.round(window.innerHeight * 0.4))}px`;
  }

  function typed() {
    saveDraft(draftKey(chatId, chatId ? null : newProject), draft);
    void grow();
  }

  function setDraft(text: string) {
    draft = text;
    typed();
  }

  // ---- send, the queue, stop ------------------------------------------------
  /** The last message tried and not known to have landed (wave 4 C1): when
   *  its text went back into the box and he sends it again, the try
   *  carries the same nonce, so a first try whose reply was lost is not
   *  run twice. Cleared when a try lands, or when a held copy takes the
   *  nonce with it. */
  let lastTry: Try | null = null;

  async function sendNow(as?: unknown) {
    // (an onclick hands this the event: only a literal true is the answer path)
    const asAnswer = as === true;
    const text = draft.trim();
    if (!text || readOnly) return;
    // Item 1160: a question card's answer is words for Claude, never an app command ("/x" is an answer).
    // Item 966: an app command typed alone runs instead of going as text.
    const typedCommand = !asAnswer && photos.length === 0 ? parseCommand(text, "phone") : null;
    if (typedCommand) {
      await runCommand(typedCommand);
      return;
    }
    // Item 746: "repeat every morning: …" is a job, not a message — the
    // form opens filled, and his words stay in the box until he saves it.
    const repeat = !asAnswer && hasFeature(remote, "jobs") && sameHost ? parseRepeat(text) : null;
    if (repeat) {
      openJobs(repeat);
      return;
    }
    // Item 794: "keep this current: …" is a research watch — the form opens
    // on the proposal; his words stay in the box until he saves it.
    const watch = !asAnswer && hasFeature(remote, "jobs") && sameHost ? parseWatch(text) : null;
    if (watch) {
      openJobs({ every: "", text: "", watch });
      return;
    }
    if (chatId === null) {
      await sendNew(text);
      return;
    }
    const images = imagesOf(photos);
    const documents = docsOf(photos);
    const attempt = nonceFor(lastTry, `send:${chatId}\n${text}`);
    lastTry = attempt;
    if (!sameHost) {
      await sendElsewhere(text, images, attempt.nonce, documents);
      return;
    }
    if ((link !== "online" || remote.busy) && images.length + documents.length > 0) {
      // A photo is too big to hold on the phone: the message stays in the
      // composer, photos and all, until the Mac can take it.
      note(link !== "online" ? `${HostWord} is unreachable — your message and photos stay here` : "A turn is running — send the photos when it ends");
      return;
    }
    setDraft("");
    // Item 1352 (2): read before anything of his is drawn; a held or queued message shows too (send 3 sat off screen).
    const shows = sendLands();
    if (link !== "online" || remote.busy) {
      hold(text, attempt.nonce);
      if (shows) pinToEnd(true);
      return;
    }
    const project = sendProject;
    const sentPhotos = photos;
    photos = [];
    // Item 1014: shown at once as "sending…" (never nowhere), and held after a deadline when the host is gone.
    const flying = startSending(text);
    // Item 1311: what the live reply and the log held of these words before it went.
    const joinedAt = liveHere ? joinedCount(live?.joined, text) : 0;
    const loggedAt = sameCount(events, text);
    try {
      const sentTo = chatId;
      const { status, chat: into } = await chatClient!.send(sentTo, text, { project, images, documents, nonce: attempt.nonce, ...textDeadline(images, documents) });
      endSending(flying);
      lastTry = null;
      remote = { ...remote, busy: true };
      // Item 1172: Away put it into its copy of the Mac chat — the page goes there, so the reply streams here.
      followCopy(sentTo, into);
      if (status !== "queued") turnChat = chatId;
      // The Mac opened the chat's project to send (blocker 665).
      if (project) void refreshProjects();
      if (status === "queued") {
        // The Mac has it behind the running turn (backlog 132): it lands
        // in the transcript when its own turn runs, so nothing is drawn
        // yet — a row drawn now would vanish on the re-read.
        // Item 1121 wave 2 (d): a ChatGPT reply takes no message mid-reply from here; it goes when the reply ends.
        note(queuedNote(chatEngineOf(events, remote.engine)));
        // Item 1311: and his message waits under the reply, flown in from the box, as on the Mac.
        midJoin(chatId, text, joinedAt, loggedAt, box, shows);
        if (shows) pinToEnd(true);
        return;
      }
      live = emptyTurn();
      // It flies up from the box (backlog 194); the box's words are gone
      // already, but it has not moved.
      launch("phone", box);
      unsettle(chatId, text);
      // Item 1352 issue 20: decided where he was when he tapped Send (`shows`), not after the answer came back.
      const lands = shows;
      // Drawn at once rather than after the log's re-read: his message is
      // the one thing on the page he already knows the text of.
      events = [
        ...events,
        {
          event: "user_message",
          text,
          at: new Date().toISOString(),
          ...(images.length > 0 ? { images } : {}),
          ...(documents.length > 0 ? { documents } : {}),
        },
      ];
      // Item 1316 (1): the live fold starts here, whole, on this log.
      startLiveFold(true, chatId);
      if (lands) pinToEnd(true);
    } catch (e) {
      // Nothing sent: the photos go back into the composer.
      photos = [...sentPhotos, ...photos];
      endSending(flying);
      if (e instanceof Unreachable && images.length + documents.length === 0) hold(text, attempt.nonce);
      else if (e instanceof Unreachable) {
        note(`${HostWord} is unreachable — your message and photos stay here`);
        if (!draft) setDraft(text);
      } else {
        // A refusal (409, 401, a 5xx) is not a hold: the text goes back
        // into the composer rather than nowhere, so nothing typed is lost.
        fail(e);
        if (!draft) setDraft(text);
      }
    }
  }

  /*
   * Item 966 (916's item A): the app's commands from the phone's chat box,
   * each through what this page already does — the aside sheet's ask, the
   * Model sheet's rail, the message menu's Rewind, the chat menu's Rename,
   * the Context sheet, New chat, the drawer's search. The box empties only
   * when the command goes; a refusal says why and leaves it as typed.
   */
  async function runCommand({ cmd, arg }: TypedCommand): Promise<void> {
    const needsChat = cmd.name === "aside" || cmd.name === "rename" || cmd.name === "rewind" || cmd.name === "context" || cmd.name === "fork" || cmd.name === "council";
    if (needsChat && !chatId) {
      note(`Open a chat first — /${cmd.name} acts on the chat on screen`);
      return;
    }
    switch (cmd.name) {
      case "aside": {
        if (!arg) return note("Type the question after /aside");
        if (!hasFeature(remote, "aside")) return note(missingSentence(remote.host, "This Mac's Nightloom is older than the phone page: update it to ask aside from here."));
        await openAside();
        if (await askAside(arg)) setDraft("");
        return;
      }
      case "model":
      case "effort": {
        if (!arg) return void openRail();
        if (!client || !hasFeature(remote, "rail")) return void openRail();
        if (!rail) {
          try {
            rail = await client.rail();
          } catch (e) {
            return fail(e);
          }
        }
        const agent = (rail?.engine ?? "claude-code") === "claude-code";
        if (cmd.name === "effort") {
          const level = agent ? effortLevel(arg) : null;
          if (!agent) return void openRail();
          if (level === null) return note(`No effort “${arg}” — try default, low, medium, high, xhigh, max`);
          if (await patchRail({ effort: level })) setDraft("");
          return;
        }
        const list = rail?.models?.length ? rail.models : ["sonnet", "opus", "fable", "haiku"];
        const row = pickRow(arg, list.map((m) => ({ id: m, label: m })));
        const model = row ? row.id : /^claude-[a-z0-9.-]+$/i.test(arg) ? arg : null;
        if (model === null) return note(`No model “${arg}” — try ${list.join(", ")}`);
        if (await patchRail({ model })) setDraft("");
        return;
      }
      case "rename": {
        if (!arg) return beginRename();
        if (!chatClient || !chatId) return;
        try {
          await chatClient.rename(chatId, arg, sendProject);
          setDraft("");
          note("Renamed");
          await refreshChats();
        } catch (e) {
          // His name stays: the sheet opens with it.
          renameText = arg;
          sheet = "rename";
          fail(e, false, "rename the chat");
        }
        return;
      }
      case "rewind": {
        const flags = liveFlags(events);
        let at = -1;
        for (let i = events.length - 1; i >= 0; i--) {
          if (events[i].event === "user_message" && flags[i]) {
            at = i;
            break;
          }
        }
        if (at < 0) return note("Nothing to rewind");
        // Item 1239: the box held only "/rewind" — the message takes its place (the Mac's 247).
        const back = rewoundText($state.snapshot(events) as SessionEvent[], [{ op: "rewind", to: at }]);
        if (await act([{ op: "rewind", to: at }], "Rewound")) setDraft(back ?? "");
        return;
      }
      case "context": {
        setDraft("");
        contextOn = true;
        return;
      }
      case "new": {
        const kind = newKind(arg);
        if (kind === null) return note("/new takes code, chat, incognito or ephemeral");
        if (kind !== "default") return note(`The phone starts the project's own kind of chat — a ${kind === "build" ? "Claude Code" : kind} chat is the Mac's (⌘K)`);
        setDraft("");
        startNew();
        return;
      }
      case "search": {
        setDraft("");
        drawer = true;
        if (arg) {
          search = arg;
          searchTyped();
        }
        return;
      }
      // Item 967: the second batch's rows the page can run.
      case "fork": {
        // The message menu's "Checkpoint here", on the last exchange.
        if (!opOk("checkpoint")) return note(missingSentence((chatState ?? remote).host, "This Mac's Nightloom is older than the phone page."));
        const flags = liveFlags(events);
        let at = -1;
        for (let i = events.length - 1; i >= 0; i--) {
          if (events[i].event === "user_message" && flags[i]) {
            at = i;
            break;
          }
        }
        if (at < 0) return note("Nothing to fork from yet — send a message first");
        if (await act([checkpointAction(at)], "Checkpoint set — helpers fork from here")) setDraft("");
        return;
      }
      case "council": {
        // The council sheet, with the message in the box: its Send asks.
        setDraft(arg);
        await openCouncil();
        return;
      }
      case "project": {
        if (!arg) {
          setDraft("");
          return openProjects(null);
        }
        const row = pickRow(arg, projects.map((p) => ({ id: p.id, label: p.name })));
        if (!row) return note(`No project “${arg}” — try ${projects.map((p) => p.name).join(", ")}`);
        setDraft("");
        openProjects(row.id);
        return;
      }
    }
  }

  /** A new chat (item 246): the Mac opens the project, starts the chat and
   *  sends the first message. Nothing is held for a new chat — his text
   *  stays in the composer until the Mac can take it. */
  async function sendNew(text: string) {
    if (link !== "online") {
      note(`${HostWord} is unreachable — your message stays here`);
      return;
    }
    if (remote.busy) {
      note("The Mac is running a turn — start the new chat when it ends");
      return;
    }
    const before = remote.active_chat;
    const images = imagesOf(photos);
    const documents = docsOf(photos);
    const attempt = nonceFor(lastTry, `new:${newProject}\n${text}`);
    lastTry = attempt;
    try {
      const status = await client!.newChat(newProject, text, images, attempt.nonce, documents);
      lastTry = null;
      pendingNew = { before };
      setDraft("");
      photos = [];
      remote = { ...remote, busy: true };
      if (status === "queued") return;
      turnChat = NEW_CHAT_TURN;
      live = emptyTurn();
      launch("phone", box);
      events = [
        {
          event: "user_message",
          text,
          at: new Date().toISOString(),
          ...(images.length > 0 ? { images } : {}),
          ...(documents.length > 0 ? { documents } : {}),
        },
      ];
      scrollToEnd(true);
    } catch (e) {
      fail(e);
    }
  }

  /**
   * Item 1311: his messages the host took into its running turn (`queued`), drawn as the Mac's waiting bubble under
   * the live reply — flown into from where the words were — until the turn takes them (drawn where the model read
   * them, `LiveTurn.joined`), the log holds them, or the turn ends. ~~a toast, and nothing drawn until the turn's end~~
   */
  let midSent = $state<MidSent[]>([]);
  let midSeq = 0;
  const midHere = $derived(midSent.filter((m) => m.chat === chatId));
  $effect(() => {
    const joined = liveHere ? live?.joined : undefined;
    const ev = events;
    const chat = chatId;
    untrack(() => {
      if (midSent.length === 0) return;
      const next = stillWaiting(midSent, chat, joined, (t) => sameCount(ev, t));
      if (next.length !== midSent.length) midSent = next;
    });
  });
  /** The host answered `queued`: a waiting bubble flies in from `from` — or, when the turn took it before the answer
   *  came back, its joined bubble flies from there. */
  function midJoin(chat: string | null, text: string, joinedBefore: number, loggedBefore: number, from: Element | null, asked?: boolean) {
    if (!chat || chat !== chatId) return;
    if (liveHere && joinedCount(live?.joined, text) > joinedBefore) {
      launch(PHONE_QUEUED, from);
      const l = takeLaunch(PHONE_QUEUED);
      void tick().then(() => flyJoinedFrom(scroller ?? document, text, l));
      return;
    }
    // Item 1352 issue 20: his Send's own decision when it came from his tap; a held one going later reads the place now.
    const lands = asked ?? sendLands();
    launch(PHONE_QUEUED, from);
    midSent = [
      ...midSent,
      { id: ++midSeq, chat, text, joinedBefore, loggedBefore, line: midLine(chatEngineOf(events, remote.engine)), at: Date.now(), liveSeen: live !== null && live !== endedLive },
    ];
    if (lands) pinToEnd(asked !== undefined);
  }
  /** A waiting bubble leaving: the joined one that replaces it brightens from its dim (item 1084). */
  function midLeaves(_node: HTMLElement, text: string) {
    return { destroy: () => noteLeft(text) };
  }

  /** Item 1014: messages on their way (the send not yet answered), drawn above the held ones. */
  let sending = $state<{ id: number; text: string }[]>([]);
  let sendingSeq = 0;
  function startSending(text: string): number {
    const id = ++sendingSeq;
    sending = [...sending, { id, text }];
    return id;
  }
  function endSending(id: number) {
    sending = sending.filter((m) => m.id !== id);
  }
  /** A text-only send gets the deadline; one with photos or files waits (an upload can be slow, and it is not held). */
  function textDeadline(images: unknown[], documents: unknown[]): { deadlineMs?: number } {
    return images.length + documents.length === 0 ? { deadlineMs: SEND_DEADLINE_MS } : {};
  }

  /** Hold `text` for later; `nonce` is its first try's, when it had one
   *  (the held copy is that message, not another). */
  function hold(text: string, nonce: string | null = null) {
    if (nonce && lastTry?.nonce === nonce) lastTry = null;
    queue = [...queue, newQueued(chatId, text, new Date(), sendProject, chatRole, nonce)];
    saveQueue(queue);
    const who = chatRole === "away" ? "Away" : "the Mac";
    note(link === "online" && sameHost ? "Held — goes when the turn ends" : `Held — goes when ${who} is reachable`);
  }

  /** Item 1172: Back or Forward to a Mac chat whose sends now go into Away's copy shows the copy. */
  const copies = new Map<string, string>();

  /**
   * Item 1172: the host put a send for `from` into another chat — Away's
   * copy of a Mac chat (the 202's `chat`). When `from` is on screen the page
   * moves to the copy so `busyHere` and the live reply match it: the same
   * rows and scroll (nothing is re-read), the half-typed draft under the
   * copy's key, and the history entry replaced, so Back never lands on the
   * pre-copy id. `answering`: the host that took it is the one whose state
   * the page reads (`remote`), whose open chat is the copy now.
   */
  function followCopy(from: string | null, to: string | null, answering = true) {
    if (!from || !to || to === from) return;
    copies.set(from, to);
    if (answering && remote.active_chat === from) remote = { ...remote, active_chat: to };
    if (turnChat === from) turnChat = to;
    if (homeResume?.chat === from) homeResume = { ...homeResume, chat: to };
    if (chatId !== from) return;
    const typed = draft;
    // The title stays the chat's own until the host lists the copy.
    chatLabel = currentChat?.label ?? chatLabel;
    chatId = to;
    if (asked?.chat === from) asked = { ...asked, chat: to };
    saveDraft(draftKey(from, null), "");
    if (typed.trim()) saveDraft(draftKey(to, null), typed);
    place(true);
    void refreshChats();
  }

  /**
   * A message in a chat of the host not answering now (wave 3): it goes to
   * that chat's own host, never the answering one. When that host cannot
   * be reached it is held for it (photos stay in the composer).
   */
  async function sendElsewhere(text: string, images: ImageInput[], nonce: string, documents: DocumentInput[] = []) {
    if (!chatClient || !chatId) return;
    const sentPhotos = photos;
    // Item 1352 issue 20: where he was when he tapped Send.
    const shows = sendLands();
    setDraft("");
    photos = [];
    const flying = startSending(text);
    try {
      const sentTo = chatId;
      const { status, chat: into } = await chatClient.send(sentTo, text, { project: sendProject, images, documents, nonce, ...textDeadline(images, documents) });
      endSending(flying);
      lastTry = null;
      followCopy(sentTo, into, false);
      // Backlog 374: the Mac hands a queued message to the running turn at
      // its next step (and holds it for the turn's end only when it cannot).
      note(status === "queued" ? (chatRole === "away" ? "Sent to Away — it goes when its turn ends" : "Sent to the Mac mid-turn — Claude takes it as soon as it can") : `Sent to ${chatRole === "away" ? "Away" : "the Mac"}`);
      if (status !== "queued") unsettle(chatId, text);
      const lands = shows;
      // Item 1311: it flies up from the box, as a send to the answering host does (backlog 194).
      launch("phone", box);
      events = [
        ...events,
        {
          event: "user_message",
          text,
          at: new Date().toISOString(),
          ...(images.length > 0 ? { images } : {}),
          ...(documents.length > 0 ? { documents } : {}),
        },
      ];
      if (lands) pinToEnd(true);
    } catch (e) {
      photos = [...sentPhotos, ...photos];
      endSending(flying);
      if (e instanceof Unreachable && images.length + documents.length === 0) hold(text, nonce);
      else {
        if (!(e instanceof Unreachable)) fail(e);
        else note(`${chatRole === "away" ? "Away" : "The Mac"} is unreachable — your message and photos stay here`);
        if (!draft) setDraft(text);
      }
    }
  }

  function takeBack(id: string) {
    const q = queue.find((m) => m.id === id);
    if (!q) return;
    // Held for another chat: ask where it goes (A36).
    if (heldTap(q, chatId) === "ask") {
      heldAsk = id;
      return;
    }
    queue = queue.filter((m) => m.id !== id);
    saveQueue(queue);
    // Into the box, beside anything already there — never over it.
    setDraft(joinDraft(draft, q.text));
  }

  /** A held message for another chat goes back to that chat's composer,
   *  and that chat opens (A36): the text is never lost, nor sent here. */
  async function editHeldInItsChat(id: string) {
    const q = queue.find((m) => m.id === id);
    heldAsk = null;
    if (!q) return;
    queue = queue.filter((m) => m.id !== id);
    saveQueue(queue);
    const key = draftKey(q.chat, q.chat ? null : (q.project ?? null));
    saveDraft(key, joinDraft(loadDraft(key), q.text));
    if (q.chat) await openChat(q.chat, q.project ?? null, q.host ?? active);
    else startNew(q.project ?? null);
  }

  function discardHeld(id: string) {
    heldAsk = null;
    queue = queue.filter((m) => m.id !== id);
    saveQueue(queue);
    note("Held message discarded");
  }

  /** Try a refused held message again (A30). */
  function retryHeld(id: string) {
    queue = queue.map((q) => (q.id === id ? { ...q, failed: undefined } : q));
    saveQueue(queue);
    void drainQueue();
  }

  /** The oldest held message goes when the Mac is reachable and idle; the
   *  next waits for that turn's end. */
  async function drainQueue() {
    if (!client || link !== "online" || remote.busy || queue.length === 0) return;
    // Only the answering host's held messages: one for the other host
    // waits for it (a chat from Away is never sent to the Mac).
    const next = nextHeldFor(triable(queue), active);
    if (!next) return;
    // Item 1311: what the live reply and the log held of these words before it went.
    const joinedAt = liveHere && next.chat === chatId ? joinedCount(live?.joined, next.text) : 0;
    const loggedAt = next.chat === chatId ? sameCount(events, next.text) : 0;
    try {
      const { status, chat: into } = await client.send(next.chat, next.text, { project: next.project ?? null, nonce: next.nonce ?? next.id });
      // Item 1311: where the held row was, read before it leaves — the message flies from there (the Mac's held bubble's Send now).
      const heldEl = document.querySelector(`[data-held-id="${CSS.escape(next.id)}"]`);
      queue = queue.filter((q) => q.id !== next.id);
      saveQueue(queue);
      remote = { ...remote, busy: true };
      // Item 1172: as a send's — the held message went into Away's copy; the page follows when it shows that chat.
      followCopy(next.chat, into);
      const went = into ?? next.chat;
      if (status !== "queued") turnChat = went;
      if (status === "queued") {
        note("The Mac is mid-turn — the held message goes when it ends");
        midJoin(went, next.text, joinedAt, loggedAt, heldEl);
        return;
      }
      if (went === chatId) {
        launch("phone", heldEl);
        live = emptyTurn();
        unsettle(chatId, next.text);
        const lands = sendLands();
        events = [...events, { event: "user_message", text: next.text, at: new Date().toISOString() }];
        startLiveFold(true, chatId);
        if (lands) pinToEnd();
      }
    } catch (e) {
      // Refused (A30): the row says so and offers Retry; it is not tried
      // again at every turn's end, nor shown as a banner with a path.
      if (e instanceof ApiError && e.status !== 401) {
        const why = plainError(e.message, "send").text;
        queue = queue.map((q) => (q.id === next.id ? { ...q, failed: why } : q));
        saveQueue(queue);
      } else fail(e);
    }
  }

  /** Item 1316 (3): when Stop was last pressed here — a waiting message sent before it is held on the Mac. */
  let stopAskedAt: number | null = null;
  async function stop() {
    if (!client) return;
    sheet = null;
    stopAskedAt = Date.now();
    try {
      // A retry line says "stopping" from here (item 474, as the Mac's 441).
      live = retryStopping(live);
      // The chat this page shows (backlog 159, A3), not the Mac's screen.
      await (chatClient ?? client).cancel(chatId);
      remote = { ...remote, pending: [] };
    } catch (e) {
      fail(e);
    }
  }

  // ---- the chat's actions ------------------------------------------------------
  function beginRename() {
    renameText = currentChat?.label ?? "";
    sheet = "rename";
  }

  async function saveRename() {
    const t = renameText.trim();
    if (!chatClient || !chatId || !t) return;
    try {
      await chatClient.rename(chatId, t, sendProject);
      sheet = null;
      note("Renamed");
      await refreshChats();
    } catch (e) {
      // The sheet stays open with his text in it.
      fail(e, false, "rename the chat");
    }
  }

  async function openOnMac() {
    if (!chatClient || !chatId) return;
    sheet = null;
    try {
      await chatClient.open(chatId, sendProject);
      note("Opened on the Mac");
    } catch (e) {
      fail(e, false, "open it on the Mac");
    }
  }

  // ---- wave 1C: the Mac's actions on a chat (design §4 `act`) ------------------
  /**
   * Run `actions` in order on `chat` and draw what the Mac answers: the
   * log after, and — a fork, an Edit and send — the new chat it switched
   * to. `starts`: the action starts a turn (Continue, Edit and send), so
   * the live fold opens. A refusal (409: a turn running, blocker 665) is
   * the Mac's sentence in the error bar, and nothing on the page changes.
   */
  async function actOn(
    chat: string,
    project: string | null,
    actions: ChatAction[],
    /** Item 1362: or words from the Mac's reply note (Compact armed / cancelled). */
    label: string | ((note: string | undefined) => string),
    starts = false,
    role: HostRole | null = chatRole,
  ): Promise<boolean> {
    // The chat's own host (wave 3), never the other.
    const via = role ? clients[role] : null;
    if (!via) return false;
    try {
      let reply = null;
      // Backlog 364: each action aimed from the list its index was read
      // from — this chat's, while it is the one shown.
      const held = chat === chatId ? $state.snapshot(events) : null;
      for (const a of actions) reply = await via.act(chat, held ? aimAction(held as SessionEvent[], a) : a, project);
      // The Mac opened the chat's project to act on it (665).
      if (project) await refreshProjects();
      if (reply && chat === chatId) {
        if (reply.chat && reply.chat !== chatId) {
          chatId = reply.chat;
          chatProject = null;
          place();
          draft = loadDraft(draftKey(reply.chat, null));
          void grow();
          void refreshChats();
        } else if (project) chatProject = null;
        if (Array.isArray(reply.events) && reply.events.length > 0) {
          events = reply.events;
          enterFrom = transcriptRows(reply.events).length;
        } else await refreshTranscript();
      }
      // The Mac opened the chat to act on it (design §4): it is the Mac's
      // open chat now, until the next state read says otherwise.
      if (reply && chat === chatId && reply.chat) remote = { ...remote, active_chat: reply.chat };
      if (starts) {
        live = emptyTurn();
        turnChat = reply?.chat ?? chat;
        remote = { ...remote, busy: true };
        scrollToEnd();
      }
      // Item 1264: a rewind, fork or edit whose history copy could not be cut says so after its label.
      const said = actToast(typeof label === "function" ? label(reply?.note) : label, actions, reply?.note);
      note(said.text, null, said.ms ?? 4000);
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }

  async function act(actions: ChatAction[], label: string | ((note: string | undefined) => string), starts = false): Promise<boolean> {
    if (!chatId) return false;
    return actOn(chatId, sendProject, actions, label, starts);
  }

  /** Item 1239: the message menu's actions — a Rewind that drops one of his messages puts its text back in the
   *  box, after anything he had typed there (`rewindBack.ts`, the Mac's 247). */
  async function menuAct(actions: ChatAction[], label: string, starts = false): Promise<boolean> {
    const chat = chatId;
    const back = rewoundText($state.snapshot(events) as SessionEvent[], actions);
    const ok = await act(actions, label, starts);
    if (ok && back !== null && chatId === chat) setDraft(boxAfterRewind(draft, back));
    return ok;
  }

  /** The project whose list holds `chat`, as far as the drawer has read
   *  (the Mac's running rows carry no project); null is the open one. */
  function projectOf(chat: string): string | null {
    for (const [pid, list] of Object.entries(chatsBy)) if (pid !== activePid && list.some((c) => c.id === chat)) return pid;
    return null;
  }

  function openMenu(row: Row, part: TextPart | null = null, tool: ToolRow | null = null) {
    if (!chatId || row.kind === "note") return;
    error = null;
    menuOn = { row, part, tool };
    sheet = "message";
  }

  /** A sent file's tap (backlog 343): fetched with the bearer like every
   *  call, then handed to the browser as a download of its own name —
   *  on the iPhone, the preview with Share and Save to Files. */
  let fetching = $state<string | null>(null);
  async function openSent(f: SentFile) {
    if (!client || fetching) return;
    fetching = f.id;
    try {
      const blob = await client.sentFile(f);
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = f.name;
      a.rel = "noopener";
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 60_000);
    } catch (e) {
      showError(String(e instanceof Error ? e.message : e), `fetch ${f.name}`);
    } finally {
      fetching = null;
    }
  }
  function sizeWord(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  /** Copy without the Clipboard API, which a page served over plain HTTP
   *  (the tailnet listener, blocker 660) does not get. */
  /** Item 1048 (finish): a whole reply's Copy (its words, without removed parts); the icon is a check a moment. */
  let copiedRow = $state<number | null>(null);
  function copyReply(r: Row, i: number) {
    if (r.kind !== "assistant") return;
    copy(
      r.seq
        .map((x) => (x.kind === "text" && !x.part.removed ? x.part.text : ""))
        .filter(Boolean)
        .join("\n\n"),
    );
    copiedRow = i;
    setTimeout(() => (copiedRow = copiedRow === i ? null : copiedRow), COPIED_MS);
  }
  // Item 1048 (finish): the New chat sheet's model, effort and mode chips read the rail once, quietly.
  let railTried = false;
  $effect(() => {
    // Item 1061: a chat's composer shows the effort chip too (mock phone 9/10), so the rail is read in a chat as well.
    if (!fil || rail || railTried || !client || !hasFeature(remote, "rail")) return;
    railTried = true;
    const c = client;
    c.rail().then(
      (r) => {
        if (!rail) rail = r;
      },
      () => {},
    );
  });

  function copy(text: string) {
    const done = () => note("Copied");
    try {
      if (window.isSecureContext && navigator.clipboard) {
        void navigator.clipboard.writeText(text).then(done, () => copyByHand(text));
        return;
      }
    } catch {
      // fall through
    }
    copyByHand(text);
  }
  function copyByHand(text: string) {
    const t = document.createElement("textarea");
    t.value = text;
    t.setAttribute("readonly", "");
    t.style.position = "fixed";
    t.style.opacity = "0";
    document.body.appendChild(t);
    t.select();
    t.setSelectionRange(0, text.length);
    let ok = false;
    try {
      ok = document.execCommand("copy");
    } catch {
      ok = false;
    }
    t.remove();
    note(ok ? "Copied" : "Could not copy on this phone");
  }

  /**
   * Long-press (wave 1C): 450 ms held still opens the menu; a move of
   * more than 8 px is a scroll and cancels it. The inner press (a block of
   * a reply) stops the outer (the reply) from starting. A right-click, for
   * the harness and a desktop browser, opens it at once.
   */
  function press(node: HTMLElement, fn: () => void) {
    let run = fn;
    let timer: number | null = null;
    let x = 0;
    let y = 0;
    let fired = false;
    const cancel = () => {
      if (timer !== null) clearTimeout(timer);
      timer = null;
    };
    const down = (e: PointerEvent) => {
      if (e.button !== 0) return;
      e.stopPropagation();
      fired = false;
      x = e.clientX;
      y = e.clientY;
      cancel();
      timer = window.setTimeout(() => {
        timer = null;
        fired = true;
        navigator.vibrate?.(10);
        run();
      }, 450);
    };
    const move = (e: PointerEvent) => {
      if (timer !== null && Math.hypot(e.clientX - x, e.clientY - y) > 8) cancel();
    };
    const click = (e: MouseEvent) => {
      // The click that ends a long-press is not a tap on what is under it.
      if (fired) {
        e.preventDefault();
        e.stopPropagation();
        fired = false;
      }
    };
    const ctx = (e: MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
      cancel();
      run();
    };
    node.addEventListener("pointerdown", down);
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", cancel);
    node.addEventListener("pointercancel", cancel);
    node.addEventListener("pointerleave", cancel);
    node.addEventListener("click", click, true);
    node.addEventListener("contextmenu", ctx);
    return {
      update(next: () => void) {
        run = next;
      },
      destroy() {
        cancel();
        node.removeEventListener("pointerdown", down);
        node.removeEventListener("pointermove", move);
        node.removeEventListener("pointerup", cancel);
        node.removeEventListener("pointercancel", cancel);
        node.removeEventListener("pointerleave", cancel);
        node.removeEventListener("click", click, true);
        node.removeEventListener("contextmenu", ctx);
      },
    };
  }

  // ---- wave 1C: the chat sheet's new rows ----------------------------------------
  async function deleteChat() {
    if (!chatId) return;
    const id = chatId;
    const label = currentChat?.label ?? "Chat";
    const project = sendProject;
    const host = chatRole;
    // The new chat after the delete is in the deleted chat's project, not
    // the host's open one (300 B4); No project where the host lists it.
    const home = chatPid ?? (projects.some((p) => p.id === NO_PROJECT) ? NO_PROJECT : null);
    const ok = await actOn(id, project, [{ op: "delete" }], "Moved to the trash");
    if (!ok) {
      sheet = "chat";
      return;
    }
    sheet = null;
    trashed = { id, label, project, host };
    startNew(home);
    void refreshChats();
  }

  async function undeleteChat() {
    const t = trashed;
    if (!t) return;
    const ok = await actOn(t.id, t.project, [{ op: "undelete" }], "Restored", false, t.host);
    if (!ok) return;
    trashed = null;
    await refreshProjects();
    await refreshChats();
    await openChat(t.id, t.project, t.host ?? active);
  }

  async function continueTurn() {
    sheet = null;
    await act([{ op: "continue" }], `Continuing on ${hostWord}`, true);
  }

  async function switchKind() {
    const next = currentChat?.kind === "build" ? "chat" : "build";
    sheet = null;
    if (await act([{ op: "kind", kind: next }], next === "build" ? "Now a build chat" : "Now a plain chat")) void refreshChats();
  }

  // ---- wave 3 B2: the other host's state, the cards, Compact, Speak it --------
  /** The state of the chat's host when it is not the one answering. */
  async function refreshOther() {
    const via = chatClient;
    const id = chatId;
    if (!via || sameHost || !id) return;
    try {
      const st = await via.state();
      if (id === chatId && !sameHost) otherState = st;
    } catch {
      // Unreachable: no cards from it; the send path says the rest.
      if (id === chatId) otherState = null;
    }
  }

  /** `/api/running` for its budget ledger only (quiet on failure). */
  async function refreshBudget() {
    if (!client) return;
    try {
      running = await client.running();
    } catch {
      // The card stays as it was; the Mac's own card still answers.
    }
  }

  /** Resume a turn the usage limit paused: the host's own resume, which
   *  before the reset is scheduled there for the reset — the page sends
   *  nothing sooner (item 164). Pressed once: the Mac's resume cancels a
   *  scheduled one on a second press, so the button holds after. */
  async function resumeLimit() {
    const p = limitHere;
    const id = chatId;
    if (!p || !id || limitBusy) return;
    const card = limitCard(p, Date.now());
    limitBusy = true;
    const ok = await act([resumeAction()], card.early && card.at ? `Continue set for ${clock12(card.at)}` : "Continuing", !card.early);
    limitBusy = false;
    if (ok && card.early && card.at) limitSet = { ...limitSet, [id]: card.at };
  }

  /** The budget card's answer, as the Mac's card sends it. */
  async function answerBudget(decision: "continue" | "wrap" | "stop") {
    if (budgetBusy) return;
    budgetBusy = true;
    const words = { continue: "Continuing past the line", wrap: "Wrapping up", stop: "Stopped here" }[decision];
    if (await act([budgetAction(decision)], words)) await refreshBudget();
    budgetBusy = false;
  }

  // Item 1063: the live compaction's Undo and "Never auto-compact this chat", in the chat's ⋯ menu.
  let autoNever = $state<boolean | null>(null);
  let autoFloor = $state<ChatFloor>(null);
  let autoOn = $state<boolean | null>(null);
  const ccHost = $derived(remote.engine === "claude-code");
  $effect(() => {
    // Read once each time the menu opens on a chat (not on every state poll).
    if (sheet !== "chat" || !chatId || !ccHost) return;
    const c = chatId;
    untrack(() => {
      autoNever = null;
      void readNever(chatRole ? clients[chatRole] : null, c, sendProject).then((n) => {
        if (chatId !== c) return;
        autoNever = n?.never ?? null;
        autoFloor = n?.floor ?? null;
        autoOn = n?.on ?? null;
      });
    });
  });
  async function flipAutoNever() {
    const via = chatRole ? clients[chatRole] : null;
    if (!chatId || !via || autoNever === null) return;
    try {
      autoNever = await setNeverOn(via, chatId, sendProject, !autoNever);
    } catch (e) {
      fail(e);
    }
  }
  const uncompactChat = () => ((sheet = null), void act([{ op: "uncompact" }], undoneToast(undoGoesTo(events), hostWord)));

  // Item 1271: the busy-stretch card — read from the Mac each time the chat settles on a new reply.
  let phoneSwap = $state<BusyOffer | null>(null);
  let swapActing = $state(false);
  // Asked only of a chat whose newest reply is past the card's size (no card can show under it).
  const swapBig = $derived(newestContext(events) >= SWAP_AT);
  const swapRead = $derived(ccHost && chatId && !liveHere && swapBig ? `${chatId}:${rows.length}` : null);
  $effect(() => {
    const [k, c] = [swapRead, chatId];
    if (!k || !c) {
      phoneSwap = null;
      return;
    }
    untrack(() => {
      void readSwap(chatRole ? clients[chatRole] : null, c, sendProject).then((o) => {
        if (chatId === c) phoneSwap = o;
      });
    });
  });
  async function swapAnswer(answer: "accept" | "dismiss") {
    const [via, c] = [chatRole ? clients[chatRole] : null, chatId];
    if (!via || !c || swapActing) return;
    swapActing = true;
    try {
      await answerSwap(via, c, sendProject, answer);
    } catch (e) {
      fail(e);
    } finally {
      phoneSwap = null;
      swapActing = false;
    }
  }

  // Item 1058: on a Claude Code chat the Mac runs his Compact (ledger + record, a minute or two).
  let compactBusy = $state(false);
  /** Item 1362: chats whose Compact the Mac armed from this phone (its reply said so); cleared when the turn ends. */
  let compactArmed = $state<Record<string, true>>({});
  /** A Compact request is on its way (arming shows no "Compacting…", but a double tap must not send twice). */
  let compactSending = false;
  const compactWaitsHere = $derived(link === "online" && remote.busy && remote.engine === "claude-code" && chatId === remote.active_chat);
  $effect(() => {
    if (!remote.busy && Object.keys(compactArmed).length > 0) compactArmed = {};
  });
  async function compactChat() {
    sheet = null;
    if (compactBusy || compactSending) return;
    compactSending = true;
    const chat = chatId;
    // Item 1362: while a turn runs the Mac arms "compact when it ends"; armed, the tap cancels — the words follow what
    // the Mac's reply says it did (compactPhone1362.ts), not a guess.
    let outcome: PhoneCompactOutcome = null;
    compactBusy = !compactWaitsHere;
    try {
      const ok = await act([{ op: "compact" }], (note) => compactToast((outcome = compactOutcome(note)), hostWord));
      if (ok && chat) {
        const next = { ...compactArmed };
        delete next[chat];
        compactArmed = outcome === "armed" ? { ...next, [chat]: true } : next;
      }
      if (ok && outcome === null) void refreshChats();
    } finally {
      compactBusy = false;
      compactSending = false;
    }
  }

  /** The chat's last reply, read again, for voice mode's "Speak it"; null
   *  while a turn still runs in it or it ends with his message. */
  async function lastReply(): Promise<string | null> {
    await refreshState();
    await refreshTranscript();
    if (busyHere) return null;
    return speakText(events);
  }

  // ---- wave 1C: the rail, running tasks, usage ---------------------------------
  /** Item 824: the Mac's Context and Plan card as a sheet, from the
   *  header's dial or the context row: context, 5 h, week, his stop line
   *  (the rail's limits), Itemise opening the Context sheet. The reading
   *  and the rail are refreshed as it opens; what is missing is left out. */
  function openDials() {
    sheet = "dials";
    void refreshUsage();
    void learnLimit();
    if (!rail && client && hasFeature(remote, "rail")) {
      void client
        .rail()
        .then((r) => (rail = r))
        .catch(() => {
          // No tick until the rail is read.
        });
    }
  }
  /** Item 1182: a ChatGPT or Gemini chat's own plan (the Mac's last reading), not Claude's. */
  const ownPlan = $derived(
    enginePlan(remote.engine, { codexPlan: usage?.engines?.codex ?? null, geminiPlan: usage?.engines?.gemini ?? null }),
  );
  const ownChip = $derived(ownPlan ? codexChip(ownPlan.plan, now, ownPlan.name) : null);
  const dialFigures = $derived.by((): DialFigures => {
    const p = usage?.plan && usage.plan.source !== "none" && remote.engine !== "codex" && remote.engine !== "gemini" ? usage.plan : null;
    if (ownPlan)
      return {
        head: `Context & ${ownPlan.name} plan`,
        stale: null,
        ctx: ctxLine.used !== null ? { used: ctxLine.used, limit: ctxLimit, estimated: !!ctxLine.estimated, agents: 0 } : null,
        ...engineDials(ownPlan, now),
        stop: stopLine(rail?.limits),
        spend: null,
      };
    return {
      head: "Context & plan",
      stale: p ? staleTag(p, now) : null,
      ctx: ctxLine.used !== null ? { used: ctxLine.used, limit: ctxLimit, estimated: !!ctxLine.estimated, agents: 0 } : null,
      five: p ? dialWindow(p.five_hour, p.five_hour_resets_at, usage?.pace?.five_hour, now) : null,
      week: p ? dialWindow(p.seven_day, p.seven_day_resets_at, usage?.pace?.seven_day, now) : null,
      stop: stopLine(rail?.limits),
      spend: null,
    };
  });
  /** Item 1014: the rail, quietly, so the pill and the Model sheet say the same model from the first look. */
  async function readRail() {
    if (!client || !hasFeature(remote, "rail")) return;
    try {
      rail = await client.rail();
    } catch {
      // The pill keeps what it had; the sheet says why when opened.
    }
  }

  async function openRail() {
    sheet = "rail";
    if (!client) return;
    if (!hasFeature(remote, "rail")) {
      railProblem = missingSentence(remote.host, "This Mac's Nightloom is older than the phone page: update it to change the model from here.");
      return;
    }
    railProblem = null;
    try {
      rail = await client.rail();
    } catch (e) {
      railProblem = e instanceof Unreachable ? `${ActiveWord} is unreachable.` : String(e instanceof Error ? e.message : e);
    }
  }

  async function patchRail(patch: RailPatch): Promise<boolean> {
    if (!client) return false;
    try {
      rail = { ...(rail ?? {}), ...(await client.setRail(patch)) };
      railProblem = null;
      note(`Set on ${hostWord}`);
      return true;
    } catch (e) {
      // The sheet says it: the error bar is under the scrim.
      railProblem = e instanceof Unreachable ? `${ActiveWord} is unreachable.` : String(e instanceof Error ? e.message : e);
      return false;
    }
  }

  /** Item 1065e: a New chat pick shows at once (his "i click home and have to wait for like 2s") — the rail takes the
   *  pick before the host answers, and a refusal puts it back (the error says why, as for the sheet). */
  async function patchRailNow(patch: RailPatch): Promise<boolean> {
    const was = rail;
    const { limits: _limits, ...flat } = patch;
    rail = { ...(rail ?? {}), ...flat } as Rail;
    const ok = await patchRail(patch);
    if (!ok) rail = was;
    return ok;
  }

  async function openRunning() {
    drawer = false;
    sheet = "running";
    await refreshRunning();
  }

  /** Item 746: "repeat every …" read from the composer, for the Jobs
   *  sheet's form; null when the sheet was opened from the drawer. */
  let jobPrefill = $state<{ every: string; text: string; watch?: WatchPrefill } | null>(null);
  function openJobs(prefill: { every: string; text: string; watch?: WatchPrefill } | null = null) {
    drawer = false;
    jobPrefill = prefill;
    sheet = "jobs";
    sheetTall = true;
  }

  async function refreshRunning() {
    if (!client) return;
    if (!hasFeature(remote, "running")) {
      runningProblem = missingSentence(remote.host, "This Mac's Nightloom is older than the phone page: update it to see running tasks here.");
      return;
    }
    runningProblem = null;
    try {
      running = await client.running();
    } catch (e) {
      runningProblem = e instanceof Unreachable ? `${ActiveWord} is unreachable.` : String(e instanceof Error ? e.message : e);
    }
  }

  async function refreshUsage() {
    if (!client || !hasFeature(remote, "usage")) return;
    try {
      usage = await client.usage();
    } catch {
      // The line stays as it was; the drawer's link line says the rest.
    }
  }

  // ---- wave 2C: notes, asides, council, new project ---------------------------------
  async function openNotes(start: { scope: NoteScope; name: string } | null = null, project: string | null = null, resume: NotesPlace | null = null) {
    drawer = false;
    notesResume = resume;
    // Notes opened in the first moment after a load: the projects are read
    // first, so the sheet names the project on screen, not the host's open
    // one (300 review 4). An older host without them stays as it was.
    if (project === null && projects.length === 0) await refreshProjects();
    notesStart = start;
    notesPid =
      project ??
      notesProject(
        { chatId, chatPid, newProject, activePid, hasProjects: projects.length > 0 },
        hasFeature(remote, "notes_project"),
      );
    sheetTall = false;
    sheet = "notes";
  }

  // ---- item 805: his feedback to the agent ----
  function openFeedback() {
    drawer = false;
    sheetTall = false;
    sheet = "feedback";
  }

  /** Item 1050 (his bug, 11:39 PM Nov 30): the notifications switch has its own drawer row and sheet; it stays in the
   *  settings sheet too. */
  /** Item 1065 (Notifications 2): push lives in the bell's drop — in Jarvis every door (the drawer's Notifications, a
   *  push deep link) opens Home's drop on its push card; Classic keeps its own push sheet. */
  let bellPush = $state(0);
  function openPush() {
    if (fil && paired.length > 0) {
      openHome("home");
      bellPush++;
      return;
    }
    ({ drawer, sheetTall, sheet } = pushOpened());
  }

  // ---- wave 3 B1: the Nightshift sheet, the Mac's dream and capture passes ----
  function openNightshift() {
    drawer = false;
    sheetTall = false;
    sheet = "nightshift";
  }

  async function startPass(kind: "dream" | "capture") {
    drawer = false;
    try {
      await client!.pass(kind);
      // Item 1013: held on screen with a clock until the Mac's `pass-event` ends it.
      passStatus = passStarted(kind, hostWord, Date.now());
    } catch (e) {
      note(String(e instanceof Error ? e.message : e));
    }
  }

  // Item 1013: the end's event can be lost (a dropped stream, the phone asleep): while a pass shows working,
  // Running is read every 15 s, and a pass it no longer lists ends the clock with a line that says so.
  $effect(() => {
    if (passStatus?.phase !== "working" || !client || !hasFeature(remote, "running")) return;
    const c = client;
    const t = setInterval(() => {
      void c
        .running()
        .then((r) => (passStatus = passRunningRead(passStatus, { dream: !!r.dream, capture: !!r.capture }, Date.now())))
        .catch(() => {
          // Unreachable: the offline bar says it; the clock keeps running.
        });
    }, 15_000);
    return () => clearInterval(t);
  });

  async function openAside() {
    if (!chatId) return;
    asideProblem = null;
    asidePast = null;
    asideList = null;
    sheet = "aside";
    await readAsidePast(chatId);
  }

  /** The sheet's Earlier asides for `chat`; item 1228: and an aside still answering there (asked on the Mac before
   *  this page was told) becomes the sheet's live one. */
  async function readAsidePast(chat: string) {
    if (!chatClient || !hasFeature(remote, "aside")) return;
    try {
      const list = await chatClient.asides(chat);
      const cur = asides[chat];
      if (!cur || cur.state !== "asking") {
        const live = askingFromList(chat, list);
        if (live && live.seq !== cur?.seq) asides = { ...asides, [chat]: live };
        // Full review should-fix 2: an answer the usage limit stopped comes back as the card with its limit card (a
        // reload, or an aside the page never saw end); one this page has keeps its own, taking the Mac's set time.
        const stopped = live ? null : limitedFromList(chat, list);
        if (stopped && (!cur || stopped.seq > cur.seq)) asides = { ...asides, [chat]: stopped };
        else if (stopped && cur && stopped.seq === cur.seq)
          asides = { ...asides, [chat]: { ...cur, limit: stopped.limit, ...(stopped.limit?.resume_at != null ? { limitSet: null } : {}) } };
      }
      if (chatId === chat) {
        asidePast = pastAsides(list, asides[chat]?.seq ?? null);
        asideList = list;
      }
    } catch {
      // A host without the list: the sheet leaves "Earlier asides" out.
    }
  }

  /** Ask an aside on the chat on screen; true when the Mac took it. */
  async function askAside(text: string, addUpdates = false): Promise<boolean> {
    if (!chatClient || !chatId) return false;
    if (link !== "online") {
      asideProblem = `${HostWord} is unreachable — your question stays here.`;
      return false;
    }
    const chat = chatId;
    asideProblem = null;
    try {
      const started = await chatClient.aside(chat, text, sendProject, null, addUpdates);
      if (started.seq === null) {
        asideProblem = `${HostWord} took the question but did not say which answer is its — look on ${hostWord}.`;
        return true;
      }
      // Item 1228: the Mac's start can come before the 202 — then it is this one, asked here.
      const told = asides[chat];
      let a: Aside =
        told && told.seq === started.seq
          ? { ...told, question: text, mac: false }
          : { chat, seq: started.seq, thread: started.thread, question: text, answer: "", state: "asking" };
      // What streamed before the 202 arrived.
      for (const e of asideEarly) a = foldAside(a, e.ev);
      asideEarly = asideEarly.filter((e) => e.ev.seq !== started.seq);
      asides = { ...asides, [chat]: a };
      return true;
    } catch (e) {
      asideProblem = e instanceof Unreachable ? `${HostWord} is unreachable — your question stays here.` : String(e instanceof Error ? e.message : e);
      return false;
    }
  }

  /** Item 1297c: the aside limit card's Continue is pressed here (per chat) — waiting on the Mac's answer. */
  let asideContinuing = $state(false);
  /**
   * Item 1297c: the phone aside's limit card's Continue — the Mac's own (item 1290): the pause's continue message into
   * the thread's session, never his question again. Before the reset the Mac holds it for then (`seq: null`), and the
   * card says when, as the chat's limit card does.
   */
  async function continueAside() {
    const a = chatId ? asides[chatId] : null;
    if (!chatClient || !a || !a.limit || a.thread === null || a.state === "asking" || asideContinuing) return;
    if (link !== "online") {
      asideProblem = `${HostWord} is unreachable — press Continue again when it is back.`;
      return;
    }
    const chat = a.chat;
    asideProblem = null;
    asideContinuing = true;
    try {
      const started = await chatClient.continueAside(chat, a.thread, sendProject);
      if (started.seq === null) {
        const at = resetMs(a.limit.resets_at);
        const cur = asides[chat];
        if (cur && cur.seq === a.seq) asides = { ...asides, [chat]: { ...cur, limitSet: at === null ? null : at + RESUME_MARGIN_MS } };
        // The full review's nit 6: the Mac's own time for it (it may hold one already), from its rows.
        void readAsidePast(chat);
        return;
      }
      // The Mac's start can come before the 202 — then it is this one, continued here.
      const told = asides[chat];
      let b: Aside =
        told && told.seq === started.seq
          ? { ...told, mac: false }
          : { chat, seq: started.seq, thread: started.thread, question: asideContinueWords(a.limit), answer: "", state: "asking" };
      for (const e of asideEarly) b = foldAside(b, e.ev);
      asideEarly = asideEarly.filter((e) => e.ev.seq !== started.seq);
      asides = { ...asides, [chat]: b };
      void readAsidePast(chat);
    } catch (e) {
      asideProblem = e instanceof Unreachable ? `${HostWord} is unreachable — press Continue again when it is back.` : String(e instanceof Error ? e.message : e);
    } finally {
      asideContinuing = false;
    }
  }

  async function stopAside() {
    const a = chatId ? asides[chatId] : null;
    if (!chatClient || !a || a.state !== "asking") return;
    try {
      await chatClient.stopAside(a.chat, a.seq);
    } catch (e) {
      asideProblem = e instanceof ApiError && (e.status === 404 || e.status === 501) ? `Stop is not available on ${hostWord === "the Mac" ? "this Mac" : "Away"}.` : String(e instanceof Error ? e.message : e);
    }
  }

  async function openCouncil() {
    councilProblem = null;
    // The seats start from the Mac's rail when it has not been read yet
    // (read before the sheet opens: the sheet takes its seats once).
    if (!rail && client && hasFeature(remote, "rail")) {
      try {
        rail = await client.rail();
      } catch {
        // The sheet starts from his last seats, or two defaults.
      }
    }
    sheet = "council";
  }

  /** Send the composer's text as a council turn. It is never held: a
   *  council cannot wait in the phone's queue, so the text stays in the
   *  box until the Mac can take it. */
  async function sendCouncil(council: CouncilSend): Promise<boolean> {
    const text = draft.trim();
    if (!chatClient || !chatId || !text) return false;
    const project = sendProject;
    councilProblem = null;
    const attempt = nonceFor(lastTry, `council:${chatId}\n${text}`);
    lastTry = attempt;
    // Item 1352 issue 20: where he was when he tapped Send.
    const shows = sendLands();
    try {
      const sentTo = chatId;
      const { status, chat: into } = await chatClient.send(sentTo, text, { project, council, nonce: attempt.nonce });
      lastTry = null;
      followCopy(sentTo, into);
      if (status !== "queued") turnChat = chatId;
      setDraft("");
      sheet = null;
      remote = { ...remote, busy: true };
      if (project) void refreshProjects();
      if (status === "queued") {
        note("The Mac is mid-turn — the council goes when it ends");
        return true;
      }
      const lands = shows;
      live = emptyTurn();
      events = [...events, { event: "user_message", text, at: new Date().toISOString() }];
      if (lands) pinToEnd(true);
      note(`Asked ${council.seats.length} seats`);
      return true;
    } catch (e) {
      councilProblem = e instanceof Unreachable ? `${HostWord} is unreachable — your message stays in the box.` : String(e instanceof Error ? e.message : e);
      return false;
    }
  }

  function openNewProject() {
    drawer = false;
    projProblem = null;
    sheet = "newproject";
  }

  async function createProject() {
    const name = projName.trim();
    if (!client || !name) return;
    projBusy = true;
    projProblem = null;
    try {
      const row = await client.newProject(name, projInstructions.trim() || null);
      // Made on the Mac: only now do the drafts go.
      projName = "";
      projInstructions = "";
      saveDraft("newproject:name", "");
      saveDraft("newproject:instructions", "");
      await refreshProjects();
      note(`“${row.name}” created on ${hostWord}`);
      startNew(row.id);
    } catch (e) {
      projProblem = e instanceof Unreachable ? `${ActiveWord} is unreachable — what you typed stays here.` : String(e instanceof Error ? e.message : e);
    } finally {
      projBusy = false;
    }
  }

  // ---- wave 2C: search everywhere ----------------------------------------------------
  /** As he types (after a pause): the Mac's search over chats and notes. A
   *  host without `/api/search` keeps the title filter. */
  function searchTyped() {
    if (searchTimer !== null) clearTimeout(searchTimer);
    if (!hasFeature(remote, "search")) return;
    const q = search.trim();
    if (q.length < 2) {
      searchAbort?.abort();
      lanes = emptyLanes();
      return;
    }
    searchTimer = window.setTimeout(() => void runSearch(), 300);
  }

  async function runSearch() {
    const q = search.trim();
    if (!client || q.length < 2) return;
    searchAbort?.abort();
    const ctl = new AbortController();
    searchAbort = ctl;
    const api = client;
    // Item 1065 (Search 2): the three tiles scan at once; each lands on its own.
    lanes = { this: { ...lanes.this, busy: true, problem: null }, all: { ...lanes.all, busy: true, problem: null }, notes: { ...lanes.notes, busy: true, problem: null } };
    await Promise.all(
      LANES.map(async ({ scope }) => {
        try {
          // Item 1353: asked in parts — each part's hits show as they come ("so far"), until the last (no `next`).
          // A host that does not know parts answers whole, without `next`.
          let from = 0;
          let got: SearchResult | null = null;
          for (;;) {
            const r = await api.search(q, scope, ctl.signal, from);
            if (searchAbort !== ctl) return;
            got = got ? joinParts(got, r) : r;
            const next = typeof r.next === "number" && r.next > from ? r.next : null;
            lanes = { ...lanes, [scope]: { result: got, busy: next !== null, problem: null, partial: next !== null } };
            if (next === null) break;
            from = next;
          }
        } catch (e) {
          if (searchAbort === ctl && !ctl.signal.aborted)
            lanes = { ...lanes, [scope]: { result: laneDone(lanes[scope]), busy: false, problem: e instanceof Unreachable ? `${ActiveWord} is unreachable.` : String(e instanceof Error ? e.message : e) } };
        }
      }),
    );
    if (searchAbort === ctl && LANES.some(({ scope }) => lanes[scope].result)) {
      recentSearches = pushRecentSearch(recentSearches, q);
      saveRecentSearches(recentSearches);
    }
  }

  /** A tile tapped: its lane is already searched — the list switches at once (its hits drop out of the tile). */
  function setSearchScope(s: SearchScope) {
    searchScope = s;
    if (!lanes[s].result && !lanes[s].busy) void runSearch();
  }

  function clearSearch() {
    search = "";
    searchTyped();
  }

  const searchOn = $derived(hasFeature(remote, "search") && search.trim().length >= 2);
  /** Item 1004: where `this` / `notes` search — the Mac's open project. */
  const searchWhere = $derived(scopeWhere(searchScope, remote.project ?? null));

  // ---- wave 2C: gestures (pass 1's leftovers) -----------------------------------------
  /**
   * Pull-to-refresh on a scroller: a drag down that starts at its top shows
   * the pull, and letting go past `PULL_AT` runs `fn`. Touch events, not
   * pointer events: the phone's own overscroll would cancel a pointer.
   */
  function pull(node: HTMLElement, opts: { where: "chat" | "drawer"; fn: () => Promise<void> }) {
    let o = opts;
    let y0: number | null = null;
    const y = (e: TouchEvent) => e.touches?.[0]?.clientY ?? 0;
    const start = (e: TouchEvent) => {
      y0 = node.scrollTop <= 0 && !refreshing && (e.touches?.length ?? 1) === 1 ? y(e) : null;
    };
    const move = (e: TouchEvent) => {
      if (y0 === null) return;
      if (node.scrollTop > 0) {
        y0 = null;
        pullBy = 0;
        return;
      }
      pullWhere = o.where;
      pullBy = damp(y(e) - y0);
    };
    const end = async () => {
      // A pull that ended any way at all leaves nothing drawn (300 A6: a
      // "Pull to refresh" pill stayed under the bar).
      if (y0 === null) {
        if (pullWhere === o.where) pullBy = 0;
        return;
      }
      y0 = null;
      const go = pullBy >= PULL_AT;
      pullBy = 0;
      if (!go) return;
      pullWhere = o.where;
      refreshing = true;
      try {
        await o.fn();
      } finally {
        refreshing = false;
      }
    };
    node.addEventListener("touchstart", start, { passive: true });
    node.addEventListener("touchmove", move, { passive: true });
    node.addEventListener("touchend", end);
    node.addEventListener("touchcancel", end);
    return {
      update(next: typeof opts) {
        o = next;
      },
      destroy() {
        node.removeEventListener("touchstart", start);
        node.removeEventListener("touchmove", move);
        node.removeEventListener("touchend", end);
        node.removeEventListener("touchcancel", end);
      },
    };
  }

  async function pullChat() {
    await everything();
    note("Up to date");
  }

  async function pullDrawer() {
    await Promise.all([refreshProjects(), refreshUsage()]);
    await refreshChats();
    for (const p of projects) if (!p.active && expanded[p.id]) await loadProject(p.id);
  }

  type DragOpts = {
    axis: "x" | "y";
    onmove: (d: number, x0: number, dx: number, dy: number) => void;
    /** `v`: the finger's speed along `axis` as it let go, px/ms (item 300). */
    onend: (d: number, ms: number, x0: number, dx: number, dy: number, v?: number) => void;
    /** Item 1065e: hold the pointer from the first touch (a layer with nothing to click inside, as the scrim). */
    capture?: boolean;
  };

  /**
   * A horizontal or downward drag that follows the finger: `onmove` gets
   * the distance, `onend` the distance and the time, and a click that ends
   * a drag is swallowed so the row under the finger does not open.
   */
  function drag(node: HTMLElement, opts: DragOpts) {
    let o = opts;
    let x0 = 0;
    let y0 = 0;
    let t0 = 0;
    let id: number | null = null;
    let moved = false;
    let trail: { t: number; x: number }[] = [];
    const down = (e: PointerEvent) => {
      if (e.pointerType === "mouse" && e.button !== 0) return;
      id = e.pointerId;
      x0 = e.clientX;
      y0 = e.clientY;
      t0 = performance.now();
      moved = false;
      trail = [{ t: t0, x: o.axis === "x" ? x0 : y0 }];
      if (o.capture) {
        try {
          node.setPointerCapture?.(e.pointerId);
        } catch {
          // A pointer already gone: nothing to hold.
        }
      }
    };
    const move = (e: PointerEvent) => {
      if (id !== e.pointerId) return;
      const dx = e.clientX - x0;
      const dy = e.clientY - y0;
      if (!moved && Math.hypot(dx, dy) > 8) {
        moved = true;
        // Item 1065e: once it is a drag, the rest of it is this node's even where the finger crosses another layer
        // (a swipe on the scrim runs over the drawer above it). A touch is captured this way already; a mouse is not.
        try {
          node.setPointerCapture?.(e.pointerId);
        } catch {
          // A pointer already gone: nothing to hold.
        }
      }
      trail.push({ t: performance.now(), x: o.axis === "x" ? e.clientX : e.clientY });
      if (trail.length > 12) trail.shift();
      if (moved) o.onmove(o.axis === "x" ? dx : dy, x0, dx, dy);
    };
    const up = (e: PointerEvent) => {
      if (id !== e.pointerId) return;
      id = null;
      const dx = e.clientX - x0;
      const dy = e.clientY - y0;
      trail.push({ t: performance.now(), x: o.axis === "x" ? e.clientX : e.clientY });
      o.onend(moved ? (o.axis === "x" ? dx : dy) : 0, performance.now() - t0, x0, moved ? dx : 0, moved ? dy : 0, moved ? fingerSpeed(trail) : 0);
    };
    const cancel = () => {
      if (id === null) return;
      id = null;
      o.onend(0, 0, x0, 0, 0);
    };
    const click = (e: MouseEvent) => {
      if (moved) {
        e.preventDefault();
        e.stopPropagation();
        moved = false;
      }
    };
    node.addEventListener("pointerdown", down);
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", up);
    node.addEventListener("pointercancel", cancel);
    node.addEventListener("click", click, true);
    return {
      update(next: DragOpts) {
        o = next;
      },
      destroy() {
        node.removeEventListener("pointerdown", down);
        node.removeEventListener("pointermove", move);
        node.removeEventListener("pointerup", up);
        node.removeEventListener("pointercancel", cancel);
        node.removeEventListener("click", click, true);
      },
    };
  }

  /** Item 300 (A8): the drawer's edge follows the finger 1:1 from its first
   *  point, both ways, and on letting go settles open or closed by where it
   *  is and how fast the finger was going (the Claude app's sidebar). */
  let edgeAxis: "x" | "y" | null = null;
  /** The left edge: a swipe right pulls the drawer out with the finger. */
  const edgeDrag: DragOpts = {
    axis: "x",
    onmove: (_d, _x0, dx, dy) => {
      if (drawer) return;
      if (edgeAxis === null) {
        edgeAxis = dragAxis(dx, dy);
        if (edgeAxis === "x") void loadDrawer();
      }
      if (edgeAxis === "x") dragX = drawerX(dx, drawerW, false);
    },
    onend: (_d, _ms, _x0, _dx, _dy, v = 0) => {
      const was = edgeAxis;
      edgeAxis = null;
      const x = dragX;
      dragX = null;
      if (was === "x" && x !== null && settleOpen(x, drawerW, v)) drawer = true;
    },
  };
  let navAxis: "x" | "y" | null = null;
  /** The drawer follows a swipe left and settles the same way. */
  const drawerDrag: DragOpts = {
    axis: "x",
    onmove: (_d, _x0, dx, dy) => {
      if (!drawer) return;
      if (navAxis === null) navAxis = dragAxis(dx, dy);
      if (navAxis === "x") dragX = drawerX(dx, drawerW, true);
    },
    onend: (_d, _ms, _x0, _dx, _dy, v = 0) => {
      const was = navAxis;
      navAxis = null;
      const x = dragX;
      dragX = null;
      if (was === "x" && x !== null && !settleOpen(x, drawerW, v)) drawer = false;
    },
  };
  /** The sheet follows its grabber down and goes past the mark or on a
   *  flick. Everything typed in a sheet is kept as a draft, so a dismissal
   *  loses nothing (practices §7). */
  const sheetDrag: DragOpts = {
    axis: "y",
    onmove: (d) => (sheetDy = Math.max(0, d)),
    onend: (d, ms) => {
      // Item 1065: a swipe that dismisses leaves the sheet where the finger let go and it slides on down from there
      // (it jumped back to the top first, then fell); a short one springs back (`.sheet`'s transform transition).
      if (dismissVerdict(d, ms)) {
        closeSheet();
        setTimeout(() => (sheetDy = 0), motion(320));
      } else sheetDy = 0;
    },
  };

  function closeSheet() {
    // Item 1297c: an aside's Changes goes back to its aside (every view keeps its place), not to the chat.
    if (sheet === "changes" && changesKey?.startsWith("aside") && chatId) {
      void backToAside();
      return;
    }
    sheet = null;
    menuOn = null;
    sheetTall = false;
  }

  /** Item 1014 (740 audit: "Escape does not close the sheet"): the top layer goes — the project page back to
   *  Projects, Projects itself, a sheet, the drawer — the same as its Done, ‹ or a tap on the scrim. */
  function escapeKey(e: KeyboardEvent) {
    if (e.key !== "Escape" || e.defaultPrevented || e.isComposing) return;
    const layer = escapeLayer({ projectsPage: projectsView ? projectsView.page !== null : null, sheet: sheet !== null, drawer });
    if (!layer) return;
    e.preventDefault();
    if (layer === "project-page") projectsView = { page: null };
    else if (layer === "projects") projectsView = null;
    else if (layer === "sheet") closeSheet();
    else drawer = false;
  }

  // ---- wave 1C: photos --------------------------------------------------------------
  /** A photo from the camera or Photos, scaled to `PHOTO_EDGE` and
   *  re-encoded as JPEG (which also turns an iPhone's HEIC into something
   *  every engine reads). */
  function scalePhoto(file: File): Promise<ImageInput> {
    return new Promise((resolve, reject) => {
      const url = URL.createObjectURL(file);
      const img = new Image();
      img.onload = () => {
        const { w, h } = fitSize(img.naturalWidth, img.naturalHeight);
        const c = document.createElement("canvas");
        c.width = w;
        c.height = h;
        const g = c.getContext("2d");
        URL.revokeObjectURL(url);
        if (!g || w === 0) return reject(new Error("no canvas"));
        g.drawImage(img, 0, 0, w, h);
        const out = imageFromDataUrl(c.toDataURL("image/jpeg", 0.85));
        if (out) resolve(out);
        else reject(new Error("not an image"));
      };
      img.onerror = () => {
        URL.revokeObjectURL(url);
        reject(new Error("unreadable"));
      };
      img.src = url;
    });
  }

  /** A file that is not a photo (item 277): a PDF as it is, an office
   *  file as it is (the server reads its text — no converter there), a
   *  text file as text. Anything else is not something the phone can
   *  send; the Mac's composer can, on the Claude Code engine. */
  async function addFile(f: File): Promise<boolean> {
    const route = routeOf(f.name, f.type);
    const bytes = new Uint8Array(await f.arrayBuffer());
    // The send body's limit is 32 MB, and base64 is 4/3 of the file.
    if (bytes.length > 20 * 1024 * 1024) {
      note(`${f.name} is too big to send from the phone (20 MB)`);
      return true;
    }
    let bin = "";
    const b64 = (b: Uint8Array) => {
      bin = "";
      for (let i = 0; i < b.length; i += 0x8000) bin += String.fromCharCode(...b.subarray(i, i + 0x8000));
      return btoa(bin);
    };
    let doc: DocumentInput | null = null;
    if (route === "pdf") doc = { media_type: "application/pdf", name: f.name, data: b64(bytes) };
    else if (route === "office") doc = { media_type: f.type || "application/octet-stream", name: f.name, data: b64(bytes) };
    else if (route === "text" || route === "maybe-text") {
      if (!looksLikeText(bytes) || bytes.length > MAX_TEXT_BYTES) {
        note(`${f.name}: the phone sends photos, PDFs, office files and text — this one needs ${hostWord}`);
        return true;
      }
      const text = extOf(f.name) === "ipynb" ? notebookText(new TextDecoder().decode(bytes)) : null;
      doc = { media_type: "text/plain", name: f.name, data: b64(text === null ? bytes : new TextEncoder().encode(text)) };
    } else return false;
    photoSeq += 1;
    photos = [...photos, { id: photoSeq, doc, url: "" }];
    return true;
  }

  async function addPhotos(files: FileList | null) {
    for (const f of Array.from(files ?? [])) {
      try {
        if (canFile && routeOf(f.name, f.type) !== "image" && !f.type.startsWith("image/") && (await addFile(f))) continue;
        const image = await scalePhoto(f);
        photoSeq += 1;
        photos = [...photos, { id: photoSeq, image, url: `data:${image.media_type};base64,${image.data}` }];
      } catch {
        note("That photo could not be read");
      }
    }
    if (picker) picker.value = "";
  }

  function chooseProject(pid: string) {
    const was = draft;
    newProject = pid === activePid ? null : pid;
    sheet = null;
    // The text typed before the switch travels with him to the new project.
    draft = loadDraft(draftKey(null, newProject)) || was;
    typed();
    // A reload keeps the project he chose (300 A21/B3); the same screen,
    // so it replaces the history entry rather than adding one for Back.
    place(true);
  }

  // ---- the cards --------------------------------------------------------------
  let notes = $state<Record<string, string>>(loadCardDrafts().notes);
  // Item 766: the secret card's value is the card's own (`SecretAsk`); kept
  // on the chat's host, then a bare Allow.
  async function useSecret(req: ApprovalRequest, name: string, value: string, keepAt: string | null = null): Promise<string | null> {
    const via = sameHost ? client : chatClient;
    if (!value || !via) return "Not connected to the computer running this chat.";
    try {
      await via.storeSecret(req.chat ?? chatId ?? "", name, value, keepAt);
    } catch (e) {
      return `Not kept: ${String(e).replace(/^Error:\s*/, "")}`;
    }
    await answer(req, "allow");
    return null;
  }
  // Item 766 part 2 + 1217: Bitwarden stored it on the host; the kept copy, when ticked, then a bare Allow.
  async function storedSecret(req: ApprovalRequest, keepAt: string | null): Promise<string | null> {
    if (keepAt) {
      const via = sameHost ? client : chatClient;
      if (!via) return "Not connected to the computer running this chat.";
      try {
        await via.keepSecret(req.chat ?? chatId ?? "", secretView(req.input).name, keepAt);
      } catch (e) {
        return `Stored, but not kept at ${keepAt}: ${String(e).replace(/^Error:\s*/, "")} — untick it to go on without.`;
      }
    }
    await answer(req, "allow");
    return null;
  }
  // Item 766 part 2: "From Bitwarden" on the chat's host. The phone cannot
  // hand over a session: a locked vault is unlocked on the Mac's card.
  function bitwardenFor(req: ApprovalRequest): BwApi | null {
    const via = sameHost ? client : chatClient;
    if (!via) return null;
    const name = secretView(req.input).name;
    return {
      ready: () => via.bitwardenReady(),
      search: (q) => via.bitwardenSearch(q),
      store: (itemId, field, alwaysFor) => via.bitwardenStore(req.chat ?? chatId ?? "", name, itemId, field, alwaysFor),
    };
  }
  // Item 1354: the cards' typed words and picks come back after a reload or relaunch (`cardDrafts.ts`).
  const keptCards = loadCardDrafts();
  let picks = $state<Record<string, Record<number, string[]>>>(keptCards.picks);
  let others = $state<Record<string, Record<number, string>>>(keptCards.others);
  // Item 712: his comment on each option, by call, question, label.
  let optNotes = $state<Record<string, Record<number, Record<string, string>>>>(keptCards.optNotes);
  $effect(() => {
    // Read deeply (bind:value writes into `notes` in place), then written as he types.
    const d = $state.snapshot({ notes, others, optNotes, picks });
    saveCardDrafts(d);
  });
  /** Item 1354: an answer that went drops its card's kept words. */
  function forgetCard(id: string): void {
    if (id in notes) delete notes[id];
    if (id in others) others = Object.fromEntries(Object.entries(others).filter(([k]) => k !== id));
    if (id in optNotes) optNotes = Object.fromEntries(Object.entries(optNotes).filter(([k]) => k !== id));
    if (id in picks) picks = Object.fromEntries(Object.entries(picks).filter(([k]) => k !== id));
  }
  let planThen = $state<Record<string, "ask" | "auto">>({});

  async function answer(
    req: ApprovalRequest,
    decision: "allow" | "always" | "deny" | "later",
    answerPayload?: unknown,
    then?: "ask" | "auto",
    fallback?: string,
  ) {
    // The chat's own host (132 g): an approval for Away's turn goes to Away.
    const via = sameHost ? client : chatClient;
    if (!via) return;
    const text = (notes[req.id] ?? "").trim();
    // The note rides as the deny reason; with an accepting button it is
    // the next message, as the desktop's card does it (`routeNote`).
    const reason = decision === "deny" ? text || fallback : undefined;
    // Item 1228: an aside's card goes at once (the Mac's `call: null` follows); a second tap sends nothing.
    if (req.aside !== undefined) {
      const nextCards = { ...asideCards };
      delete nextCards[req.aside];
      asideCards = nextCards;
    }
    if (sameHost) remote = { ...remote, pending: remote.pending.filter((p) => p.id !== req.id) };
    else if (otherState) otherState = { ...otherState, pending: otherState.pending.filter((p) => p.id !== req.id) };
    try {
      await via.approve({ id: req.id, name: req.name, decision, reason, answer: answerPayload, then });
      // Item 1354: answered — its kept words are done with (set aside asks again, so they stay).
      if (decision !== "later") forgetCard(req.id);
      // Item 743: set aside is remembered until the same call is answered.
      const chat = chatId ?? "";
      const key = asideKey(req.name, req.input);
      const rest = (setAside[chat] ?? []).filter((k) => k !== key);
      setAside = { ...setAside, [chat]: decision === "later" ? [...rest, key] : rest };
      if (decision === "later") note("Set aside — it asks again when the rest is done");
      if (decision !== "deny" && text) hold(text);
    } catch (e) {
      fail(e);
    }
  }

  function questions(req: ApprovalRequest): AskQuestion[] {
    const q = (req.input as { questions?: unknown } | null)?.questions;
    return Array.isArray(q) ? (q as AskQuestion[]) : [];
  }

  function toggle(id: string, i: number, label: string, multi: boolean) {
    const mine = picks[id] ?? {};
    const cur = mine[i] ?? [];
    mine[i] = multi ? (cur.includes(label) ? cur.filter((l) => l !== label) : [...cur, label]) : [label];
    picks = { ...picks, [id]: mine };
  }

  function answered(req: ApprovalRequest): boolean {
    const qs = questions(req);
    return qs.length > 0 && qs.every((_, i) => (picks[req.id]?.[i]?.length ?? 0) > 0 || (others[req.id]?.[i] ?? "").trim() !== "");
  }

  function planOf(req: ApprovalRequest): string | null {
    const p = (req.input as { plan?: unknown } | null)?.plan;
    return typeof p === "string" ? p : null;
  }

  function fields(input: unknown): { key: string; value: string }[] {
    if (input === null || typeof input !== "object") return [];
    return Object.entries(input as Record<string, unknown>).map(([key, v]) => ({
      key,
      value: typeof v === "string" ? v : JSON.stringify(v, null, 1),
    }));
  }

  const matches = (c: ChatRow) => !search.trim() || c.label.toLowerCase().includes(search.trim().toLowerCase());
  const motion = (ms: number) => (reducedMotion() ? 0 : ms);
  /** Item 1065: the New chat page grows out of the round New chat button (bottom right) on a spring, as the Home
   *  above it fades back; the lift ends with the same small overshoot as the question card's lock-on. */
  /** Item 1065: a full-screen page (Projects, a project, Context) pushes in from the right and slides back out. */
  function pagePush(_node: Element, { out = false }: { out?: boolean } = {}) {
    return {
      duration: motion(out ? 240 : 360),
      easing: out ? (t: number) => t * t : (t: number) => 1 - Math.pow(1 - t, 3) + Math.sin(t * Math.PI) * 0.04,
      css: (t: number) => `transform: translate3d(${((1 - t) * 100).toFixed(2)}%, 0, 0); opacity: ${Math.min(1, 0.4 + t)};`,
    };
  }
  function riseFromFab(_node: Element, { duration = 380 }: { duration?: number } = {}) {
    return {
      duration,
      easing: (t: number) => 1 - Math.pow(1 - t, 3) + Math.sin(t * Math.PI) * 0.06,
      css: (t: number) => `opacity: ${Math.min(1, t * 1.6)}; transform: translate3d(0, ${(1 - t) * 44}px, 0) scale(${0.93 + 0.07 * t}); transform-origin: 88% 100%;`,
    };
  }
  /** Reduced motion, read once: no rise on arriving rows either. */
  const still = reducedMotion();
  const toolCount = (tools: ToolRow[]): number => tools.reduce((n, t) => n + 1 + toolCount(t.children), 0);
</script>

<!-- Item 1014: Escape (a hardware keyboard, an iPad) closes the top layer, as a tap outside it does. -->
<svelte:window onkeydown={escapeKey} />

<!-- Item 993f: an event, email or doc name in any reply opens its card as a bottom sheet; its actions run on the Mac. -->
<PhoneRefCards mac={() => clients.mac ?? null} offline={refOffline} />

{#snippet chapterLines(list: readonly ShownChapter[])}
  <!-- Item 842: a chapter's divider (the Mac's ChapterRule, without its Rename and Remove: those are the Mac's). -->
  {#each list as c (c.key)}
    <div class="chapter-line" data-chapter={c.key} role="separator" aria-label={`Chapter: ${c.shown}`}>
      <span class="cl-rule"></span>
      <span class="cl-label"><span class="cl-kind">{KIND_WORD[c.kind] ?? "Chapter"}</span>{c.shown}</span>
      <span class="cl-rule"></span>
    </div>
    {#if c.key === fhLiveKey && fhParts.length > 0 && fhLive}
      {@const v = viewOf(chatId)}
      <!-- Item 1173 (blocker 2476): no rail on the phone, so the switch sits on the live compaction's line; in Model's
           view the Summary stands under it and nothing before it is drawn. -->
      <div class="fh-switch"><ContextViewSwitch view={v} wholeLabel={`Whole chat · ~${kTokens(wholeOf(fhParts))}`} tipM="" tipW="" onpick={pickView} /></div>
      {#if v === "model"}<div class="fh-sum"><CompactSummary brief={fhLive.brief} at={fhLive.at} chat={chatId} phone /></div>{/if}
    {/if}
  {/each}
{/snippet}

{#snippet icon(name: "menu" | "new" | "more" | "up" | "stop" | "chev" | "x" | "search" | "check" | "mac" | "pencil" | "sliders" | "plus" | "trash" | "play" | "swap" | "pulse" | "note" | "aside" | "council" | "folder" | "compact" | "flag" | "moon")}
  <svg class="ico" viewBox="0 0 24 24" aria-hidden="true">
    {#if name === "menu"}<path d="M4 7h16M4 12h16M4 17h10" />
    {:else if name === "new"}<path d="M12 20h8M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z" />
    {:else if name === "more"}<circle cx="5" cy="12" r="1.3" /><circle cx="12" cy="12" r="1.3" /><circle cx="19" cy="12" r="1.3" />
    {:else if name === "up"}<path d="M12 19V5M5 12l7-7 7 7" />
    {:else if name === "stop"}<rect x="7" y="7" width="10" height="10" rx="2" />
    {:else if name === "chev"}<path d="m9 6 6 6-6 6" />
    {:else if name === "x"}<path d="M6 6l12 12M18 6 6 18" />
    {:else if name === "search"}<circle cx="11" cy="11" r="6" /><path d="m20 20-4.3-4.3" />
    {:else if name === "check"}<path d="m5 12 5 5 9-10" />
    {:else if name === "mac"}<rect x="3" y="4" width="18" height="12" rx="2" /><path d="M8 20h8M12 16v4" />
    {:else if name === "pencil"}<path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z" />
    {:else if name === "sliders"}<path d="M4 7h10M18 7h2M4 17h4M12 17h8" /><circle cx="16" cy="7" r="2" /><circle cx="10" cy="17" r="2" />
    {:else if name === "plus"}<path d="M12 5v14M5 12h14" />
    {:else if name === "trash"}<path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3" />
    {:else if name === "play"}<path d="M7 5v14l11-7Z" />
    {:else if name === "swap"}<path d="M7 7h12l-3-3M17 17H5l3 3" />
    {:else if name === "pulse"}<path d="M3 12h4l2-6 4 12 2-6h6" />
    {:else if name === "note"}<path d="M6 3h9l4 4v14H6Z" /><path d="M14 3v5h5M9 13h7M9 17h5" />
    {:else if name === "aside"}<path d="M4 5h16v10H9l-5 4Z" /><path d="M8 9h8" />
    {:else if name === "council"}<circle cx="7" cy="9" r="2.5" /><circle cx="17" cy="9" r="2.5" /><circle cx="12" cy="6" r="2.5" /><path d="M3 19c0-3 2-5 4-5M21 19c0-3-2-5-4-5M8 19c0-3 2-5 4-5s4 2 4 5" />
    {:else if name === "folder"}<path d="M3 6h6l2 2h10v11H3Z" /><path d="M12 11v5M9.5 13.5h5" />
    {:else if name === "compact"}<path d="M4 9h16M4 15h16M12 3v4l-2-2M12 7l2-2M12 21v-4l-2 2M12 17l2 2" />
    {:else if name === "flag"}<path d="M5 21V4M5 4h11l-2 4 2 4H5" />
    {:else if name === "moon"}<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5Z" />
    {/if}
  </svg>
{/snippet}

{#snippet toolRows(tools: ToolRow[], depth: number, row: Row | null = null)}
  {#each tools as t (t.id)}
    <div class="tool" class:removed={t.removed} style:padding-left="{depth * 14}px" use:press={() => row && t.index != null && openMenu(row, null, t)}>
      <span class="tool-dot" class:ok={t.ok === true} class:bad={t.ok === false} class:run={t.ok === null}></span>
      <span class="tool-name">{t.name}</span>
      <span class="tool-sum">{t.summary}</span>
      {#if t.steps}
        <!-- 300 A1: a subagent's steps fold under its Agent card. -->
        <button class="steps-toggle" onclick={(e) => (e.stopPropagation(), (openSteps = { ...openSteps, [t.id]: !openSteps[t.id] }))} aria-expanded={!!openSteps[t.id]}>
          {subagentCalls(t.steps)} {subagentCalls(t.steps) === 1 ? "step" : "steps"}{@render icon("chev")}
        </button>
      {/if}
    </div>
    {#if t.steps && openSteps[t.id]}
      <div class="steps" style:margin-left="{depth * 14 + 15}px">
        {#each t.steps.split("\n") as line, k (k)}
          {#if line.startsWith("▸ ")}<div class="step-call"><b>{line.slice(2).split(" ")[0]}</b> {line.slice(2).split(" ").slice(1).join(" ")}</div>
          {:else if line.startsWith("↳ ")}<div class="step-out">{line.slice(2)}</div>
          {:else if line.trim()}<div class="step-said">{line}</div>{/if}
        {/each}
      </div>
    {/if}
    {#if t.children.length > 0}{@render toolRows(t.children, depth + 1, row)}{/if}
  {/each}
{/snippet}

{#snippet gsheetCards(tools: ToolRow[])}
  <!-- Item 1308: a Google Sheet the reply wrote or read — the Mac's sheet card, Open in Google Sheets in a new tab. -->
  {@const sheets = gsheetsOf(tools)}
  {#if sheets.length > 0}
    <div class="sent-files">
      {#each sheets as g (g.id)}
        <SheetCard file={googleFile(g)} google={g} acts={{ open: () => void window.open(g.link, "_blank", "noopener"), copy }} editNote="Editing cells is on the Mac for now · this card is read-only here" />
      {/each}
    </div>
  {/if}
{/snippet}

{#snippet sentChips(files: SentFile[])}
  {#if files.length > 0}
    <div class="sent-files">
      {#each files as f (f.id)}
        {#if sheetKind(f.name) && client}
          {@const c = client}
          <SheetCard file={f} load={async () => (await c.sentFile(f)).arrayBuffer()} acts={{ open: () => void openSent(f), copy }} editNote="Editing cells is on the Mac for now · this card is read-only here" />
        {:else}
        <button class="sent-file" data-sent={f.id} disabled={fetching === f.id} onclick={() => void openSent(f)}>
          <span class="sent-ext">{sentExt(f.name)}</span>
          <span class="sent-text">
            <span class="sent-name">{f.name}</span>
            <span class="sent-sub">{fetching === f.id ? "fetching…" : f.caption ? `${f.caption} · ${sizeWord(f.size)}` : sizeWord(f.size)}</span>
          </span>
        </button>
        {/if}
      {/each}
    </div>
  {/if}
{/snippet}

{#snippet changesRow(changed: FileChange[], key: string)}
  {#if changed.length > 0}
    <!-- Item 742: what the reply changed, a file a page. Item 1297c: an aside's too (its key `aside:…`). -->
    <button class="changes-row" data-changes onclick={() => openChanges(key)}>
      <span class="changes-word">Changes</span>
      <span class="changes-sum">{changesLine(changed)}</span>
      <span class="spacer"></span>
      {@render icon("chev")}
    </button>
  {/if}
{/snippet}

{#snippet replyHead(model: string | null)}
  <!-- Item 572: the reply's header, Claude working in blue. Item 1297c: an aside's answering head too. -->
  <div class="reply-head"><span class="rh-ring" aria-hidden="true"></span><b>Claude</b>{#if model}<span class="rh-model">{model}</span>{/if}<span class="rh-sep">·</span><span class="rh-st">Replying</span></div>
{/snippet}

{#snippet budgetCardView(held: BudgetLedger)}
  <!-- Item 1297c: one card for the chat and its aside sheet (the Mac draws the chat's stop card in an aside's tab). -->
  {@const bc = budgetCard(held, now)}
  <section class="card" data-card="budget" in:fly={{ y: 16, duration: motion(260), easing: cubicOut }}>
    <div class="card-head">{bc.title}</div>
    {#if bc.detail}<p class="card-note">{bc.detail}</p>{/if}
    <p class="card-note">A call is waiting for your answer. Continue lets this chat run past the line while you are here; Wrap up has it finish and write its hand-off; Stop refuses the call.</p>
    {#if opMissing("budget", "This Mac's Nightloom is older than the phone page: answer on the Mac.")}
      <p class="card-note">{opMissing("budget", "This Mac's Nightloom is older than the phone page: answer on the Mac.")}</p>
    {/if}
    <div class="actions">
      <button class="btn" data-act="budget-stop" disabled={!opOk("budget") || budgetBusy} onclick={() => answerBudget("stop")}>Stop here</button>
      <button class="btn" data-act="budget-wrap" disabled={!opOk("budget") || budgetBusy} onclick={() => answerBudget("wrap")}>Wrap up</button>
      <button class="btn accent" data-act="budget-continue" disabled={!opOk("budget") || budgetBusy} onclick={() => answerBudget("continue")}>Continue anyway</button>
    </div>
  </section>
{/snippet}

{#snippet asideLimitCard()}
  <!-- Item 1297c: the chat's limit card (item 164) under an aside's answer the usage limit stopped, with the Mac
       aside card's Continue (item 1290): the pause's continue message into the thread, never his question again. -->
  {@const a = chatId ? asides[chatId] : null}
  {#if asideLimitL}
    <!-- Item 1294c: the Mac's L2 Lock-on card in the phone's aside sheet (Jarvis); its words unfold what Continue sends. -->
    <div class="limit-l2" data-card="aside-limit" in:fly={{ y: 16, duration: motion(260), easing: cubicOut }}><LimitCardView L={asideLimitL} where="aside" noCancel /></div>
  {:else if a?.limit && a.state !== "asking"}
    {@const lc = limitCard(a.limit, now)}
    {@const set = a.limitSet ?? resetMs(a.limit.resume_at) ?? undefined}
    {@const note = phoneLimitNote(set, lc.early, "Mac")}
    <section class="card" data-card="aside-limit" in:fly={{ y: 16, duration: motion(260), easing: cubicOut }}>
      <div class="card-head">{lc.label}</div>
      {#if note}<p class="card-note">{note}</p>{/if}
      {#if a.thread === null}<p class="card-note">This aside's thread is not known here: press Continue on the Mac.</p>{/if}
      <div class="actions end">
        <button class="btn accent" data-act="aside-continue" disabled={!!set || asideContinuing || a.thread === null || link !== "online"} onclick={continueAside}>
          {set ? `Set for ${clock12(set)}` : lc.button.replace(/^Resume/, "Continue")}
        </button>
      </div>
    </section>
  {/if}
{/snippet}

{#snippet asideBudget()}
  <!-- Item 1297c: the chat's 85% stop card in the aside sheet while a call waits at the line. -->
  {#if heldHere}{@render budgetCardView(heldHere)}{/if}
{/snippet}

{#snippet asideCard()}
  <!-- Item 1217 + 1228: the card the phone's aside waits on, in full — the chat's own card (asides mirror the chat); its
       answer goes to the aside alone (the Mac's `resolveAsideApproval`). -->
  {@const a = chatId ? asides[chatId] : null}
  {@const req = a ? asideCards[a.seq] : undefined}
  {#if asideBg}
    <!-- Item 1285: the aside's answer waiting on a background step — the same card, its Stop stops this exchange. -->
    <BackgroundWait w={asideBg} where="aside" compact onstop={() => void stopAside()} />
  {/if}
  {#if a && req}
    {@const sreq = { ...req, chat: req.chat ?? chatId ?? undefined }}
    {@const kind = cardKind(sreq)}
    <section class="card aside-card" class:gate={kind === "call" || kind === "playwright"} data-approval={sreq.id} data-aside-card={kind} tabindex="-1" use:keyPicks={{ pick: ".actions .btn:not(.quiet)" }} in:fly={{ y: 16, duration: motion(260), easing: cubicOut }}>
      {@render cardBody(sreq)}
    </section>
  {/if}
{/snippet}

{#snippet cardBody(req: ApprovalRequest)}
  <!-- Item 1228: one card, in the chat and in an aside (asides mirror the chat); `ex` drops what an aside's answer cannot carry. -->
  {@const kind = cardKind(req)}
  {@const ex = phoneCardExtras(req)}
  {#if kind === "question" && formGone[req.id]}
    <!-- Item 1056 (blocker 2407): the dismissed form's line (1032's phone look). -->
    <div class="form-folded" data-form-dismissed={req.id}>
      1 question dismissed · <button type="button" class="nl-ask-show" onclick={() => showForm(req.id)}>show</button>
    </div>
  {:else if kind === "question"}
    <button type="button" class="form-x" data-form-x aria-label="Dismiss this question without answering" onclick={() => dismissForm(req)}>×</button>
    <!-- 354: the desktop's question form — tabs on top, the questions inline, Next, the tab following
         the scroll, previews (AskQuestions). The note, Answer and Skip stay this card's own. -->
    <AskQuestions
      questions={questions(req)}
      idBase="r-{req.id}"
      picks={picks[req.id] ?? {}}
      others={others[req.id] ?? {}}
      ontoggle={(i, label, multi) => toggle(req.id, i, label, multi)}
      onother={(i, v) => (others = { ...others, [req.id]: { ...(others[req.id] ?? {}), [i]: v } })}
      notes={optNotes[req.id] ?? {}}
      onnote={(i, label, v) =>
        (optNotes = { ...optNotes, [req.id]: { ...(optNotes[req.id] ?? {}), [i]: { ...(optNotes[req.id]?.[i] ?? {}), [label]: v } } })}
      onenter={() => {
        // Item 974 (a hardware keyboard): Enter on the card answers once every question is.
        if (answered(req)) answer(req, "allow", questionAnswer(req.input, picks[req.id] ?? {}, others[req.id] ?? {}, optNotes[req.id] ?? {}));
      }}
    />
    {#if ex.note}<input type="text" placeholder="A note (goes as your next message)" bind:value={notes[req.id]} />{/if}
    <div class="actions">
      <button class="btn accent" disabled={!answered(req)} onclick={() => answer(req, "allow", questionAnswer(req.input, picks[req.id] ?? {}, others[req.id] ?? {}, optNotes[req.id] ?? {}))}>Answer</button>
      <button class="btn" onclick={() => answer(req, "deny", undefined, undefined, "the user skipped the question")}>Skip</button>
    </div>
  {:else if kind === "plan"}
    <div class="card-head">The plan</div>
    {#if planOf(req)}<div class="md plan">{@html renderMarkdown(planOf(req)!)}</div>{/if}
    {#if ex.note}<input type="text" placeholder="A note (why, or what to change)" bind:value={notes[req.id]} />{/if}
    {#if ex.planThen}
      <div class="seg" role="radiogroup" aria-label="After approval">
        <span>After approval</span>
        <button class:on={(planThen[req.id] ?? "ask") === "ask"} onclick={() => (planThen = { ...planThen, [req.id]: "ask" })}>Ask</button>
        <button class:on={planThen[req.id] === "auto"} onclick={() => (planThen = { ...planThen, [req.id]: "auto" })}>Auto</button>
      </div>
    {/if}
    <div class="actions">
      <button class="btn accent" onclick={() => answer(req, "allow", req.input, ex.planThen ? (planThen[req.id] ?? "ask") : undefined)}>Approve</button>
      <button class="btn" onclick={() => answer(req, "deny", undefined, undefined, KEEP_PLANNING)}>Keep planning</button>
    </div>
  {:else if kind === "secret"}
    <!-- 766: the chat asks for a secret; typed here, never in the chat. -->
    <SecretAsk
      input={req.input}
      onuse={(name, value, keepAt) => useSecret(req, name, value, keepAt)}
      ondecline={() => void answer(req, "deny", undefined, undefined, SECRET_DECLINED)}
      bw={bitwardenFor(req)}
      onstored={(keepAt) => storedSecret(req, keepAt)}
    />
  {:else if kind === "drive"}
    <!-- 872 step 5: Home asks him to take the page — only the Mac's card can; here he is told, and may set it aside. -->
    <div class="card-head" data-card-kind="drive">{DRIVE_HEAD}</div>
    <div class="args">
      <div class="arg"><span class="key">what to do there</span><pre>{driveWhy(req.input) ?? DRIVE_NO_WHY}</pre></div>
    </div>
    <p class="card-note" data-drive-phone>{DRIVE_PHONE}</p>
    {#if req.back || (setAside[chatId ?? ""] ?? []).includes(asideKey(req.name, req.input))}
      <p class="card-note" data-aside-back>Back again — this was set aside earlier. It waits for you now.</p>
    {/if}
    <div class="actions">
      {#if ex.later && hasFeature(chatState ?? remote, "later")}
        <button class="btn accent" data-act="later" onclick={() => answer(req, "later")}>Later</button>
      {/if}
      <button class="btn" data-act="drive-decline" onclick={() => answer(req, "deny", undefined, undefined, DRIVE_DECLINED)}>Decline</button>
    </div>
  {:else if kind === "stuck"}
    <!-- 784: a run nobody watched repeated itself and was paused; the Mac's card. -->
    {@const sv = stuckView(req.input, req.reason)}
    <div class="card-head">{sv.sentence}</div>
    <p class="card-note">
      {#if sv.job}The job <b>{sv.job}</b> ran with nobody watching, so it stopped here. Nothing is being spent.{:else}This chat ran with nobody
        watching, so it stopped here. Nothing is being spent.{/if}
    </p>
    <div class="args">
      {#if sv.ran}<div class="arg"><span class="key">it ran</span><pre>{sv.ran}</pre></div>{/if}
      {#if sv.result}<div class="arg"><span class="key">{sv.error ? "and got this error" : "and got this"} each time</span><pre>{sv.result}</pre></div>{/if}
    </div>
    <div class="actions">
      <button class="btn accent" data-act="continue" onclick={() => answer(req, "allow")}>Continue</button>
      <button class="btn danger" data-act="stop" onclick={() => answer(req, "deny", undefined, undefined, "stopped: it looked stuck")}>Stop</button>
    </div>
    <p class="card-note">{sv.then} Stop: the run ends; what it did stays in the chat.</p>
  {:else if kind === "playwright"}
    <!-- 367: Playwright, the chat's own browser — the desktop's card; 1323c: named for the chat's engine. -->
    {@const act = playwrightAction(req.name, req.input)}
    {@const engine = (chatState ?? remote).engine}
    <div class="card-head">{engine === "codex" ? "ChatGPT" : engine === "gemini" ? "Gemini" : "Claude"} wants to use its own browser (Playwright)</div>
    <div class="args">
      <div class="arg"><span class="key">the model's reason</span><pre>{req.reason ?? "The model wrote nothing before the call."}</pre></div>
      <div class="arg"><span class="key">the action</span><pre>{act.tool}{act.target ? `  ${act.target}` : ""}</pre></div>
    </div>
    {#if ex.note}<input type="text" placeholder="A note (the reason, if denied)" bind:value={notes[req.id]} />{/if}
    <div class="actions">
      {#each PLAYWRIGHT_BUTTONS.filter((b) => ex.always || b.decision !== "always") as b (b.decision)}
        <button
          class="btn"
          class:accent={b.decision === "allow"}
          class:danger={b.decision === "deny"}
          onclick={() => answer(req, b.decision, undefined, undefined, PLAYWRIGHT_DECLINED)}>{b.label}</button
        >
      {/each}
      {#if ex.later && hasFeature(chatState ?? remote, "later")}
        <button class="btn" data-act="later" onclick={() => answer(req, "later")}>Later</button>
      {/if}
    </div>
  {:else}
    <!-- 783: a read-only chat's own cards — a connector action that is not a plain read, and remember as a proposal. -->
    {#if req.kind === "remember"}
      <div class="card-head" data-card-kind="remember">Remember this?</div>
      <p class="card-note">This chat is read-only, so Claude asks before it adds to your memory.</p>
    {:else if req.kind === "home_write"}
      <div class="card-head" data-card-kind="home_write">Let Home <b>{connectorWords(req.name)}</b>?</div>
      <p class="card-note">Home changes your mail, calendar or reminders only on your tap — this one change, once. The next one asks again.</p>
    {:else if req.kind === "connector"}
      <div class="card-head" data-card-kind="connector">Let <b>{connectorWords(req.name)}</b> run?</div>
      <p class="card-note">This chat is read-only, and this connector action's name does not say whether it only reads or also changes something.</p>
    {:else}
      <div class="card-head">Allow <b>{req.name}</b>?</div>
    {/if}
    {#if req.back || (setAside[chatId ?? ""] ?? []).includes(asideKey(req.name, req.input))}
      <p class="card-note" data-aside-back>Back again — this was set aside earlier. It waits for you now.</p>
    {/if}
    <div class="args">
      {#each fields(req.input) as f (f.key)}
        <div class="arg"><span class="key">{f.key}</span><pre>{f.value}</pre></div>
      {/each}
    </div>
    {#if ex.note}<input type="text" placeholder="A note (the reason, if denied)" bind:value={notes[req.id]} />{/if}
    <div class="actions">
      {#if req.kind === "remember"}
        <button class="btn accent" data-act="allow" onclick={() => answer(req, "allow")}>Remember it</button>
        <button class="btn danger" data-act="deny" onclick={() => answer(req, "deny")}>Don’t</button>
      {:else if req.kind === "home_write"}
        <button class="btn accent" data-act="allow" onclick={() => answer(req, "allow")}>Allow once</button>
        <button class="btn danger" data-act="deny" onclick={() => answer(req, "deny")}>Deny</button>
      {:else if isSend(req.name)}
        <!-- 993d: a send asks every time; no standing allow is offered (the service reads none for one). -->
        <button class="btn accent" data-act="allow" onclick={() => answer(req, "allow")}>Allow once</button>
        <button class="btn danger" data-act="deny" onclick={() => answer(req, "deny")}>Deny</button>
      {:else if isIncognitoRead(req.name, req.once)}
        <!-- 1059: an incognito chat's read is this one item, once; no standing allow. -->
        <button class="btn accent" data-act="allow" onclick={() => answer(req, "allow")}>Allow once</button>
        <button class="btn danger" data-act="deny" onclick={() => answer(req, "deny")}>Deny</button>
      {:else if req.kind === "connector"}
        <button class="btn accent" data-act="allow" onclick={() => answer(req, "allow")}>Allow once</button>
        {#if ex.always}<button class="btn" data-act="always" onclick={() => answer(req, "always")}>Always</button>{/if}
        <button class="btn danger" data-act="deny" onclick={() => answer(req, "deny")}>Deny</button>
      {:else}
        <button class="btn accent" onclick={() => answer(req, "allow")}>Allow</button>
        {#if ex.always}<button class="btn" data-act="always" onclick={() => answer(req, "always")}>Always</button>{/if}
        <button class="btn danger" onclick={() => answer(req, "deny")}>Deny</button>
      {/if}
    </div>
    {#if helperOf(req) !== null && !req.kind}
      <!-- Item 1216d review: a write helper's call, once (the Mac takes no standing allow for one). -->
      <p class="card-note" data-card-helper>{helperNote(helperOf(req) ?? "")}</p>
    {/if}
    {#if ex.always && req.kind === "connector"}
      <p class="card-note">Always: it runs without asking in every read-only chat, on the Mac and Away. Take it back under Rules.</p>
    {/if}
    {#if ex.later}
      <!-- 743: set it aside — the turn does the rest and asks again at the end; and the rules in force. -->
      <div class="actions later-row">
        {#if hasFeature(chatState ?? remote, "later")}
          <button class="btn" data-act="later" onclick={() => answer(req, "later")}>Later</button>
        {/if}
        {#if hasFeature(chatState ?? remote, "rules")}
          <button class="btn quiet" data-act="rules" onclick={openRules}>Rules</button>
        {/if}
      </div>
      {#if hasFeature(chatState ?? remote, "later")}
        <p class="card-note">Later: Claude does the rest of the task without this, then asks you again at the end.</p>
      {/if}
    {/if}
  {/if}
{/snippet}


{#snippet toolBox(all: ToolRow[], key: string, running: boolean, row: Row | null = null)}
  <!-- Item 977: the tool-call view (the chat menu sets it, kept across reloads) leaves calls out; a box with
       hidden calls says how many, and a tap shows this box's. -->
  {@const tools = revealedTools[key] ? all : filterToolRows(all, phoneTools.view)}
  {@const hidden = toolCount(all) - toolCount(tools)}
  {@const n = toolCount(tools)}
  {#if tools.length === 0}
    <!-- every call hidden: only the line -->
  {:else if n <= 3 || openTools[key]}
    <div class="tools" class:t4run={running}>
      {@render toolRows(tools, 0, row)}
      {#if n > 3}<button class="tools-toggle" onclick={() => (openTools = { ...openTools, [key]: false })}>Hide steps</button>{/if}
    </div>
  {:else}
    <button class="tools tools-folded" onclick={() => (openTools = { ...openTools, [key]: true })}>
      <span class="tool-dot" class:run={running} class:ok={!running}></span>
      <span>{running ? "Working" : "Used"} · {n} steps</span>
      <span class="spacer"></span>
      {@render icon("chev")}
    </button>
  {/if}
  {#if hidden > 0}
    <button class="tools-hidden" data-tools-hidden={hidden} onclick={() => (revealedTools = { ...revealedTools, [key]: true })}
      >{hidden} tool call{hidden === 1 ? "" : "s"} hidden · Show</button
    >
  {/if}
{/snippet}

<!-- Item 1349 (his words: "The top is always slightly blurred out idk why none of my other home web apps do this"):
     a solid strip under the status bar. iOS 26 lays a blurred, dimmed "scroll edge" over the top of a Home Screen web
     app unless a fixed bar of one solid colour sits at the top edge (WebKit then extends that colour, unblurred);
     every screen here is a full-screen fixed layer, which it does not count, so the blur fell on the header. -->
<div class="p2-edgecap" aria-hidden="true"></div>
<div class="page">
  {#if paired.length === 0}
    <div class="gate">
      <div class="gate-mark">N</div>
      <h1>Nightloom</h1>
      <p>Open the link from <b>Settings → Remote</b> on the Mac — scan its QR code with the camera — or paste the token or the link here.</p>
      <input type="text" placeholder="Token or link" bind:value={paste} autocapitalize="off" autocomplete="off" spellcheck="false" />
      <button
        class="btn accent wide"
        disabled={!pairLink(paste, origin)}
        onclick={() => {
          const e = pairLink(paste, origin);
          if (e) pairHost(guessRole(e.base), e);
          paste = "";
        }}
      >
        Connect
      </button>
    </div>
  {:else}
    <header class="top">
      {#if fil && chatId === null && rows.length === 0 && !liveHere}
        <!-- Item 1048 (finish), mock phone 11: the New chat sheet closes back to Home (the drawer is an edge swipe, or
             Home's ☰). -->
        <button class="icon-btn" onclick={() => openHome()} aria-label="Close the new chat">{@render icon("x")}</button>
      {:else}
        <button class="icon-btn" onclick={openDrawer} aria-label="Chats and projects">{@render icon("menu")}</button>
      {/if}
      <button class="title-btn" onclick={() => (chatId ? (sheet = "chat") : (sheet = "project"))} aria-label={chatId ? "Chat actions" : "Choose the project"}>
        <span class="title">{title}</span>
        <span class="sub">
          <span class="dot" class:ok={link === "online" && !remote.busy} class:run={link === "online" && remote.busy} class:bad={link !== "online"}></span>
          {#if fil}
            <span class="sub-text">{chatId ? projectName(chatProject) : projectName(newProject)} · <span class="st" class:run={link === "online" && remote.busy}>{status}</span></span>
          {:else}
            <span class="sub-text">{chatId ? projectName(chatProject) : projectName(newProject)} · {status}</span>
          {/if}
        </span>
      </button>
      <Hosts mode="chip" {hosts} {active} {link} onopen={() => (sheet = "hosts")} />
      {#if fil && chatId && ctxLimit && ctxLine.used !== null}
        <!-- Item 572: the context dial, once the window is known. -->
        <button class="hdr-dial" onclick={openDials} aria-label="Context: {ctxLine.estimated ? 'about ' : ''}{kTokens(ctxLine.used)} of {kTokens(ctxLimit)}{ctxLine.prefix ? ', estimated: prefix + summary' : ''}">
          <ContextDial size={30} stroke={3} pad={5} minor={40} major={8} share={ctxLine.used / ctxLimit} mark={Math.min(1, 300_000 / ctxLimit)} value={String(Math.round((ctxLine.used / ctxLimit) * 100))} label="Context used" />
        </button>
      {:else if fil && chatId && ctxLimit && ctxLine.pending}
        <!-- Item 1300: no prefix measured anywhere — no small number; the next reply measures it. -->
        <button class="hdr-dial" data-ctx-pending onclick={openDials} aria-label="Context: {MEASURED_NEXT}">
          <ContextDial size={30} stroke={3} pad={5} minor={40} major={8} share={0} mark={Math.min(1, 300_000 / ctxLimit)} value="—" label="Context {MEASURED_NEXT}" />
        </button>
      {/if}
      <!-- One button in this slot (wave 3 B2): the title had lost the
           sliders' width. With a chat open, Model and settings is the
           first row of its ⋯ sheet. -->
      {#if chatId}
        <button class="icon-btn" onclick={() => (sheet = "chat")} aria-label="Chat actions">{@render icon("more")}</button>
      {:else}
        <button class="icon-btn" onclick={openRail} aria-label="Model and settings">{@render icon("sliders")}</button>
      {/if}
      {#if !(fil && chatId === null && rows.length === 0 && !liveHere)}
        <!-- Item 1061: hidden on the New chat page itself in Jarvis (mock 11), where it would open the page he is on. -->
        <button class="icon-btn" onclick={() => startNew(chatProject ?? newProject)} aria-label="New chat">{@render icon("new")}</button>
      {/if}
    </header>
    {#if chatId && (ctxLine.used !== null || ctxLine.pending || fiveHour !== null || chip)}
      <!-- Item 572 (f4-phone-390): the chat's context, the cache's time
           left and the 5-hour window, under the title. Tap: the Context sheet.
           Wave O (776's left-out): the cache chip as the Mac's — cold too, the
           next send's price (warm and cold), its two-line tooltip on a tap of
           the cache part; in Classic as well, which had no cache line. -->
      <button
        class="ctx-row"
        onclick={(e) => {
          if ((e.target as Element | null)?.closest?.(".ctx-cache")) showChipTip();
          else openDials();
        }}
        aria-label="Context and plan"
      >
        {#if ctxLine.used !== null}
          <span class="ctx-k">Context</span>
          <b class="ctx-v">{ctxLine.estimated ? "~" : ""}{kTokens(ctxLine.used)}</b>
          {#if ctxLimit}<span class="ctx-k">of {kTokens(ctxLimit)}</span>{/if}
        {:else if ctxLine.pending}
          <!-- Item 1300: no prefix measured anywhere — said, not a small number. -->
          <span class="ctx-k">Context</span> <span class="ctx-k" data-ctx-pending>{MEASURED_NEXT}</span>
        {/if}
        <span class="spacer"></span>
        {#if chip}<span class="ctx-k ctx-cache" class:cold={chip.cold} title={chip.tip}>cache <b class="ctx-v sig">{chip.cold ? "cold" : chip.left}</b></span>{/if}
        {#if fiveHour !== null}<span class="ctx-k">5h <b class="ctx-v" class:hot={fiveHour >= 85}>{Math.round(fiveHour)}%</b></span>{/if}
        {#if chip?.price}<span class="ctx-k ctx-cache ctx-price" title={chip.tip}>{chip.price}</span>{/if}
        {#if chipTip && chip}<span class="ctx-cache ctx-tip" role="tooltip">{chip.tip}</span>{/if}
      </button>
    {/if}

    {#if link === "off"}
      <div class="bar bad" transition:fly={{ y: -12, duration: motion(200) }}>
        <span>{error ?? "The token is wrong."}</span>
        <button class="btn small" onclick={forget}>Scan again</button>
      </div>
    {:else if link === "offline" || (link === "connecting" && trying !== null && tried.length > 0)}
      <!-- Item 154's page half: the address tried, the host, what next. -->
      <div class="bar" transition:fly={{ y: -12, duration: motion(200) }}>
        <span class="offline-line">
          {offlineLine(tried, trying, paired)}
          {#if trying === null}Messages you send are held.{/if}
        </span>
        {#if trying === null}<button class="btn small" onclick={retry}>Try again</button>{/if}
      </div>
    {/if}
    {#if link === "online" && client && stalledBases.includes(client.base)}
      <!-- Item 1096: a read has waited 3 s — say so now, not after the gateway's ~35 s. -->
      <div class="bar" data-stall transition:fly={{ y: -12, duration: motion(200) }}>
        <span class="offline-line">{stallLine(ActiveWord)}</span>
      </div>
    {/if}
    {#if trashed}
      <div class="bar" transition:fly={{ y: -12, duration: motion(200) }}>
        <span>“{trashed.label}” is in the trash.</span>
        <button class="btn small" onclick={undeleteChat}>Restore</button>
        <button class="icon-btn small" onclick={() => (trashed = null)} aria-label="Dismiss">{@render icon("x")}</button>
      </div>
    {/if}
    {#if error && link !== "off"}
      <div class="bar bad" transition:fly={{ y: -12, duration: motion(200) }}>
        <span class="bar-text">
          {error}
          {#if errorDetail}
            <button class="detail-btn" onclick={() => (showDetail = !showDetail)}>{showDetail ? "Hide details" : "Details"}</button>
            {#if showDetail}<span class="bar-detail">{errorDetail}</span>{/if}
          {/if}
        </span>
        <button class="icon-btn small" onclick={() => (error = null)} aria-label="Dismiss">{@render icon("x")}</button>
      </div>
    {/if}

    {#if (home || homeKept) && client && active}
      <!-- Item 763 H8: Home, the first screen, over the chat page. Item 1048: kept mounted (hidden) under the other
           tabs so its scroll, folds and half-typed boxes survive a tab switch. -->
      <!-- Item 1065: behind the page as it slides and sinks back for the drawer (the chat under Home showed round it). -->
      <div class="p2-under" class:shown={drawerShown && home} aria-hidden="true"></div>
      <!-- Item 1065 (Lock-on): the frame that locks onto the page as the drawer opens — four corner brackets, a scanline
           and a veil, moving with the page (phoneR2.css .p2-lkfr; drawn only under the lockon drawer motion). -->
      <div class="p2-lkfr" class:on={drawerShown && home} class:back={drawerBack && home} aria-hidden="true">
        <i class="lk-veil"></i><i class="lk-scan"></i><b class="lk-tl"></b><b class="lk-tr"></b><b class="lk-bl"></b><b class="lk-br"></b>
      </div>
      <div class="p2-tabwrap" class:off={shell.tab !== "home"} class:away={!home} inert={!home} class:pushed={drawerShown} class:unpushed={drawerBack}>
      <HomeFirst
        {client}
        {active}
        macPaired={!!hosts.mac}
        {remote}
        openLabel={(chatsBy[activePid] ?? []).find((c) => c.id === remote.active_chat)?.label ?? null}
        {fil}
        resume={homeResume}
        queued={queue.length}
        recent={recents}
        ondock={true}
        onchats={() => pickTab("chats")}
        onsettings={openSettings}
        onpush={openPush}
        {pushHosts}
        bell={bellPush}
        onopen={(chat, project) => void openChat(chat, project, active)}
        onjobs={() => openJobs()}
        ondrawer={openDrawer}
        tick={homeTick}
        onnew={() => startNew(null)}
        onhold={holdFromHome}
        oncounts={(n, r) => {
          if (homeCounts.needs !== n || homeCounts.running !== r) homeCounts = { needs: n, running: r };
        }}
      />
      </div>
      {#if visited.chats}
        <!-- Item 1048 mock phone 6: the Chats tab — project chips, Today / Yesterday / This week. -->
        <section class="p2-tab" class:off={shell.tab !== "chats"} class:away={!home} inert={!home} class:pushed={drawerShown} class:unpushed={drawerBack} data-tab-page="chats" onscroll={(e) => keepTabScroll("chats", e)} use:keepScrollAt={"chats"} aria-label="Chats">
          <header class="p2-top p2-tabtop">
            <button class="p2-gi p2-g" onclick={openDrawer} aria-label="Chats and projects"><P2Icon name="menu" /></button>
            <h1 class="p2-t2">Chats</h1>
            <button class="p2-gi p2-g" onclick={() => pickTab("search")} aria-label="Search"><P2Icon name="search" /></button>
          </header>
          <div class="p2-chips">
            <button class="p2-chip p2-g" class:on={shell.chatsFilter === null} onclick={() => (shell = { ...shell, chatsFilter: null })}>All</button>
            {#each chips as g (g.pid)}
              <button class="p2-chip p2-g p2-h{g.hue}" class:on={shell.chatsFilter === g.pid} onclick={() => (shell = { ...shell, chatsFilter: g.pid })}><span class="p2-pdot"></span>{g.name}</button>
            {/each}
          </div>
          {#each chatGroups as g (g.group)}
            <div class="p2-eb">{g.group} <span class="n k-dim">{g.rows.length}</span></div>
            <div class="p2-rc p2-g">
              {#each g.rows as r (r.pid + "/" + r.chat.id)}
                {@const live = (r.pid === activePid && r.chat.id === remote.active_chat && remote.busy) || runningIds.has(r.chat.id)}
                <button class="p2-r" onclick={() => openChat(r.chat.id, r.pid || null)}>
                  <span class="p2-pdot p2-h{projectHue(r.pid || UNFILED)}"></span>
                  <span class="p2-rb"><b class={live ? "p2-shim" : ""}>{#if r.chat.started_by}<span class="by-home" title={`Started from outside Nightloom by ${r.chat.started_by}`} data-by-door>↗</span>{" "}{/if}{#if byHome.has(r.chat.id)}<span class="by-home" title={BY_HOME_TIP} data-by-home>⌂</span>{" "}{/if}{r.chat.label}</b><small>{r.project ?? "No project"}{r.chat.mode !== "normal" ? ` · ${r.chat.mode}` : ""}</small></span>
                  <span class="p2-ts" class:k-live={live}>{live ? "running" : relWhen(chatWhen(r.chat), Date.now())}</span><P2Icon name="chev" cls="p2-chev" />
                </button>
              {/each}
            </div>
          {:else}
            <p class="p2-empty">{recentsRead ? "No chats yet." : "Loading…"}</p>
          {/each}
        </section>
      {/if}
      {#if visited.search}
        <!-- Item 1048 mock phone 7: the Search tab — the drawer's search, moved here, with its scopes and hits. -->
        <section class="p2-tab" class:off={shell.tab !== "search"} class:away={!home} inert={!home} class:pushed={drawerShown} class:unpushed={drawerBack} data-tab-page="search" onscroll={(e) => keepTabScroll("search", e)} use:keepScrollAt={"search"} aria-label="Search">
          <header class="p2-top p2-tabtop">
            <label class="p2-sfield p2-g">
              <P2Icon name="search" />
              <input
                bind:this={searchBox}
                type="search"
                placeholder={hasFeature(remote, "search") ? "Search chats and notes" : "Search chats"}
                bind:value={search}
                oninput={searchTyped}
                autocomplete="off"
              />
              {#if search}<button class="p2-gi s30" onclick={clearSearch} aria-label="Clear the search"><P2Icon name="x" /></button>{/if}
            </label>
          </header>
          {#if hasFeature(remote, "search")}
            <!-- Item 1065, Search 2 (his pick of round 2): B's three tiles at the top; while a query is in, each tile scans its
                 own scope at once (its lane), its count churns and settles, and the hits drop out of their tile. -->
            <div class="p2-tiles s5-tiles" role="tablist" aria-label="Search in">
              {#each LANES as l, li (l.scope)}
                {@const lane = lanes[l.scope]}
                {@const n = searchOn ? laneCount(lane) : null}
                {@const idle = l.scope === "this" ? (chatsBy[activePid] ?? []).length : l.scope === "all" ? recents.length : null}
                <button
                  role="tab"
                  class="p2-tile p2-g s5-tile {l.scope === 'this' ? 'k-you' : l.scope === 'all' ? 'k-live' : 'k-ink'}"
                  class:on={searchScope === l.scope}
                  class:scan={searchOn && lane.busy}
                  class:hint={searchOn && found?.matches === 0 && otherWithHits(searchScope, lanes)?.scope === l.scope}
                  aria-selected={searchScope === l.scope}
                  data-s5-tile={l.scope}
                  onclick={() => setSearchScope(l.scope)}
                >
                  <i class="s5-lane" aria-hidden="true"></i>
                  {#if searchOn}
                    {#key n}<span class="p2-tn s5-n" class:settle={n !== null}>{n ?? (lane.busy ? churnAt(churnT, li + 1) : "–")}</span>{/key}
                  {:else if idle !== null && idle > 0}
                    <span class="p2-tn s5-n">{idle}</span>
                  {:else}
                    <span class="p2-tn s5-n dim" aria-hidden="true">·</span>
                  {/if}
                  <span class="p2-tl">{l.label}</span>
                  <i class="p2-tdot {l.scope === 'this' ? 'need' : l.scope === 'all' ? 'live' : 'you'}"></i>
                </button>
              {/each}
            </div>
          {/if}
          {#if searchOn}
            {#if searchProblem}
              <p class="p2-empty">{searchProblem}</p>
            {:else if !listed}
              <p class="p2-eb s5-sum">{searchingPlaces(placesBusy)}</p>
            {:else if found && found.matches === 0}
              {@const other = otherWithHits(searchScope, lanes)}
              <p class="p2-eb s5-sum">{searchSummary(found)}{searchWhere ? ` · in ${searchWhere}` : ""}{searching ? " · searching…" : ""}</p>
              <div class="s5-nomatch p2-g" data-s5-nomatch>
                <b>No match for “{search.trim()}” in {LANES.find((l) => l.scope === searchScope)?.label}</b>
                <small>{other ? `${other.label} has ${other.n} — tap its tile` : LANES.some((l) => l.scope !== searchScope && lanes[l.scope].busy) ? "Still looking in the other places…" : "Nothing in the other places either."}</small>
              </div>
            {:else}
              {#if found}
                <p class="p2-eb s5-sum">{searchSummary(found)}{searchWhere ? ` · in ${searchWhere}` : ""}{searching ? " · searching…" : ""}</p>
              {:else if soFar}
                <!-- Item 1352 issue 21: the first answers in, the rest still coming. -->
                <p class="p2-eb s5-sum" data-s5-sofar>{searchSummary(soFar.result)} so far · {soFar.label} · {searchingPlaces(placesBusy)}</p>
              {/if}
              {#key listed}
                <div class="s5-hits" use:dropIn={`[data-s5-tile="${searchScope}"]`}>
                  {#each listed.groups as g (g.id)}
                    <button class="p2-hit p2-g" onclick={() => void openChat(g.id, g.project?.id ?? null)}>
                      <P2Icon name="chats" />
                      <span class="p2-rb">
                        <b>{searchGroupLabel(g)}{#if g.project && g.project.id !== UNFILED}<span class="p2-tagp">{g.project.name}</span>{/if}</b>
                        {#each g.rows.slice(0, 2) as h (h.index)}
                          {@const ph = plainHit(h.before, h.matched, h.after)}
                          <small>{ph.before}<mark>{ph.matched}</mark>{ph.after}</small>
                        {/each}
                        {#if g.hits > 2}<small class="p2-tagp">{g.hits} matches</small>{/if}
                      </span>
                    </button>
                  {/each}
                  {#each listed.notes as n (`${n.scope}/${n.name}`)}
                    <button class="p2-hit p2-g" onclick={() => openNotes({ scope: n.scope as NoteScope, name: n.name })}>
                      <P2Icon name="pencil" />
                      <span class="p2-rb">
                        <b>{n.name.replace(/\.md$/i, "")}<span class="p2-tagp">{n.scope === "knowledge" ? "vault" : "note"}</span></b>
                        {#each n.rows.slice(0, 2) as h (h.line)}
                          {@const ph = plainHit(h.before, h.matched, h.after)}
                          <small>{ph.before}<mark>{ph.matched}</mark>{ph.after}</small>
                        {/each}
                      </span>
                    </button>
                  {/each}
                </div>
              {/key}
            {/if}
          {:else if search.trim()}
            <!-- A host without /api/search (or one letter typed): chat names that match. -->
            <div class="p2-rc p2-g">
              {#each recents.filter((r) => matches(r.chat)) as r (r.pid + "/" + r.chat.id)}
                <button class="p2-r" onclick={() => openChat(r.chat.id, r.pid || null)}>
                  <span class="p2-pdot p2-h{projectHue(r.pid || UNFILED)}"></span>
                  <span class="p2-rb"><b>{r.chat.label}</b><small>{r.project ?? "No project"}</small></span>
                  <span class="p2-ts">{relWhen(chatWhen(r.chat), Date.now())}</span>
                </button>
              {:else}
                <p class="p2-empty">No chats match.</p>
              {/each}
            </div>
          {:else}
            <!-- Item 1065 (S10, "search page looks ugly asf"): an empty field offers where to look, what he searched last and
                 the chats to jump back into, instead of one dim sentence. -->
            <div class="s5-empty">
              <p class="s5-hint">{hasFeature(remote, "search") ? "Pick where to look · try a file name, an error, a person" : `Search every chat on ${hostName(active ?? "mac")}`}</p>
              {#if hasFeature(remote, "search") && recentSearches.length > 0}
                <div class="p2-eb">Recent searches</div>
                <div class="p2-chips wrap">
                  {#each recentSearches as q (q)}
                    <button class="p2-chip p2-g s5-rq" onclick={() => { search = q; searchTyped(); if (searchTimer !== null) clearTimeout(searchTimer); void runSearch(); }}><P2Icon name="search" />{q}</button>
                  {/each}
                </div>
              {/if}
              {#if recents.length > 0}
                <div class="p2-eb">Jump back in</div>
                <div class="p2-rc p2-g">
                  {#each recents.slice(0, 3) as r (r.pid + "/" + r.chat.id)}
                    <button class="p2-r" onclick={() => openChat(r.chat.id, r.pid || null)}>
                      <span class="p2-pdot p2-h{projectHue(r.pid || UNFILED)}"></span>
                      <span class="p2-rb"><b>{r.chat.label}</b><small>chat · {r.project ?? "No project"}</small></span>
                      <P2Icon name="chev" cls="p2-chev" />
                    </button>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}
        </section>
      {/if}
      {#if visited.jobs}
        <!-- Item 1048 mock phone 8: the Jobs tab — the Jobs sheet's own view, as a page. -->
        <section class="p2-tab" class:off={shell.tab !== "jobs"} class:away={!home} inert={!home} class:pushed={drawerShown} class:unpushed={drawerBack} data-tab-page="jobs" onscroll={(e) => keepTabScroll("jobs", e)} use:keepScrollAt={"jobs"} aria-label="Jobs">
          <header class="p2-top p2-tabtop">
            <button class="p2-gi p2-g" onclick={openDrawer} aria-label="Chats and projects"><P2Icon name="menu" /></button>
            <h1 class="p2-t2">Jobs</h1>
          </header>
          {#if hasFeature(remote, "jobs")}
            <div class="p2-jobs">
              <JobsSheet
                api={client}
                prefill={null}
                project={activePid || null}
                projectName={projects.find((p) => p.id === (activePid || null))?.name ?? null}
                fromChat={null}
                where={hostName(active ?? "mac")}
                onopen={(id, project) => void openChat(id, project ?? projectOf(id))}
              />
            </div>
          {:else}
            <p class="p2-empty">{missingSentence(remote.host, "This Mac's Nightloom is older than the phone page: update it to see jobs here.")}</p>
          {/if}
        </section>
      {/if}
      {#if showDock}
        <Dock tab={shell.tab} badges={dockBadges(homeCounts.needs, homeCounts.running)} away={drawerShown} back={drawerBack} onpick={pickTab} onnew={() => startNew(null)} />
      {/if}
    {/if}
    {#if paired.length > 0 && !drawer && !sheet}
      <!-- Wave 2C: a swipe right from the left edge opens the drawer. -->
      <div class="edge" use:drag={edgeDrag} aria-hidden="true"></div>
    {/if}
    <main class="chat" bind:this={scroller} onscroll={() => (keepChatPlace(), readEnd())} use:pull={{ where: "chat", fn: pullChat }}>
      <!-- 300 A6: the transcript moves down with the finger and the
           spinner sits in the gap it opens (iOS's own pull, `inferred`),
           then the gap closes and nothing is left under the bar. -->
      <div class="pull-gap" class:held={pullWhere === "chat" && pullBy > 0} style:height="{pullGap}px" aria-live="polite">
        {#if pullGap > 0}
          <span class="pull-ring" class:ready={pullBy >= PULL_AT} class:spin={refreshing} style:opacity={Math.min(pullGap / 36, 1)} style:--turn={Math.min(pullBy / PULL_AT, 1)}></span>
          <span class="sr-only">{refreshing ? "Refreshing…" : pullBy >= PULL_AT ? "Release to refresh" : "Pull to refresh"}</span>
        {/if}
      </div>
      {#if waitingIn}
        {@const label = (chatsBy[activePid] ?? []).find((c) => c.id === waitingIn)?.label}
        {@const go = waitingIn}
        <button class="wait-bar" transition:fly={{ y: -8, duration: motion(180) }} onclick={() => void openChat(go)}>
          <span class="dot run"></span>
          <span class="wait-text">{label ? `“${label}”` : "Another chat"} is waiting for your approval</span>
          <b>Open</b>
        </button>
      {/if}
      {#if chatId === null && rows.length === 0 && !liveHere}
        <!-- 300 A17: a greeting, not a letter tile that read as a broken
             avatar (the Claude app's empty chat, `inferred`). -->
        {@const hour = new Date(now).getHours()}
        {#if fil}
        <!-- Item 1048 (finish), mock phone 11: the New chat sheet — the project and what the chat starts with, as
             chips (Model and settings opens from the model, effort and mode); the box below. The old dial page's
             readings (engine, host, plan use) stay as one line; its project cell is the chips. -->
        {@const here = newProject ?? activePid}
        {@const ready = link === "online" && remote.connected && !remote.busy}
        <!-- Item 1065, New chat 1 (his pick of round 2): B's lock-on card with C's decoding headline; a pick flies into
             its chip in the composer below (the chips are a second door into the card). Every control of the 1048 page
             is here: the project chips are the card's Project row (or the project sheet with no list, N7), model,
             effort and mode are picked in place (the whole Model and settings sheet stays on the sliders, N5), the
             readout and the first-message line are kept word for word. -->
        {#key ncKey}
        <div class="p2nc nc5-page" in:riseFromFab={{ duration: motion(380) }} data-new-chat>
          <NewChatCard
            {projects}
            {here}
            hereName={projectName(newProject)}
            dot={(pid) => (pid === NO_PROJECT ? "k-dim" : `p2-h${projectHue(pid)}`)}
            {rail}
            modelWord={pillFull}
            readout={`${remote.engine === "claude-code" ? "Claude Code" : remote.engine === "codex" ? "ChatGPT" : remote.engine === "gemini" ? "Gemini" : (remote.engine ?? "No engine")} · ${active === "away" ? "Away" : "the Mac"}${ready ? "" : ` · ${link !== "online" ? status : remote.busy ? "busy in another chat" : status}`}${ownChip ? ` · ${ownChip.figure === "limit" ? "limit" : `${ownChip.mark} ${ownChip.figure}`}` : remote.engine === "codex" || remote.engine === "gemini" ? "" : `${usage && usage.plan.five_hour !== null ? ` · 5h ${Math.round(usage.plan.five_hour)}%` : ""}${usage && usage.plan.seven_day !== null ? ` · week ${Math.round(usage.plan.seven_day)}%` : ""}`}`}
            tone={ready ? "ok" : link === "online" && remote.busy ? "run" : "bad"}
            runsOn={`${active === "away" ? "Away" : "the Mac"} · ${remote.engine === "claude-code" ? "Claude Code" : remote.engine === "codex" ? "ChatGPT" : remote.engine === "gemini" ? "Gemini" : (remote.engine ?? "no engine")}`}
            note={`Your first message starts the chat on ${active === "away" ? "Away" : "the Mac"}.`}
            bind:open={ncOpen}
            onproject={chooseProject}
            onprojectsheet={() => (sheet = "project")}
            onpatch={patchRailNow}
          />
        </div>
        {/key}
        {:else}
        <div class="hello" in:fade={{ duration: motion(200) }}>
          <div class="hello-title">How can I help you this {hour < 12 ? "morning" : hour < 18 ? "afternoon" : "evening"}?</div>
          <button class="chip" onclick={() => (sheet = "project")}>
            in <b>{projectName(newProject)}</b>
            {@render icon("chev")}
          </button>
          <p class="hello-note">Your first message starts the chat on {active === "away" ? "Away" : "the Mac"}.</p>
        </div>
        {/if}
      {/if}
      {#each rows.slice(fhFloor) as r, k (k + fhFloor)}
        {@const i = k + fhFloor}
        {#if chapterRows.before.has(i)}{@render chapterLines(chapterRows.before.get(i) ?? [])}{/if}
        {#if r.kind === "user"}
          <!-- Item 503: a block he ran at the Mac, its output folded as there. -->
          {@const ran = parseRan(r.said)}
          <!-- Item 706: the wrap-up Nightloom sent, as the Mac draws it — a folded hand-off card — until he edits it. -->
          {@const hand = ran || r.edited ? null : parseHandoffMessage(r.said)}
          <!-- Item 1294b: the limit card's Continue, as the Mac draws it — a folded card — until he edits it. -->
          {@const resumed = ran || hand || r.edited ? null : parseResumeMessage(r.said)}
          <div class="turn user" data-row={i} data-turn={r.index} class:enter={i >= enterFrom && !still} class:removed={r.removed} use:arrive={{ channel: "phone" }}>
            <div class="bubble" use:press={() => openMenu(r)}>
              {#if r.images > 0}{#if r.pics && r.pics.some((x) => !!x.data)}<span class="pic-row" data-sent-pics>{#each r.pics.filter((x) => !!x.data) as pic, pi (pi)}<img class="pic-thumb" src={`data:${pic.media_type};base64,${pic.data}`} alt={`Photo ${pi + 1}`} use:viewable={{ label: "Photo" }} />{/each}</span>{:else}<span class="pics">{r.images} photo{r.images === 1 ? "" : "s"}</span>{/if}{/if}{#each r.files as f, fi (fi)}<span class="file-card"><span class="file-badge">{fileBadgeOf(f)}</span><span class="file-name">{f}</span></span>{/each}{#if hand}<div class="hb-card" data-handoff-bubble><div class="hb-head">Nightloom hand-off · wrap-up sent for you</div><div class="hb-headline">{#if hand.goal}<span class="hb-goal">Goal</span>{/if}{hand.headline}</div><details><summary>The message · {hand.lines} {hand.lines === 1 ? "line" : "lines"}</summary><pre>{hand.text}</pre></details></div>{:else if resumed}<div class="hb-card rb" data-resume-bubble><div class="hb-head">{resumed.kind === "limit" ? "Continue after the limit" : "Continue, as it asked"} · sent for you</div><div class="hb-headline">{resumed.kind === "limit" ? (resumed.agents > 0 ? `Go on where it stopped · picks up ${resumed.agents === 1 ? "1 subagent" : `${resumed.agents} subagents`}` : "Go on where it stopped") : resumed.next || "Go on from where it stopped"}</div><details><summary>The message</summary><pre>{resumed.text}</pre></details></div>{:else if ran}<div class="ran-card"><div class="ran-head">Ran in terminal · {ran.status}</div><div class="ran-cmd">{ran.command}</div>{#if ran.output}<details><summary>Output</summary><pre>{ran.output}</pre></details>{/if}</div>{:else}<PhoneUserText text={r.said} />{/if}
            </div>
            <div class="stamp">
              {#if r.removed}{"removed from the context · "}{:else if r.edited}{"edited · "}{/if}{shortWhen(r.at)}
            </div>
          </div>
        {:else if r.kind === "assistant"}
          {@const changed = turnChanges(r.tools)}
          <!-- Item 905: one hand-off prompt per turn (the last block); earlier ones and prose copies are not drawn. -->
          {@const shown = shownHandoffTexts(r.seq.map((s) => (s.kind === "text" && !s.part.removed ? s.part.text : null)))}
          <div class="turn reply" data-row={i} data-turn={r.indexes[0]} class:enter={i >= enterFrom && !still} class:removed={r.removed} use:press={() => openMenu(r)}>
            <!-- 300 A2: words and calls in the order they happened. -->
            {#each r.seq as s, k (s.kind === "text" ? `${s.part.index}.${s.part.block}` : `t${k}.${s.tools[0]?.id}`)}
              {#if s.kind === "tools"}{@render toolBox(s.tools, `r${i}.${k}`, false, r)}
              {:else if s.part.removed}
                <div class="part-gone" use:press={() => openMenu(r, s.part)}>[text removed]</div>
              {:else if s.part.text}
                <div class="md" use:press={() => openMenu(r, s.part)} use:codeBlocks={copy} use:replyPages={{ copy }} use:replyMediaInline={{ chat: chatId, off: !canMedia }} use:phoneAskX={{ chat: chatId, at: r.at, last: i === rows.length - 1 && !askDropped, keys: phoneDismissed, set: setPhoneDismiss, card: phoneCard }}>{@html renderMarkdown(shown[k] ?? s.part.text, { breaks: true, localImagesAsText: true })}</div>
                {#if canMedia}<ReplyMedia items={stripMedia(s.part.text, [])} chat={chatId} />{/if}
              {/if}
            {/each}
            {@render sentChips(sentOf(r.tools))}
            {@render gsheetCards(r.tools)}
            {@render changesRow(changed, `${chatId}:${r.indexes[0]}`)}
            {#if r.removed}<div class="stamp">removed from the context — long-press to restore</div>
            {:else if fil}
              <!-- Item 1048 (finish), mock phone 9: under a whole reply, Copy, More (the long-press menu: Rewind,
                   Fork) and its cost line. -->
              {@const line = replyLine(events, r, sizes)}
              {@const stopped = replyStop(events, r)}
              <!-- Item 1331: how the reply ended (the Mac footer's and the aside sheet's "cut off · <why>"). -->
              {#if stopped}<p class="reply-cut" data-reply-cut>{stopped}</p>{/if}
              <div class="msg-acts">
                <button class="ma-btn" onclick={() => copyReply(r, i)} aria-label={copiedRow === i ? "Copied" : "Copy the reply"}>{@html copyIconSvg(copiedRow === i, 16)}</button>
                <button class="ma-btn" onclick={() => openMenu(r)} aria-label="More: rewind, fork">{@render icon("more")}</button>
                {#if line}<span class="stamp reply-line">{line}</span>{/if}
              </div>
            {:else}{@const line = replyLine(events, r, sizes)}{@const stopped = replyStop(events, r)}{#if stopped}<p class="reply-cut" data-reply-cut>{stopped}</p>{/if}{#if line}<div class="stamp reply-line">{line}</div>{/if}{/if}
          </div>
        {:else}
          <div class="turn note" data-row={i}>{r.text}</div>
        {/if}
      {/each}
      {#if chapterRows.tail.length > 0}{@render chapterLines(chapterRows.tail)}{/if}
      {#each heldEnded.filter((h) => h.chat === chatId) as h, hk (hk)}
        <!-- Item 1283: a reply that ended before its record landed, held while the next turn runs (the Mac's 1282). -->
        <div class="turn reply held" data-held-ended>
          <!-- Item 1311: with his joined messages where they were (no landing motion: it was drawn already). -->
          {#each asideSegments(h.turn.text, h.turn.tools, h.turn.joined) as s, k (k)}
            {#if s.kind === "tools"}{@render toolBox(s.tools, `held${hk}-${k}`, false)}
            {:else if s.kind === "joined"}<div class="turn user joined" data-joined-held><div class="bubble"><PhoneUserText text={s.text} /></div><div class="stamp">sent mid-reply</div></div>
            {:else}<div class="md" use:codeBlocks={copy}>{@html renderMarkdown(s.text, { breaks: true, localImagesAsText: true })}</div>{/if}
          {/each}
        </div>
      {/each}
      {#if liveHere && live}
        <!-- Item 1311: and his messages the turn took, where the model read them (~~`liveSegments`~~: not drawn till the end). -->
        {@const liveParts = asideSegments(live.text, live.tools, live.joined)}
        {@const liveShown = shownHandoffTexts(liveParts.map((s) => (s.kind === "text" ? s.text : null)))}
        <div class="turn reply live" class:enter={!still}>
          {#if fil}
            <!-- Item 572: the reply's header, Claude working in blue. -->
            {@render replyHead(lastModel)}
          {/if}
          <!-- Item 837: the reply's unfinished tail is drawn as the Mac draws it (`streamingTail`): a formula
               still arriving is held until it closes, a table row until it is whole. -->
          {#each liveParts as s, k (k)}
            {#if s.kind === "tools"}{@render toolBox(s.tools, `live${k}`, true)}
            {:else if s.kind === "joined"}
              <!-- Item 1311: lands as the Mac's delivered bubble — the flight handed on, else the brighten. -->
              <div class="turn user joined" data-joined={s.text} use:landJoined={s.text}>
                <div class="bubble"><PhoneUserText text={s.text} /></div>
                <div class="stamp">sent mid-reply</div>
              </div>
            {:else}<div class="md" use:codeBlocks={copy} use:replyMediaInline={{ chat: chatId, off: !canMedia }}>{@html k === liveParts.length - 1 ? renderStreamingMarkdown(liveShown[k] ?? s.text, { breaks: true, localImagesAsText: true }) : renderMarkdown(liveShown[k] ?? s.text, { breaks: true, localImagesAsText: true })}</div>{/if}
          {/each}
          {@render sentChips(sentOf(live.tools))}
          {@render gsheetCards(live.tools)}
          {#if liveBg}
            <!-- Item 1285: waiting on a background step — the Mac's lit-edge card; its Stop is the chat's Stop. -->
            <BackgroundWait w={liveBg} compact onstop={() => void stop()} />
          {/if}
          {#if live.retry}
            <!-- Item 474: the CLI retrying, the Mac's line (440 + 441). -->
            <div class="retry-line" class:stopping={live.retry.stopping} role="status" aria-live="polite"><span class="dot" aria-hidden="true"></span><span>{retryText(live.retry)}</span></div>
          {:else if !live.text && live.tools.length === 0}<span class="thinking"><i></i><i></i><i></i></span>{/if}
        </div>
      {:else if busyHere}
        <!-- Item 1283: a slow start says what it waits on (~~only "A turn is running" for 70 s~~). -->
        <div class="turn note" data-starting={startingHere ? "" : undefined}>{startingHere ?? `A turn is running on ${hostWord}`}</div>
      {/if}
      {#each midHere as m (m.id)}
        <!-- Item 1311: his message waiting for the running turn, flown in from the box (the Mac's waiting bubble). -->
        <!-- Item 1316 (3): its turn ended without it — still queued on the Mac (held after a Stop), said so. -->
        <div class="turn user mid-wait" data-mid-wait data-mid-held={m.ended !== undefined ? "" : undefined} use:arrive={{ channel: PHONE_QUEUED, handOff: m.text }} use:midLeaves={m.text}>
          <div class="bubble"><PhoneUserText text={m.text} /></div>
          <div class="stamp">{midShownLine(m, now)}</div>
        </div>
      {/each}

      {#if limitL}
        <!-- Item 1294b: the Mac's L2 Lock-on card on the phone (Jarvis); its words unfold what Resume sends. -->
        <div class="limit-l2" in:fly={{ y: 16, duration: motion(260), easing: cubicOut }}><LimitCardView L={limitL} where="chat" noCancel /></div>
      {:else if limitHere}
        <!-- Item 164 on the phone: the turn the usage limit paused. -->
        {@const lc = limitCard(limitHere, now)}
        {@const set = (chatId ? limitSet[chatId] : undefined) ?? resetMs(limitHere.resume_at) ?? undefined}
        {@const note = phoneLimitNote(set, lc.early, chatRole === "away" ? "away server" : "Mac")}
        <section class="card" data-card="limit" in:fly={{ y: 16, duration: motion(260), easing: cubicOut }}>
          <div class="card-head">{lc.label}</div>
          {#if note}<p class="card-note">{note}</p>{/if}
          {#if opMissing("resume_limit", OLDER_MAC_CONTINUE)}
            <p class="card-note">{opMissing("resume_limit", OLDER_MAC_CONTINUE)}</p>
          {/if}
          <div class="actions end">
            <button class="btn accent" data-act="resume" disabled={!opOk("resume_limit") || !!set || limitBusy || link !== "online"} onclick={resumeLimit}>
              {set ? `Set for ${clock12(set)}` : lc.button}
            </button>
          </div>
        </section>
      {/if}
      {#if heldHere}
        <!-- The Mac's stop card (backlog 189) on the phone: a call is held
             at the stop line for his answer. -->
        {@render budgetCardView(heldHere)}
      {/if}
      {#if phoneSwap && !liveHere}
        <!-- Item 1271: the Mac's busy-stretch card — the summary is made; the swap is his tap, or (item 1355) his next message, which the Mac swaps in first (Undo in the ⋯ menu). -->
        <section class="card" data-card="busy-swap" in:fly={{ y: 16, duration: motion(260), easing: cubicOut }}>
          <div class="card-head">{swapTitle(phoneSwap.figures)}</div>
          <p class="card-note">{swapDetail(phoneSwap.figures)}</p>
          <p class="card-note">{swapTip(phoneSwap.figures).replace("\n", " · ")}</p>
          <div class="actions">
            <button class="btn" data-act="busy-swap-not-now" disabled={swapActing} onclick={() => swapAnswer("dismiss")}>Not now</button>
            <button class="btn accent" data-act="busy-swap" disabled={swapActing} onclick={() => swapAnswer("accept")}>{swapActing ? "Swapping…" : "Continue from summary"}</button>
          </div>
        </section>
      {/if}
      {#if batchHere.length > 0}<BatchRows runs={batchHere} onstop={stopBatchHere} />{/if}
      {#if otherWaiting}
        <div class="turn note">{chatRole === "away" ? "The away server" : "The Mac"} may be waiting for you in another chat — open it from the drawer.</div>
      {/if}
      {#each pendingHere as req (req.id)}
        {@const kind = cardKind(req)}
        <section class="card" class:gate={kind === "call" || kind === "playwright"} data-approval={req.id} tabindex="-1" use:keyPicks={{ pick: ".actions .btn:not(.quiet)" }} in:fly={{ y: 16, duration: motion(260), easing: cubicOut }}>
          {@render cardBody(req)}
        </section>
      {/each}
    </main>

    {#if passStatus}
      <PassStatusView status={passStatus} onclose={() => (passStatus = null)} />
    {/if}
    <footer class="dock">
      {#if chatId !== null && jumpLook.at !== "none"}
        <JumpLatest look={jumpLook.at} shown={awayFromEnd} speaking={!!(liveHere && live)} count={jumpCount} onjump={jumpToLatest} />
      {/if}
      <!-- Item 1013: over Home (fixed, z 6) a dock toast was drawn under it; `over-home` lifts it above. -->
      {#if toast && toastChat}
        {@const go = toastChat}
        <button class="toast toast-go" class:over-home={home} class:over-jump={jumpUp} transition:fly={{ y: 8, duration: motion(180) }} onclick={() => ((toast = null), void openChat(go))}>{toast} ›</button>
      {:else if toast}<div class="toast" class:over-home={home} class:over-jump={jumpUp} transition:fly={{ y: 8, duration: motion(180) }}>{toast}</div>{/if}
      {#if queue.length > 0 || sending.length > 0}
        <div class="queue">
          {#each sending as m (m.id)}
            <div class="held sending" data-sending transition:fly={{ y: 8, duration: motion(180) }}>
              <span class="held-text"><MathText text={m.text} /></span>
              <span class="held-meta">sending…</span>
            </div>
          {/each}
          {#each queue as q (q.id)}
            <div class="held" class:failed={!!q.failed} data-held-id={q.id} transition:fly={{ y: 8, duration: motion(180) }}>
              <span class="held-text"><MathText text={q.text} /></span>
              {#if heldAsk === q.id}
                <span class="held-ask">
                  <button class="btn small" onclick={() => void editHeldInItsChat(q.id)}>Edit in its chat</button>
                  <button class="btn small danger" onclick={() => discardHeld(q.id)}>Discard</button>
                  <button class="btn small" onclick={() => (heldAsk = null)}>Keep</button>
                </span>
              {:else if q.failed}
                <!-- Item 1170: the reason in words on the row itself (a title is never seen on a phone). -->
                <span class="held-meta" data-held-failed title={q.failed}>Couldn't send</span>
                <span class="held-why">{q.failed}</span>
                <button class="btn small" onclick={() => retryHeld(q.id)}>Retry</button>
                <button class="icon-btn small" onclick={() => takeBack(q.id)} aria-label="Take it back">{@render icon("x")}</button>
              {:else}
                <span class="held-meta">{q.chat && q.chat !== chatId ? "another chat · " : ""}held</span>
                <button class="icon-btn small" onclick={() => takeBack(q.id)} aria-label={q.chat === chatId ? "Take back into the composer" : "Edit or discard"}>{@render icon("x")}</button>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
      <!-- Item 780: a job's chat carries its approval card (or its mark). -->
      {#if client && chatId && sameHost && hasFeature(remote, "jobs")}
        {@const jc = client}
        <JobChatCard
          chat={chatId}
          where={projectName(chatProject)}
          load={async (c) => (await jc.jobs()).jobs.find((j) => j.chat === c) ?? null}
          send={(id, patch) => jc.jobPatch(id, patch)}
        />
      {/if}
      {#if readOnly}
        <div class="readonly">
          This chat is in <b>{projectName(chatProject)}</b>; the Mac has <b>{remote.project ?? "Unfiled"}</b> open. Read it here, or start a new chat in {projectName(chatProject)}.
          {#if !unaddressable}<button class="btn small" onclick={() => startNew(chatProject)}>New chat there</button>{/if}
        </div>
      {:else}
        {#if photos.length > 0}
          <div class="photos">
            {#each photos as p (p.id)}
              <div class="photo">
                {#if p.doc}
                  <span class="photo-file"><b>{badgeOf({ kind: "document", ...p.doc })}</b>{p.doc.name}</span>
                {:else}
                  <img src={p.url} alt="" use:viewable={{ label: "Photo" }} />
                {/if}
                <button class="photo-x" onclick={() => (photos = photos.filter((q) => q.id !== p.id))} aria-label="Remove the photo">{@render icon("x")}</button>
              </div>
            {/each}
          </div>
        {/if}
        <!-- Item 1292: what the next message tells this chat changed beside it, each with its ×. -->
        {#if chatId !== null}<PendingPhone {client} chat={chatId} project={sendProject} tick={rows.length + (liveHere ? 1 : 0)} />{/if}
        <div class="composer">
          {#if fil && chatId === null && rows.length === 0 && !liveHere}
            <!-- Item 1065, New chat 1: what the chat starts with, as chips on the box; each opens its row in the card above,
                 and a pick there flies down into its chip. -->
            {@const ncMode = modeOf(rail)}
            <div class="nc5-chips" role="group" aria-label="The new chat starts with">
              <button class="nc5-chip p2-g" class:open={ncOpen === "project"} data-nc-chip="project" onclick={() => (projects.length === 0 ? (sheet = "project") : (ncOpen = ncOpen === "project" ? null : "project"))}>
                <span class="p2-pdot {(newProject ?? activePid) === NO_PROJECT ? 'k-dim' : `p2-h${projectHue(newProject ?? activePid ?? '')}`}"></span><span>{projectName(newProject)}</span><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg>
              </button>
              <button class="nc5-chip p2-g" class:open={ncOpen === "model"} data-nc-chip="model" onclick={() => (ncOpen = ncOpen === "model" ? null : "model")}><span>{pillFull}</span><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg></button>
              {#if rail?.effort !== undefined}<button class="nc5-chip p2-g" class:open={ncOpen === "effort"} data-nc-chip="effort" onclick={() => (ncOpen = ncOpen === "effort" ? null : "effort")}><span>{rail.effort || "default"}</span><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg></button>{/if}
              {#if ncMode}<button class="nc5-chip p2-g" class:open={ncOpen === "mode"} data-nc-chip="mode" onclick={() => (ncOpen = ncOpen === "mode" ? null : "mode")}><span>{ncMode}</span><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg></button>{/if}
            </div>
          {/if}
          <input bind:this={picker} class="picker" type="file" accept={canFile ? "*/*" : "image/*"} multiple onchange={(e) => void addPhotos(e.currentTarget.files)} />
          {#if canPhoto}
            <button class="attach" onclick={() => picker?.click()} aria-label="Attach a photo">{@render icon("plus")}</button>
          {/if}
          {#if fil && !(chatId === null && rows.length === 0 && !liveHere)}
            <!-- Item 572: the model, as the desktop's composer shows it; opens Model and settings.
                 Item 1061: on the New chat page the STARTS WITH chips carry model and effort (mock 11). -->
            <button class="model-btn" onclick={openRail} aria-label="Model and settings — {pillFull}" title={pillFull}><span class="dot" class:ok={link === "online"} class:bad={link !== "online"}></span>{pillModel}<span class="caret" aria-hidden="true">▾</span></button>
            <!-- Item 1061: effort beside the model, as the mock's composer has it (it opens Model and settings, where effort is set). -->
            {#if rail?.effort}<button class="model-btn effort-btn" onclick={openRail} aria-label="Effort {rail.effort} — Model and settings">{rail.effort}</button>{/if}
          {/if}
          <textarea
            data-kept
            bind:this={box}
            use:promptBox={{ commands: true }}
            use:typedMathBox={{ key: `phone:${chatId ?? "new"}` }}
            rows="1"
            placeholder={chatId ? "Reply…" : fil ? "Ask anything…" : `Message ${projectName(newProject)}…`}
            bind:value={draft}
            oninput={typed}
            onpaste={pasteLinks}
            onkeydown={(e) => {
              // Item 648: inside a ``` block, a code editor's keys (Enter
              // keeps the indentation and never sends; ⌘Enter sends).
              if (takeBlockKey(e, box)) return;
              // A phone's Return is a new line; a hardware keyboard's
              // Return sends, as on the desktop.
              if (e.key === "Enter" && !e.shiftKey && !isImeKey(e) && !matchMedia("(pointer: coarse)").matches) {
                e.preventDefault();
                void sendNow();
              }
            }}
          ></textarea>
          <!-- Voice (item 246 wave 3B, its patch note): the orb, or keyboard
               dictation with auto-send; shown while the box is empty. -->
          <MicButton
            token={micToken}
            chat={chatId}
            {title}
            voice={remote.voice ?? null}
            {draft}
            {box}
            {still}
            keep={fil}
            send={() => void sendNow()}
            onkeep={(t) => setDraft(draft.trim() ? `${draft}\n${t}` : t)}
            reply={lastReply}
            approvals={pendingHere}
            onanswer={(req, decision) => void answer(req, decision)}
          />
          {#if fil && chatId && hasFeature(remote, "aside") && busyHere}
            <!-- Item 572 (f4-phone-390): Aside beside Stop while a turn runs. -->
            <button class="aside-btn" onclick={openAside}>Aside</button>
          {/if}
          {#if busyHere && link === "online" && !draft.trim()}
            <!-- Item 1048: Send and Stop tick (HapticOver, Keepsake E + F). -->
            <span class="p2-hwrap"><button class="send stop" onclick={stop} aria-label="Stop the turn">{@render icon("stop")}{#if fil}<span class="send-word">Stop</span>{/if}</button><HapticOver onpress={stop} label="Stop the turn" /></span>
          {:else}
            <span class="p2-hwrap"><button class="send" disabled={!draft.trim()} onclick={sendNow} aria-label={link === "online" && !remote.busy ? "Send" : `Hold until ${hostWord} is free`}>
              {@render icon("up")}{#if fil}<span class="send-word">{link === "online" && !remote.busy ? "Send" : "Hold"}</span>{/if}
            </button><HapticOver onpress={sendNow} disabled={!draft.trim()} label="Send" /></span>
          {/if}
        </div>
      {/if}
    </footer>

    <!-- Item 300 (A7, A8): the drawer stays in the page, painted, and slides
         as one layer: a finger moves it 1:1, letting go settles it. -->
    <div
      class="scrim drawer-scrim"
      class:shown={drawerShown}
      class:dragging={dragX !== null}
      class:still
      style:opacity={drawerOpenness}
      onclick={() => (drawer = false)}
      use:drag={{ ...drawerDrag, capture: true }}
      role="presentation"
    ></div>
    <nav
      class="drawer"
      class:dragging={dragX !== null}
      class:closed={!drawerShown}
      class:by-finger={drawerByFinger}
      class:still
      style:transform={dragX !== null ? `translate3d(${dragX}px, 0, 0)` : drawer ? "translate3d(0, 0, 0)" : null}
      bind:offsetWidth={drawerW}
      inert={!drawerShown}
      aria-label="Chats"
      aria-hidden={!drawerShown}
      use:drag={drawerDrag}
    >
        <!-- Item 1048 mock phone 5 (C2's tree): the drawer is projects → chats only; Home, Chats, Jobs and Search
             live in the dock. Every other place the old drawer listed is a chip here, so none is lost. -->
        <div class="drawer-head p2-drhead">
          <span class="drawer-title" use:drawerDecode={drawerShown}>Nightloom</span>
          <!-- Item 763 H8's way back to Home from a chat (the dock hides in a chat). -->
          <button class="p2-gi s36 p2-g drawer-home" class:on={home} onclick={() => openHome("home")} aria-label="Home" data-act="home"><P2Icon name="home" /></button>
          <button class="p2-gi s36 p2-g" onclick={() => (drawer = false)} aria-label="Close"><P2Icon name="x" /></button>
        </div>
        <div class="p2-chips p2-drchips" data-drawer-menu>
          {#if hasFeature(remote, "nightshift")}<button class="p2-chip p2-g k-ink" onclick={openNightshift}><span class="p2-pdot"></span>Nightshift</button>{/if}
          {#if hasFeature(remote, "notes")}<button class="p2-chip p2-g p2-h0" onclick={() => openNotes()}><span class="p2-pdot"></span>Notes</button>{/if}
          {#if hasFeature(remote, "dream")}<button class="p2-chip p2-g k-ink" onclick={() => startPass("dream")}><span class="p2-pdot"></span>Dream</button>{/if}
          {#if hasFeature(remote, "capture")}<button class="p2-chip p2-g p2-h2" onclick={() => startPass("capture")}><span class="p2-pdot"></span>Capture</button>{/if}
          {#if hasFeature(remote, "running")}<button class="p2-chip p2-g k-live" onclick={openRunning}><span class="p2-pdot"></span>Running</button>{/if}
          {#if projects.length > 0 || hasFeature(remote, "projects")}<button class="p2-chip p2-g" onclick={() => openProjects()}>Projects</button>{/if}
          <!-- Item 805: always offered; the sheet says where it cannot be filed. -->
          <button class="p2-chip p2-g" onclick={openFeedback}>Send feedback</button>
          <!-- Item 1050: always offered; on Safari the sheet says to add the page to the Home Screen first. -->
          <button class="p2-chip p2-g" data-act={NOTIFICATIONS_ROW.act} onclick={openPush}>{NOTIFICATIONS_ROW.label}</button>
        </div>
        <div class="drawer-list p2-tree" use:pull={{ where: "drawer", fn: pullDrawer }}>
          {#if pullWhere === "drawer" && (pullBy > 0 || refreshing)}
            <div class="pull">
              <span class="pull-pill" class:ready={pullBy >= PULL_AT} class:spin={refreshing} style:transform="translateY({refreshing ? PULL_AT * 0.6 : pullBy * 0.6}px)">
                {refreshing ? "Refreshing…" : pullBy >= PULL_AT ? "Release to refresh" : "Pull to refresh"}
              </span>
            </div>
          {/if}
          <!-- Item 1352 (13): busiest first, as the chips and the Projects page; empty projects last. -->
          {#each drawerGroups(tree) as g, gi (g.pid)}
            <div class="p2-tg" style:--d="{gi * 0.08}s">
              <div class="p2-tg-h">
                <span class="p2-pdot p2-tg-dot {g.pid === UNFILED ? 'k-dim' : `p2-h${g.hue}`}" aria-hidden="true"></span>
                <button class="p2-tg-name p2-rv p2-h{g.hue}" onclick={() => openProjects(g.pid === UNFILED ? null : g.pid)}>{g.name}</button>
                <span class="p2-cnt">{g.count}</span>
                <button class="p2-tg-new" onclick={() => newChatIn(g.pid)} aria-label={`New chat in ${g.name}`}><P2Icon name="plus" /></button>
              </div>
              {#each g.chats as r (r.pid + "/" + r.chat.id)}
                {@const here = r.chat.id === chatId && (chatProject ?? activePid) === r.pid}
                {@const live = (r.pid === activePid && r.chat.id === remote.active_chat && remote.busy) || runningIds.has(r.chat.id)}
                <button class="p2-tg-row" class:here onclick={() => openChat(r.chat.id, r.pid || null)} data-fly={r.chat.id}>
                  <span class={live ? "p2-shim" : ""}>{#if r.chat.started_by}<span class="by-home" role="img" aria-label={`Started from outside Nightloom by ${r.chat.started_by}`} title={`Started from outside Nightloom by ${r.chat.started_by}`} data-by-door>↗</span>{" "}{/if}{#if byHome.has(r.chat.id)}<span class="by-home" role="img" aria-label={BY_HOME_TIP} title={BY_HOME_TIP} data-by-home>⌂</span>{" "}{/if}{r.chat.label}</span>
                  {#if live}<span class="live-dot run"></span>{:else}<span class="p2-ts">{relWhen(chatWhen(r.chat), Date.now())}</span>{/if}
                </button>
              {/each}
              {#if g.count > g.chats.length}
                <button class="p2-tg-row p2-tg-more" onclick={() => openProjects(g.pid === UNFILED ? null : g.pid)}>{g.count - g.chats.length} more</button>
              {/if}
            </div>
          {:else}
            <p class="empty">{recentsRead ? "No chats yet." : "Loading…"}</p>
          {/each}
        </div>
        <UsageLine {usage} />
        <div class="drawer-foot">
          <span class="dot" class:ok={link === "online"} class:bad={link !== "online"}></span>
          {link === "online" && fil && active === "mac" ? `Mac online${remote.engine ? ` · ${remote.engine === "claude-code" ? "Claude Code" : remote.engine === "codex" ? "ChatGPT" : remote.engine === "gemini" ? "Gemini" : remote.engine}` : ""}` : link === "online" ? `${whereLine(active, true, tried, hosts)}${remote.engine ? ` · ${remote.engine === "claude-code" ? "Claude Code" : remote.engine === "codex" ? "ChatGPT" : remote.engine === "gemini" ? "Gemini" : remote.engine}` : ""}` : status}
        </div>
      </nav>

    {#if projectsView}
      {#if projectsView.page === null}
        <!-- Item 1065: the full-screen pages push in from the right on a spring and slide back out. -->
        <div class="p2-pagefx" style:z-index="20" in:pagePush|global out:pagePush|global={{ out: true }}>
        <ProjectsSheet
          projects={projectSummaries(projects, chatsBy)}
          canNew={hasFeature(remote, "projects")}
          onopen={(id) => (projectsView = { page: id })}
          onnew={() => ((projectsView = null), openNewProject())}
          onclose={() => (projectsView = null)}
        />
        </div>
      {:else}
        {@const pid = projectsView.page}
        {@const p = projects.find((x) => x.id === pid)}
        {#key pid}
          <div class="p2-pagefx" style:z-index="21" in:pagePush|global out:pagePush|global={{ out: true }}>
          <ProjectPage
            id={pid}
            name={p?.name ?? "Project"}
            chats={chatsBy[pid] ?? null}
            {runningIds}
            here={chatProject === pid || (chatProject === null && activePid === pid) ? chatId : null}
            instructions={hasFeature(remote, "notes") && (pid === activePid || hasFeature(remote, "notes_project")) ? () => {
                    // Read before the page closes: `pid` is derived from `projectsView`.
                    const id = pid;
                    projectsView = null;
                    openNotes({ scope: "instructions", name: "AGENTS.md" }, id);
                  } : null}
            onrename={projectOps?.renameProject ? (name) => renameProject(pid, name) : null}
            onforget={projectOps?.forgetProject ? () => forgetProject(pid) : null}
            onchat={(id) => openProjectChat(id, pid)}
            onnew={() => newChatIn(pid)}
            onback={() => (projectsView = { page: null })}
          />
          </div>
        {/key}
      {/if}
    {/if}

    {#if contextOn && chatId && chatClient}
      {#key chatId}
        <div class="p2-pagefx" style:z-index="20" in:pagePush|global out:pagePush|global={{ out: true }}>
        <ContextSheet
          api={chatClient}
          chat={chatId}
          project={chatProject}
          {title}
          engine={remote.engine}
          busy={busyHere}
          canLayers={hasFeature(remote, "layers")}
          host={remote.host}
          onclose={() => (contextOn = false)}
          onlimit={(n) => (ctxLimits = { ...ctxLimits, [chatId!]: n })}
          used={ctxLine.used !== null ? { tokens: ctxLine.used, estimated: !!ctxLine.estimated } : null}
          limit={ctxLimit}
        />
        </div>
      {/key}
    {/if}

    {#if sheet}
      <div class="scrim" transition:fade={{ duration: motion(200) }} onclick={closeSheet} role="presentation"></div>
      <div
        class="sheet"
        bind:this={sheetEl}
        class:tall={sheetTall}
        class:dragging={sheetDy !== 0}
        style:transform={sheetDy ? `translateY(${sheetDy}px)` : null}
        transition:fly={{ y: 400, duration: motion(300), easing: cubicOut, opacity: 1 }}
        use:fitVisual
        role="dialog"
        aria-modal="true"
      >
        <!-- Wave 2C: drag the grabber down to dismiss (drafts are kept). -->
        <div class="grab" use:drag={sheetDrag}><div class="grabber"></div></div>
        {#if sheet === "chat"}
          <div class="sheet-title">{title}</div>
          <div class="sheet-sub">{chatSheetSub(projectName(chatProject), currentChat ? currentChat.user_turns : null, currentChat ? shortWhen(chatWhen(currentChat)) : null)}</div>
          <ChatMenu
            {icon}
            {readOnly}
            {canAct}
            {busyHere}
            blocked={actBlocked}
            newLabel={["No project", "Unfiled"].includes(projectName(chatProject)) ? "New chat" : `New chat in ${projectName(chatProject)}`}
            macRow={remote.host !== "serve"}
            macDisabled={remote.busy && chatId !== remote.active_chat}
            aside={hasFeature(remote, "aside")}
            asideTag={chatId && asides[chatId]?.state === "asking" ? "answering" : chatId && asides[chatId] ? "answered" : null}
            council={hasFeature(remote, "council")}
            kind={currentChat?.kind}
            compact={opOk("compact")}
            compacting={compactBusy}
            compactWaits={compactWaitsHere}
            compactArmed={!!chatId && !!compactArmed[chatId]}
            engine={remote.engine}
            compactLine={remote.engine === "claude-code" ? liveCompactLine(events) : null}
            onuncompact={uncompactChat}
            {autoNever}
            {autoFloor}
            {autoOn}
            onautonever={flipAutoNever}
            context={hasFeature(remote, "context")}
            chapters={chapterList.length}
            onchapters={openChapters}
            onrail={openRail}
            onrename={beginRename}
            onmac={openOnMac}
            onnew={() => startNew(chatProject)}
            onaside={openAside}
            oncouncil={openCouncil}
            oncontinue={continueTurn}
            onkind={switchKind}
            oncompact={() => (compactWaitsHere && chatId && compactArmed[chatId] ? void compactChat() : (sheet = "compact"))}
            oncontext={() => (closeSheet(), (contextOn = true))}
            onrules={openRules}
            onstop={stop}
            ondelete={() => (sheet = "delete")}
          />
          {#if error}<p class="sheet-note bad">{error}</p>{:else if actBlocked && canAct}<p class="sheet-note">{actBlocked}</p>{/if}
        {:else if sheet === "chapters"}
          <!-- Item 799 (2026-11-23): the chat's contents; renaming and removing stay the Mac's (blocker 2145). -->
          <div class="sheet-title">Contents</div>
          <div class="sheet-sub">{chapterList.length} {chapterList.length === 1 ? "chapter" : "chapters"} · tap one to go there</div>
          <div class="menu chapter-menu">
            <button data-chapter-go="start" onclick={() => jumpToChapter(null)}>
              <span class="cm-kind">Start</span><span class="grow cm-name">{title}</span>
            </button>
            {#each chapterList as c, i (c.key)}
              <button data-chapter-go={c.key} class:here={chapterHere === i} aria-current={chapterHere === i ? "location" : undefined} onclick={() => jumpToChapter(c.key)}>
                <span class="cm-kind">{KIND_WORD[c.kind] ?? "Chapter"}</span><span class="grow cm-name">{c.shown}</span>
              </button>
            {/each}
          </div>
        {:else if sheet === "rename"}
          <div class="sheet-title">Rename chat</div>
          <!-- svelte-ignore a11y_autofocus -->
          <input type="text" bind:value={renameText} autofocus onfocus={(e) => e.currentTarget.select()} onkeydown={(e) => e.key === "Enter" && void saveRename()} />
          <div class="actions end">
            <button class="btn" onclick={() => (sheet = "chat")}>Cancel</button>
            <button class="btn accent" disabled={!renameText.trim()} onclick={saveRename}>Save</button>
          </div>
        {:else if sheet === "compact"}
          <div class="sheet-title">Compact “{title}”?</div>
          <p class="sheet-note">{remote.engine === "claude-code" ? "Sonnet writes a summary of the chat (a minute or two); the next message starts from it, and every earlier turn stays searchable in its record. Nothing is deleted; the Mac can go back to the full chat." : "The Mac summarises the earlier turns for the model, as its own Compact does; the log keeps every message."}</p>
          <div class="actions end">
            <button class="btn" onclick={() => (sheet = "chat")}>Cancel</button>
            <button class="btn accent" data-act="compact-go" disabled={!!actBlocked && !compactWaitsHere} onclick={compactChat}>{compactWaitsHere ? "Compact when it ends" : "Compact"}</button>
          </div>
        {:else if sheet === "delete"}
          <div class="sheet-title">Delete “{title}”?</div>
          <p class="sheet-note">It moves to the trash; Restore brings it back.</p>
          <div class="actions end">
            <button class="btn" onclick={() => (sheet = "chat")}>Cancel</button>
            <button class="btn danger" onclick={deleteChat}>Move to trash</button>
          </div>
        {:else if sheet === "message" && menuOn && chatId}
          {@const target = rowTarget(events, menuOn.row)}
          <MessageMenu
            listen={client ? client.listenSource() : undefined}
            chat={chatId}
            row={menuOn.row}
            part={menuOn.part}
            tool={menuOn.tool}
            rewind={target.rewind}
            fork={target.fork}
            {canAct}
            host={(chatState ?? remote).host}
            checkpoint={opOk("checkpoint")}
            blocked={actBlocked}
            problem={error}
            onact={(actions, label, starts) => menuAct(actions, label, starts)}
            oncopy={copy}
            onwhole={() => menuOn && (menuOn = { row: menuOn.row, part: null, tool: null })}
            onclose={() => ((sheet = null), (menuOn = null))}
          />
        {:else if sheet === "dials"}
          <PlanDials
            figures={dialFigures}
            variant="sheet"
            itemise={chatId && hasFeature(remote, "context")
              ? {
                  label: "Itemise",
                  onclick: () => {
                    closeSheet();
                    contextOn = true;
                  },
                }
              : null}
          />
        {:else if sheet === "rail"}
          <RailSheet {rail} problem={railProblem} busy={remote.busy} onpatch={patchRail} />
          <!-- Item 739: this phone's notifications, under its look. -->
          <PushRow hosts={pushHosts} />
          <!-- Item 1048 mock phone 12: this phone's Haptics, and Home's sources (moved here from Home). -->
          <div class="p2-rc p2-g p2-set">
            <HapticTap class="p2-r" label="Haptics" on={haptics} onpress={flipHaptics}>
              <span class="p2-rb"><b>Haptics</b><small>A tick on Send, Stop, Allow, Deny, New chat and the dock · iPhone and Android</small></span>
              <span class="p2-sw" class:on={haptics}><i></i></span>
            </HapticTap>
          </div>
          {#if client}
            <div class="p2-eb">Home on this Mac</div>
            <HomeSources {client} />
          {/if}
        {:else if sheet === PUSH_SHEET}
          <PushRow hosts={pushHosts} />
        {:else if sheet === "notes" && client}
          <NotesSheet {client} where={hostName(active ?? "mac")} host={remote.host} available={hasFeature(remote, "notes")} start={notesStart} onnote={note} ontall={(t) => (sheetTall = t)} project={notesPid} projectLabel={notesPid === null ? null : notesPid === NO_PROJECT ? "No project" : (projects.find((x) => x.id === notesPid)?.name ?? null)} resume={notesResume} onview={(v) => (notesPlace = v)} />
        {:else if sheet === "feedback" && client}
          <FeedbackSheet {client} available={hasFeature(remote, "feedback")} imagesOk={hasFeature(remote, "feedback_images")} host={remote.host} chat={chatId} chatTitle={chatId ? title : null} project={projects.find((x) => x.id === chatProject)?.name ?? null} onnote={note} />
        {:else if sheet === "nightshift" && client}
          <NightshiftSheet {client} host={remote.host} available={hasFeature(remote, "nightshift")} onnote={note} ontall={(t) => (sheetTall = t)} />
        {:else if sheet === "aside" && chatId}
          <AsideSheet
            chat={chatId}
            {title}
            available={hasFeature(remote, "aside")}
            media={canMedia}
            host={remote.host}
            load={lineLoad}
            waitHost={lineHost}
            aside={asides[chatId] ?? null}
            past={asidePast}
            problem={asideProblem}
            cache={warmUntil == null ? null : (cacheText ?? "cold")}
            price={asideChip?.price ?? null}
            carry={asideCarry}
            updates={asideUpdates}
            onask={askAside}
            onstop={stopAside}
            batches={batchAsides}
            onbatchstop={stopBatchHere}
            oncopy={copy}
            {toolBox}
            waitCard={asideCard}
            stopOnCard={!!asideBg}
            {sentChips}
            {gsheetCards}
            changes={changesRow}
            replyHead={fil ? replyHead : undefined}
            model={lastModel}
            limitCard={asideLimitCard}
            budget={heldHere ? asideBudget : undefined}
            {ctxLimit}
          >
            {#snippet pending()}<PendingPhone {client} chat={chatId} project={sendProject} aside="next" tick={(asides[chatId ?? ""]?.answer?.length ?? 0) > 0 ? 1 : 0} />{/snippet}
          </AsideSheet>
        {:else if sheet === "rules"}
          {@const key = chatId ?? ""}
          {@const via = sameHost ? client : chatClient}
          {#key key}
            <RulesSheet
              title={chatId ? title : null}
              where={hostWord}
              missing={!via
                ? `${HostWord} is unreachable.`
                : hasFeature(chatState ?? remote, "rules")
                  ? null
                  : missingSentence((chatState ?? remote).host, "This Mac's Nightloom is older than the phone page: update it to see and change approval rules from here.")}
              load={() => via!.rules(chatId, chatProject)}
              save={(edit) => via!.editRules(chatId, chatProject, edit)}
              form={ruleForms[key] ?? null}
              onform={(f) => (ruleForms = { ...ruleForms, [key]: f })}
            />
          {/key}
        {:else if sheet === "changes" && changesKey}
          {@const key = changesKey}
          <ChangesSheet
            files={changesFiles}
            at={changesAt[key] ?? 0}
            all={new Set(changesAll[key] ?? [])}
            onpage={(i) => (changesAt = { ...changesAt, [key]: i })}
            onall={(path) => (changesAll = { ...changesAll, [key]: [...(changesAll[key] ?? []), path] })}
          />
        {:else if sheet === "council"}
          <CouncilSheet
            available={hasFeature(remote, "council") && chatId !== null}
            host={remote.host}
            initial={rail?.council ?? null}
            text={draft}
            blocked={link !== "online" ? `${HostWord} is unreachable.` : busyHere ? "A turn is running in this chat — wait for it to end." : null}
            problem={councilProblem}
            onsend={sendCouncil}
          />
        {:else if sheet === "newproject"}
          <div class="sheet-title">New project</div>
          <p class="sheet-note">Made in {hostWord}'s projects folder.{remote.host !== "serve" ? " A different folder is chosen on the Mac." : ""}</p>
          <input
            type="text"
            placeholder="Name"
            data-kept
            bind:value={projName}
            oninput={() => saveDraft("newproject:name", projName)}
            onkeydown={(e) => e.key === "Enter" && void createProject()}
          />
          <textarea
            class="proj-inst"
            data-kept
            rows="4"
            placeholder="Instructions for its chats (optional)"
            bind:value={projInstructions}
            oninput={() => saveDraft("newproject:instructions", projInstructions)}
          ></textarea>
          {#if projProblem}<p class="sheet-note bad">{projProblem}</p>{/if}
          <div class="actions end">
            <button class="btn" onclick={closeSheet}>Cancel</button>
            <button class="btn accent" disabled={!projName.trim() || projBusy} onclick={createProject}>Create</button>
          </div>
        {:else if sheet === "hosts"}
          <Hosts
            mode="sheet"
            {hosts}
            {active}
            {link}
            {tried}
            {origin}
            onpair={(role, entry) => pairHost(role, entry)}
            onforget={forgetRole}
            onretry={() => {
              sheet = null;
              retry();
            }}
          />
          <!-- Item 334: off his normal flow — a quiet link, not a button. -->
          <button class="speech-link" data-act="speech-test" onclick={() => ((sheet = "speech"), (sheetTall = true))}>Speech test</button>
        {:else if sheet === "speech"}
          <SpeechTest onclose={closeSheet} />
        {:else if sheet === "jobs" && client}
          <JobsSheet
            api={client}
            prefill={jobPrefill}
            project={(chatProject ?? activePid) || null}
            projectName={projects.find((p) => p.id === ((chatProject ?? activePid) || null))?.name ?? null}
            fromChat={chatId}
            engine={chatId ? chatEngineOf(events, remote.engine) : null}
            where={hostName(active ?? "mac")}
            onmade={() => setDraft("")}
            onopen={(id, project) => ((sheet = null), void openChat(id, project ?? projectOf(id)))}
          />
        {:else if sheet === "running"}
          <RunningSheet
            {running}
            {projects}
            here={(chatProject ?? activePid) || null}
            problem={runningProblem}
            onrefresh={refreshRunning}
            where={hostName(active ?? "mac")}
            onopen={(id, project) => ((sheet = null), void openChat(id, project ?? projectOf(id)))}
          />
        {:else}
          <div class="sheet-title">Start the chat in</div>
          <div class="menu">
            {#each projects as p (p.id)}
              <button onclick={() => chooseProject(p.id)}>
                <span class="grow">{p.name}</span>
                {#if (newProject ?? activePid) === p.id}{@render icon("check")}{/if}
              </button>
            {:else}
              <p class="empty">Only the open project ({remote.project ?? "Unfiled"}) is known.</p>
            {/each}
          </div>
          {#if newProject}<p class="sheet-note">The chat starts in {projectName(newProject)}.</p>{/if}
        {/if}
      </div>
    {/if}
  {/if}
</div>

<style>
  /* The desktop's palette A (app.css), and a light counterpart for a phone
     in light mode (item 246, blocker 577's default). Wave 3 B2: the
     desktop's chosen palette (`/api/state.palette`) as `data-palette`, its
     dark tokens as app.css has them and a light counterpart of each; the
     phone's own light/dark decides which, as `data-scheme` (set from
     `prefers-color-scheme` in onMount — one attribute, so a palette's
     light block need not repeat inside a media query). */
  :global(:root) {
    --paper: #1b1916;
    --sheet: #232019;
    --well: #2c2822;
    --ink: #ece7dc;
    --ink2: #c9c2b3;
    --dim: #8d8676;
    --line: #332e27;
    --line2: #4a443a;
    --accent: #e0a458;
    --accent-ink: #f0c27a;
    --accent-soft: #3a2d1c;
    --on-accent: #1b1916;
    --done: #7cc48a;
    --failed: #e57373;
    --live: #7fb3f0;
    --bubble: color-mix(in srgb, var(--sheet) 88%, var(--ink));
    --scrim: rgba(0, 0, 0, 0.5);
    --sans: "IBM Plex Sans", -apple-system, system-ui, sans-serif;
    --mono: "IBM Plex Mono", ui-monospace, Menlo, monospace;
    --ease: cubic-bezier(0.32, 0.72, 0, 1);
    color-scheme: dark;
  }
  /* B–D dark: app.css's surfaces and accent; status colours are shared. */
  :global(:root[data-palette="B"]) {
    --paper: #15181d;
    --sheet: #1c2027;
    --well: #252a33;
    --ink: #e6e9ee;
    --ink2: #c0c6cf;
    --dim: #7f8794;
    --line: #2a3039;
    --line2: #3c434e;
    --accent: #d38b5d;
    --accent-ink: #e8a87c;
    --accent-soft: #3a2a1f;
    --on-accent: #15181d;
  }
  :global(:root[data-palette="C"]) {
    --paper: #131313;
    --sheet: #1b1b1b;
    --well: #242424;
    --ink: #e9e9e6;
    --ink2: #bebebb;
    --dim: #7e7e7a;
    --line: #2b2b2b;
    --line2: #3e3e3e;
    --accent: #5fc4c0;
    --accent-ink: #8fdcd8;
    --accent-soft: #193233;
    --on-accent: #131313;
  }
  :global(:root[data-palette="D"]) {
    --paper: #1a1412;
    --sheet: #221a17;
    --well: #2c2320;
    --ink: #f0e6dc;
    --ink2: #cbbfb3;
    --dim: #9a8b80;
    --line: #352a26;
    --line2: #4a3b35;
    --accent: #d4a24c;
    --accent-ink: #e8bd6e;
    --accent-soft: #3c2e17;
    --on-accent: #1a1412;
  }
  :global(:root[data-scheme="light"]) {
    --paper: #f6f2ea;
    --sheet: #fffdf8;
    --well: #ece6da;
    --ink: #2a251d;
    --ink2: #4a4337;
    --dim: #857d6e;
    --line: #e3dccd;
    --line2: #cfc6b4;
    --accent: #b8762a;
    --accent-ink: #9a5f1c;
    --accent-soft: #f3e3cc;
    --on-accent: #fffdf8;
    --done: #3f8f50;
    --failed: #c0453f;
    --live: #3b78c4;
    --bubble: color-mix(in srgb, var(--paper) 80%, var(--ink) 8%);
    --scrim: rgba(40, 30, 20, 0.28);
    color-scheme: light;
  }
  /* Light counterparts (inferred, after 577's A: paper and ink stay warm-
     neutral per palette, the accent darkened to read on paper). */
  :global(:root[data-scheme="light"][data-palette="B"]) {
    --paper: #f3f5f8;
    --sheet: #fcfdfe;
    --well: #e6eaf0;
    --ink: #1f242c;
    --ink2: #3e4652;
    --dim: #6f7885;
    --line: #dde2e9;
    --line2: #c5ccd6;
    --accent: #b0663a;
    --accent-ink: #934f28;
    --accent-soft: #f2e1d5;
    --on-accent: #fcfdfe;
    --bubble: color-mix(in srgb, var(--paper) 80%, var(--ink) 8%);
  }
  :global(:root[data-scheme="light"][data-palette="C"]) {
    --paper: #f5f5f3;
    --sheet: #fdfdfc;
    --well: #e8e8e5;
    --ink: #1f1f1e;
    --ink2: #40403e;
    --dim: #767673;
    --line: #e0e0dc;
    --line2: #c9c9c4;
    --accent: #23807c;
    --accent-ink: #1a6662;
    --accent-soft: #d6ecea;
    --on-accent: #fdfdfc;
    --bubble: color-mix(in srgb, var(--paper) 80%, var(--ink) 8%);
  }
  :global(:root[data-scheme="light"][data-palette="D"]) {
    --paper: #f7f0e8;
    --sheet: #fffaf4;
    --well: #ece2d6;
    --ink: #2b211d;
    --ink2: #4d4039;
    --dim: #87786d;
    --line: #e6dacd;
    --line2: #d2c3b3;
    --accent: #a87a22;
    --accent-ink: #8a6219;
    --accent-soft: #f3e6c9;
    --on-accent: #fffaf4;
    --bubble: color-mix(in srgb, var(--paper) 80%, var(--ink) 8%);
  }
  :global(html, body) {
    margin: 0;
    height: 100%;
    background: var(--paper);
    color: var(--ink);
    font: 16px/1.5 var(--sans);
    -webkit-text-size-adjust: 100%;
    -webkit-tap-highlight-color: transparent;
    overscroll-behavior: none;
    /* The page never scrolls sideways (his report, 2026-09-18): anything
       wider than the screen scrolls inside its own box, and the body clips
       the rest. */
    width: 100%;
    overflow-x: hidden;
  }
  :global(*) {
    box-sizing: border-box;
  }
  .ico {
    width: 22px;
    height: 22px;
    stroke: currentColor;
    fill: none;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
    flex: none;
  }
  /* Item 1349: above Home's layer (6), under the drawer's scrim (10) and the drawer (11); 0 tall off iOS. */
  .p2-edgecap {
    position: fixed;
    top: 0;
    left: 0;
    right: 0;
    height: env(safe-area-inset-top, 0px);
    background: var(--paper);
    z-index: 9;
    pointer-events: none;
  }
  .page {
    display: flex;
    flex-direction: column;
    /* 300 A15: sized and placed to the visible part of the screen
       (viewport.ts sets --vvh/--vvtop), so the keyboard never pans the
       header off; without the variables, the screen's height as before. */
    position: fixed;
    left: 0;
    right: 0;
    top: var(--vvtop, 0px);
    height: var(--vvh, 100dvh);
    width: 100%;
    overflow: hidden;
    padding-top: env(safe-area-inset-top, 0px);
    padding-left: env(safe-area-inset-left, 0px);
    padding-right: env(safe-area-inset-right, 0px);
  }
  /* Item 1074: a reset at no weight (`:where`). Scoped as a bare `button`
     it outranked every shared class (`.nc5-chip`, `.p2-bt`, …), so the
     composer's chips and the like drew in this page's 16px Sans and its
     text colour instead of the mock's 12px Mono. */
  :where(button) {
    font: inherit;
    color: inherit;
  }

  /* ---- the gate ---- */
  .gate {
    margin: auto 0;
    padding: 32px 24px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .gate-mark {
    width: 52px;
    height: 52px;
    border-radius: 16px;
    background: var(--accent-soft);
    color: var(--accent-ink);
    display: grid;
    place-items: center;
    font-weight: 600;
    font-size: 24px;
  }
  .gate h1 {
    font-size: 26px;
    font-weight: 600;
    margin: 4px 0 0;
  }
  .gate p {
    color: var(--ink2);
    margin: 0 0 8px;
  }

  /* ---- the top bar ---- */
  .top {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 4px 6px;
    min-height: 56px;
    border-bottom: 1px solid var(--line);
    background: color-mix(in srgb, var(--paper) 88%, transparent);
    -webkit-backdrop-filter: saturate(1.3) blur(14px);
    backdrop-filter: saturate(1.3) blur(14px);
    position: relative;
    z-index: 2;
  }
  .icon-btn {
    all: unset;
    width: 44px;
    height: 44px;
    display: grid;
    place-items: center;
    border-radius: 12px;
    color: var(--ink2);
    cursor: pointer;
    flex: none;
    transition: background 0.15s;
  }
  .icon-btn:active {
    background: var(--well);
  }
  .icon-btn.small {
    width: 36px;
    height: 36px;
  }
  .icon-btn.small .ico {
    width: 18px;
    height: 18px;
  }
  .title-btn {
    all: unset;
    flex: 1;
    min-width: 0;
    min-height: 44px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    align-items: center;
    text-align: center;
    padding: 0 4px;
    cursor: pointer;
    border-radius: 12px;
  }
  .title-btn:active {
    background: var(--well);
  }
  .title {
    font-weight: 600;
    font-size: 16px;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* 300 A35: a flex row cannot ellipsize its bare text; this span can. */
  .sub-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: 12px;
    color: var(--dim);
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--dim);
    flex: none;
  }
  .dot.ok {
    background: var(--done);
  }
  .dot.run {
    background: var(--live);
    animation: pulse 1.2s infinite;
  }
  .dot.bad {
    background: var(--failed);
  }

  /* ---- bars ---- */
  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px 8px 16px;
    font-size: 14px;
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  .bar span {
    flex: 1;
  }
  .bar.bad {
    background: color-mix(in srgb, var(--failed) 16%, var(--paper));
    color: var(--failed);
  }
  /* Item 300 (A14): the plain line, the host's sentence behind a tap. */
  .bar .bar-detail {
    display: block;
    margin-top: 4px;
    font-size: 12px;
    opacity: 0.8;
    overflow-wrap: anywhere;
  }
  .detail-btn {
    margin-left: 6px;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 13px;
    text-decoration: underline;
  }

  /* ---- the transcript ---- */
  .chat {
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden;
    -webkit-overflow-scrolling: touch;
    padding: 16px 16px 24px;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .hello {
    margin: auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    text-align: center;
    padding-bottom: 8vh;
  }
  .hello-title {
    font-size: 22px;
    font-weight: 600;
  }
  .hello-note {
    color: var(--dim);
    font-size: 14px;
    margin: 0;
  }
  .chip {
    all: unset;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-height: 40px;
    padding: 0 10px 0 14px;
    border-radius: 999px;
    background: var(--sheet);
    border: 1px solid var(--line);
    color: var(--ink2);
    font-size: 14px;
    cursor: pointer;
  }
  .chip b {
    color: var(--ink);
    font-weight: 600;
  }
  .chip .ico {
    width: 16px;
    height: 16px;
    transform: rotate(90deg);
  }
  .turn {
    max-width: 100%;
    /* A flex item's default `min-width: auto` lets a wide child (a code
       block) push the column past the screen; zero lets it shrink. */
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .turn.enter {
    animation: rise 0.28s var(--ease) both;
  }
  .turn.user {
    align-self: flex-end;
    max-width: 86%;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 3px;
  }
  .bubble {
    /* The desktop's rounded, borderless tint (backlog 126). */
    background: var(--bubble);
    border-radius: 20px;
    padding: 10px 16px;
    font-size: 15.5px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  /* A file a reply sent (backlog 343): the attachment chip, tapped to
     fetch it. */
  /* Item 742: the reply's Changes row — a chip like a sent file's. */
  .changes-row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    max-width: 100%;
    min-width: 0;
    margin: 6px 0 2px;
    padding: 9px 12px;
    border: 1px solid var(--line2, var(--line));
    border-radius: 10px;
    background: var(--sheet, var(--bg));
    color: var(--ink);
    font: inherit;
    font-size: 14px;
    text-align: left;
  }
  .changes-word {
    font-weight: 600;
    flex: none;
  }
  .changes-sum {
    color: var(--dim);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .changes-row .spacer {
    flex: 1;
  }
  .sent-files {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    margin: 6px 0 2px;
  }
  .sent-file {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    max-width: 100%;
    min-width: 0;
    padding: 8px 12px;
    border: 1px solid var(--line2, var(--line));
    border-radius: 10px;
    background: var(--sheet, var(--bg));
    color: var(--ink);
    font: inherit;
    text-align: left;
  }
  .sent-file:disabled {
    opacity: 0.6;
  }
  .sent-ext {
    flex: none;
    font-family: var(--mono, monospace);
    font-size: 10px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--bg);
    background: var(--dim);
    border-radius: 4px;
    padding: 2px 5px;
  }
  .sent-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .sent-name,
  .sent-sub {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sent-sub {
    font-size: 12px;
    color: var(--dim);
  }
  .stamp {
    font-size: 11px;
    color: var(--dim);
    padding-right: 6px;
  }
  .turn.reply {
    align-self: stretch;
    font-size: 16px;
  }
  /* Item 1311: his message the turn took, inside the live reply, at the right edge as his own sit. */
  .turn.reply .turn.user.joined {
    width: fit-content;
    margin: 10px 0 10px auto;
    font-size: 15.5px;
  }
  /* Item 1311: waiting for the running turn — the Mac's waiting bubble's dim and dashed edge. */
  .turn.user.mid-wait .bubble {
    opacity: 0.55;
    filter: saturate(0.5);
    border: 1px dashed var(--line2, var(--line));
  }
  /* Item 842: a chapter's divider, as the Mac's ChapterRule draws it: a thin
     rule, the kind word small and upper-case in mono, the name; Classic in sans. */
  .chapter-line {
    align-self: stretch;
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 10px 0 2px;
    min-width: 0;
  }
  .cl-rule {
    flex: 1;
    min-width: 16px;
    height: 1px;
    background: var(--line2);
  }
  .cl-label {
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--ink2);
    min-width: 0;
    max-width: calc(100% - 52px);
    /* The phone is narrow: a long name takes two lines, centred, then is cut. */
    text-align: center;
    line-height: 1.45;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .cl-kind {
    font-size: 10.5px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--dim);
    margin-right: 8px;
  }
  :global(:root[data-layout="classic"]) .cl-label {
    font-family: var(--sans);
    font-size: 12.5px;
  }
  :global(:root[data-layout="classic"]) .cl-kind {
    font-size: 11.5px;
    letter-spacing: 0;
    text-transform: none;
  }
  .turn.note {
    align-self: center;
    font-size: 12px;
    color: var(--dim);
    font-style: italic;
  }
  /* Item 474: the retry line, as the Mac's RetryLine.svelte. */
  .retry-line {
    display: flex;
    align-items: baseline;
    gap: 8px;
    font-size: 13px;
    line-height: 1.5;
    color: var(--accent-ink);
  }
  .retry-line .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
    transform: translateY(-1px);
    animation: retry-pulse 1.4s ease-in-out infinite;
  }
  .retry-line.stopping {
    color: var(--dim);
  }
  .retry-line.stopping .dot {
    background: var(--dim);
    animation: none;
  }
  @keyframes retry-pulse {
    50% {
      opacity: 0.35;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .retry-line .dot {
      animation: none;
    }
  }
  .thinking {
    display: inline-flex;
    gap: 5px;
    padding: 6px 0;
  }
  .thinking i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--dim);
    animation: bounce 1.2s infinite ease-in-out;
  }
  .thinking i:nth-child(2) {
    animation-delay: 0.15s;
  }
  .thinking i:nth-child(3) {
    animation-delay: 0.3s;
  }
  .tools {
    all: unset;
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 10px;
    padding: 10px 12px;
    border-radius: 14px;
    background: var(--sheet);
    border: 1px solid var(--line);
    font-size: 13px;
    color: var(--ink2);
    box-sizing: border-box;
    width: 100%;
  }
  .tools-folded {
    flex-direction: row;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    cursor: pointer;
  }
  .tools-folded .ico {
    width: 16px;
    height: 16px;
    color: var(--dim);
  }
  .tools-toggle {
    all: unset;
    align-self: flex-start;
    color: var(--accent-ink);
    font-size: 13px;
    padding: 8px 0 0;
    cursor: pointer;
  }
  .spacer {
    flex: 1;
  }
  .tool {
    display: flex;
    gap: 8px;
    align-items: baseline;
    white-space: nowrap;
    overflow: hidden;
  }
  .tool-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--line2);
    flex: none;
    align-self: center;
  }
  .tool-dot.ok {
    background: var(--done);
  }
  .tool-dot.bad {
    background: var(--failed);
  }
  .tool-dot.run {
    background: var(--live);
    animation: pulse 1.2s infinite;
  }
  .tool-name {
    font-weight: 600;
    flex: none;
    color: var(--ink);
  }
  .tool-sum {
    overflow: hidden;
    text-overflow: ellipsis;
    font-family: var(--mono);
    font-size: 12px;
    color: var(--dim);
  }
  /* 300 A1: an Agent card's subagent steps, folded; tap to open. */
  .steps-toggle {
    all: unset;
    margin-left: auto;
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 2px;
    min-height: 32px;
    padding: 0 2px 0 8px;
    color: var(--accent-ink);
    font-size: 12px;
    cursor: pointer;
  }
  .steps-toggle .ico {
    width: 14px;
    height: 14px;
    transition: transform 0.15s;
  }
  .steps-toggle[aria-expanded="true"] .ico {
    transform: rotate(90deg);
  }
  .steps {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 4px 0 6px 10px;
    border-left: 2px solid var(--line2);
    font-size: 12px;
    min-width: 0;
  }
  .step-call,
  .step-out {
    font-family: var(--mono);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .step-call b {
    font-family: var(--sans);
    color: var(--ink);
  }
  .step-out {
    color: var(--dim);
  }
  .step-said {
    color: var(--ink2);
    overflow-wrap: break-word;
  }
  .md :global(p) {
    margin: 0 0 0.7em;
  }
  .md :global(p:last-child) {
    margin-bottom: 0;
  }
  .md :global(h1),
  .md :global(h2),
  .md :global(h3) {
    font-size: 1.08em;
    font-weight: 600;
    margin: 1em 0 0.4em;
  }
  .md :global(a) {
    color: var(--accent-ink);
  }
  .md :global(table) {
    display: block;
    max-width: 100%;
    overflow-x: auto;
    border-collapse: collapse;
    font-size: 14px;
    margin: 0 0 0.7em;
  }
  .md :global(th),
  .md :global(td) {
    border: 1px solid var(--line);
    padding: 6px 10px;
    text-align: left;
    /* 300 A24: a table scrolls sideways in its own box; its words never
       break mid-word ("Colum / n A"), which `.turn`'s anywhere-wrap did. */
    overflow-wrap: normal;
    word-break: normal;
  }
  .md :global(th) {
    background: var(--sheet);
    font-weight: 600;
    white-space: nowrap;
  }
  .md :global(img) {
    max-width: 100%;
    height: auto;
  }
  .md :global(pre) {
    overflow-x: auto;
    /* Item 1209: a long line wraps, indent kept, continuation hung 2ch in
       (the Mac's app.css `.markdown pre`); Copy reads the unchanged text. */
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    text-indent: 2ch each-line hanging;
    max-width: 100%;
    background: var(--sheet);
    border: 1px solid var(--line);
    padding: 10px 12px;
    border-radius: 12px;
    font-size: 12.5px;
    margin: 0 0 0.7em;
  }
  .md :global(code) {
    font-family: var(--mono);
    font-size: 0.88em;
  }
  /* 300 A24: a code block's header (language, Copy) and a fade at the
     right edge while it has more to scroll to (codeBlocks.ts). */
  .md :global(.code-box) {
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--sheet);
    margin: 0 0 0.7em;
    overflow: hidden;
  }
  .md :global(.code-head) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 4px 0 12px;
    font-size: 12px;
    color: var(--dim);
    border-bottom: 1px solid var(--line);
    background: var(--well);
  }
  /* Item 402: the copy icon, not the word — a 36px square, the header's
     height, so the tap target stays what the word's was. */
  .md :global(.code-copy) {
    all: unset;
    cursor: pointer;
    display: inline-grid;
    place-items: center;
    width: 36px;
    height: 36px;
    color: var(--accent-ink);
  }
  .md :global(.code-body) {
    position: relative;
  }
  .md :global(.code-body pre) {
    margin: 0;
    border: 0;
    border-radius: 0;
    overflow-wrap: anywhere; /* item 1209: was normal — a long line now wraps */
    -webkit-overflow-scrolling: touch;
  }
  .md :global(.code-body.more)::after {
    content: "";
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    width: 28px;
    pointer-events: none;
    background: linear-gradient(to right, transparent, var(--sheet));
  }
  .md :global(:not(pre) > code) {
    background: var(--well);
    padding: 1px 5px;
    border-radius: 5px;
  }
  .md :global(ul),
  .md :global(ol) {
    padding-left: 1.3em;
    margin: 0 0 0.7em;
  }
  .md :global(blockquote) {
    margin: 0 0 0.7em;
    padding-left: 12px;
    border-left: 3px solid var(--line2);
    color: var(--ink2);
  }
  /* Item 991: a reply's <ask> block (markdown.ts's phone renderer), here and on Home's scan page. */
  :global(.nl-ask) {
    margin: 0.4em 0 0.7em;
    padding: 8px 12px;
    border: 1px solid var(--line2);
    border-left: 3px solid var(--accent, var(--line2));
    border-radius: 8px;
    background: var(--well);
  }
  :global(.nl-ask-h) {
    font-size: 0.78em;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--ink2);
    margin-bottom: 4px;
  }
  :global(.nl-ask .nl-ask-q) {
    margin: 0 0 4px;
  }
  :global(.nl-ask .nl-ask-o) {
    margin: 0;
    padding-left: 1.2em;
  }
  /* Item 1032: the X on the open question's box (top right, a 32 px touch target), and the folded line. */
  :global(.nl-ask) {
    position: relative;
  }
  :global(.nl-ask > .nl-ask-x) {
    position: absolute;
    top: 0;
    right: 0;
    width: 32px;
    height: 32px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--ink2);
    font-size: 18px;
    line-height: 1;
    cursor: pointer;
  }
  :global(.nl-ask > .nl-ask-x:active) {
    background: var(--line2);
    color: var(--ink);
  }
  :global(.nl-ask > .nl-ask-folded) {
    display: none;
    font-size: 0.85em;
    color: var(--ink2);
  }
  :global(.nl-ask-show) {
    font: inherit;
    padding: 2px 10px;
    border: 1px solid var(--line2);
    border-radius: 999px;
    background: transparent;
    color: var(--ink);
    cursor: pointer;
  }
  :global(.nl-ask-show:active) {
    background: var(--line2);
  }
  :global(.nl-ask[data-dismissed] > :not(.nl-ask-folded)) {
    display: none;
  }
  :global(.nl-ask[data-dismissed] > .nl-ask-folded) {
    display: block;
  }
  :global(.nl-ask[data-dismissed]) {
    padding: 6px 12px;
  }
  :global(.nl-ask:has(> .nl-ask-x) > .nl-ask-h) {
    padding-right: 26px;
  }
  /* Item 1154 on the phone: an open box holding the Jarvis card draws only the card (its own parts stay for the
     X and the folded line); dismissed, the folded line as before. */
  :global(.nl-ask[data-card]:not([data-dismissed])) {
    padding: 0;
    border: 0;
    background: transparent;
  }
  :global(.nl-ask[data-card]:not([data-dismissed]) > :not(.nl-ask-card)) {
    display: none;
  }
  :global(.nl-ask[data-dismissed] > .nl-ask-card) {
    display: none;
  }

  /* Item 1056 (blocker 2407): the question form's X (a 32 px touch target, top right) and its folded line. */
  .card:has(> .form-x) {
    position: relative;
    padding-right: 36px;
  }
  .form-x {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 32px;
    height: 32px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--ink2);
    font-size: 18px;
    line-height: 1;
    cursor: pointer;
  }
  .form-x:active {
    background: var(--line2);
    color: var(--ink);
  }
  .form-folded {
    font-size: 0.85em;
    color: var(--ink2);
  }

  /* ---- cards ---- */
  .card {
    border: 1px solid var(--line2);
    border-radius: 18px;
    padding: 14px;
    background: var(--sheet);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  /* Item 1228: an aside's card, in full, under the aside's answer in the Ask sheet. */
  .aside-card {
    margin: 8px 0 0;
  }
  .card-head {
    font-weight: 600;
  }
  /* Item 1073: a permission card is a gate, told from the question card at a glance — the accent rail down its
     left edge and a lock-tag PERMISSION before its title (the Mac's card). */
  .card.gate {
    border-left: 3px solid var(--accent);
  }
  .card.gate > .card-head::before {
    content: "Permission";
    display: inline-block;
    margin-right: 8px;
    padding: 1px 7px;
    border: 1px solid color-mix(in srgb, var(--accent) 40%, var(--line2));
    border-radius: 4px;
    background: var(--accent-soft, transparent);
    color: var(--accent-ink, var(--accent));
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    vertical-align: 2px;
  }
  .card-note {
    margin: -4px 0 0;
    font-size: 14px;
    color: var(--ink2);
  }
  /* Item 1331: the reply's stop note — the aside sheet's `.as-cut` (the Mac footer's .meta.stopped): small, the
     failed colour, wrapped. */
  .reply-cut {
    font-size: 12px;
    color: var(--failed);
    margin: 2px 0 0;
    overflow-wrap: anywhere;
  }
  .reply-line {
    margin-top: 2px;
    font-family: var(--mono);
    font-size: 11px;
  }
  .args {
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: 40dvh;
    overflow: auto;
  }
  .arg .key {
    font-size: 12px;
    color: var(--dim);
  }
  .arg pre {
    margin: 3px 0 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-family: var(--mono);
    font-size: 12.5px;
    background: var(--well);
    padding: 8px 10px;
    border-radius: 10px;
  }
  .plan {
    max-height: 55dvh;
    overflow: auto;
    font-size: 14px;
  }
  .seg {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--dim);
  }
  .seg span {
    flex: 1;
  }
  .seg button {
    all: unset;
    min-height: 36px;
    min-width: 64px;
    text-align: center;
    border-radius: 10px;
    border: 1px solid var(--line2);
    color: var(--ink2);
    cursor: pointer;
  }
  .seg button.on {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  input[type="text"],
  input[type="search"],
  textarea {
    width: 100%;
    background: var(--well);
    color: inherit;
    border: 1px solid var(--line);
    border-radius: 12px;
    padding: 10px 12px;
    font: inherit;
    font-size: 16px; /* under 16px iOS Safari zooms the page on focus */
    outline: none;
  }
  input:focus,
  textarea:focus {
    border-color: var(--line2);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .actions.end {
    justify-content: flex-end;
  }
  .btn {
    all: unset;
    cursor: pointer;
    min-height: 44px;
    padding: 0 16px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 12px;
    border: 1px solid var(--line2);
    font-size: 15px;
    box-sizing: border-box;
    transition: transform 0.12s;
  }
  .btn:active:not(:disabled) {
    transform: scale(0.97);
  }
  .btn.small {
    min-height: 36px;
    padding: 0 12px;
    font-size: 14px;
    flex: none;
  }
  .btn.wide {
    width: 100%;
  }
  .btn:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .btn.accent {
    background: var(--accent);
    color: var(--on-accent);
    border-color: var(--accent);
    font-weight: 600;
  }
  .btn.danger {
    color: var(--failed);
    border-color: color-mix(in srgb, var(--failed) 45%, transparent);
  }
  /* 743: the card's second row — Not now grows, Rules stays a word. */
  .later-row .btn:first-child {
    flex: 1;
  }
  .btn.quiet {
    border-color: transparent;
    color: var(--dim);
  }

  /* ---- the dock: toast, queue, composer ---- */
  .dock {
    position: relative;
    padding: 6px 10px calc(8px + env(safe-area-inset-bottom, 0px));
    background: var(--paper);
  }
  /* The keyboard covers the home indicator: no safe-area gap above it. */
  :global(html[data-kb]) .dock {
    padding-bottom: 8px;
  }
  .toast {
    position: absolute;
    left: 50%;
    bottom: calc(100% + 8px);
    transform: translateX(-50%);
    background: var(--ink);
    color: var(--paper);
    padding: 8px 16px;
    border-radius: 999px;
    font-size: 13px;
    width: max-content;
    max-width: calc(100vw - 32px);
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.3);
    z-index: 3;
  }
  /* Item 1013: Home covers the dock; a note said there is drawn above it. */
  /* Item 1352 (3): the ⌄ jump button sits where the toast did (both just above the dock); the toast goes over it. */
  .toast.over-jump {
    bottom: calc(100% + 60px);
  }
  .toast.over-home {
    position: fixed;
    bottom: calc(64px + env(safe-area-inset-bottom, 0px));
    z-index: 8;
  }
  .toast-go {
    border: 0;
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }
  .queue {
    max-height: 24dvh;
    overflow: auto;
    margin-bottom: 6px;
  }
  .held {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 2px 4px 2px 12px;
    font-size: 14px;
    border-radius: 12px;
    background: var(--sheet);
    margin-bottom: 4px;
  }
  .held-text {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .held-meta {
    font-size: 12px;
    color: var(--dim);
  }
  /* Item 300 (A30, A36): a refused held message, and the ✕'s question. */
  /* Item 1170: a failed message's reason, under its words, the whole row wide. */
  .held-why {
    flex-basis: 100%;
    order: 10;
    padding: 0 0 6px;
    font-size: 12px;
    line-height: 1.35;
    color: var(--dim);
  }
  .held.failed {
    flex-wrap: wrap;
  }
  .held.failed .held-meta {
    color: var(--failed);
  }
  .held-ask {
    display: flex;
    gap: 4px;
    flex-shrink: 0;
  }
  .composer {
    display: flex;
    align-items: flex-end;
    gap: 6px;
    padding: 6px 6px 6px 4px;
    border: 1px solid var(--line2);
    border-radius: 24px;
    background: var(--sheet);
    box-shadow: 0 2px 14px rgba(0, 0, 0, 0.12);
  }
  .composer textarea {
    flex: 1;
    resize: none;
    border: none;
    background: transparent;
    padding: 9px 10px 9px 14px;
    min-height: 42px;
    max-height: 40dvh;
    line-height: 1.45;
  }
  .composer .attach + textarea {
    padding-left: 4px;
  }
  .send {
    all: unset;
    width: 40px;
    height: 40px;
    flex: none;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: var(--accent);
    color: var(--on-accent);
    cursor: pointer;
    margin: 1px;
    transition:
      transform 0.15s var(--ease),
      opacity 0.15s;
  }
  .send .ico {
    width: 20px;
    height: 20px;
    stroke-width: 2.2;
  }
  .send:active:not(:disabled) {
    transform: scale(0.9);
  }
  .send:disabled {
    opacity: 0.3;
    cursor: default;
  }
  .send.stop {
    background: var(--ink);
    color: var(--paper);
  }
  .send.stop .ico {
    fill: currentColor;
  }
  .readonly {
    font-size: 14px;
    color: var(--ink2);
    padding: 10px 12px;
    background: var(--sheet);
    border-radius: 16px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    align-items: flex-start;
  }

  /* ---- the drawer and the sheets ---- */
  .scrim {
    position: fixed;
    inset: 0;
    background: var(--scrim);
    z-index: 10;
  }
  .drawer {
    position: fixed;
    top: 0;
    bottom: 0;
    left: 0;
    width: min(86vw, 340px);
    z-index: 11;
    background: var(--paper);
    border-right: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    padding: env(safe-area-inset-top, 0px) 0 env(safe-area-inset-bottom, 0px) env(safe-area-inset-left, 0px);
    box-shadow: 8px 0 32px rgba(0, 0, 0, 0.3);
    /* Item 300 (A7, A8): one composited layer, kept painted; closed it sits
       off screen (its shadow too) and hides once it has slid away. */
    transform: translate3d(calc(-100% - 48px), 0, 0);
    will-change: transform;
    backface-visibility: hidden;
    -webkit-backface-visibility: hidden;
    transition:
      transform 0.32s cubic-bezier(0.2, 0.8, 0.2, 1),
      visibility 0s;
  }
  .drawer.closed {
    visibility: hidden;
    transition:
      transform 0.32s cubic-bezier(0.2, 0.8, 0.2, 1),
      visibility 0s linear 0.32s;
  }
  .drawer.still,
  .drawer-scrim.still,
  .drawer-scrim.dragging {
    transition: none;
  }
  /* Hidden (not only transparent) once faded: Safari tints its status bar
     from fixed layers at the top, an invisible scrim included (A38's band). */
  .drawer-scrim {
    /* Item 1065e: a swipe left on the dimmed page beside the drawer closes it too (drawerDrag), so the page keeps it. */
    touch-action: none;
    pointer-events: none;
    visibility: hidden;
    transition:
      opacity 0.32s cubic-bezier(0.2, 0.8, 0.2, 1),
      visibility 0s linear 0.32s;
  }
  .drawer-scrim.shown {
    pointer-events: auto;
    visibility: visible;
    transition:
      opacity 0.32s cubic-bezier(0.2, 0.8, 0.2, 1),
      visibility 0s;
  }
  /* The row under a dragging finger is not being pressed. */
  .drawer.dragging .chat-row:active,
  .drawer.dragging .new-row:active {
    background: transparent;
  }
  .recents-head {
    margin: 4px 0 2px;
    padding: 0 10px;
    font-size: 13px;
    font-weight: 600;
    color: var(--dim);
  }
  .drawer-head {
    display: flex;
    align-items: center;
    padding: 6px 6px 2px 18px;
    min-height: 56px;
  }
  .drawer-title {
    flex: 1;
    font-weight: 600;
    font-size: 18px;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 4px 14px 8px;
    padding: 0 12px;
    border-radius: 12px;
    background: var(--well);
    color: var(--dim);
  }
  .new-row {
    all: unset;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 48px;
    margin: 0 8px;
    padding: 0 10px;
    border-radius: 12px;
    font-weight: 500;
    color: var(--accent-ink);
    cursor: pointer;
  }
  .new-row:active,
  .chat-row:active,
  .menu button:active:not(:disabled) {
    background: var(--well);
  }
  /* Item 1012: two to a line; the block gives way (and scrolls) before Recents. */
  .drawer-menu {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 2px 0;
    padding-bottom: 6px;
  }
  .drawer-list {
    flex: 1;
    /* Item 1012: at least three chat rows, whatever the rows above take. */
    min-height: min(184px, 30dvh);
    overflow-y: auto;
    padding: 4px 8px 12px;
    /* A5: a line where the list meets the fixed rows above it. */
    border-top: 1px solid var(--line);
  }


  .tag {
    font-size: 11px;
    font-weight: 500;
    text-transform: none;
    letter-spacing: 0;
    color: var(--accent-ink);
    background: var(--accent-soft);
    padding: 2px 8px;
    border-radius: 999px;
    flex: none;
  }



  .chat-row {
    all: unset;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 1px;
    width: 100%;
    box-sizing: border-box;
    min-height: 52px;
    padding: 6px 10px;
    border-radius: 12px;
    cursor: pointer;
  }
  .chat-row.here {
    background: var(--sheet);
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .chat-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 15px;
  }
  .chat-meta {
    font-size: 12px;
    color: var(--dim);
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .live-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--done);
  }
  .live-dot.run {
    background: var(--live);
    animation: pulse 1.2s infinite;
  }
  .empty {
    color: var(--dim);
    font-size: 13px;
    padding: 6px 10px 10px;
    margin: 0;
  }
  .drawer-foot {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 18px;
    border-top: 1px solid var(--line);
    font-size: 13px;
    color: var(--dim);
  }
  .sheet {
    position: fixed;
    left: 0;
    right: 0;
    /* 300 F4 (A10, A22): lifted over the keyboard and capped at what the
       phone shows (sheetLayout.ts fitVisual), below the status bar. */
    bottom: var(--sheet-lift, 0px);
    z-index: 12;
    background: var(--sheet);
    border-radius: 22px 22px 0 0;
    padding: 8px 16px calc(16px + var(--sheet-kb, 0px) + env(safe-area-inset-bottom, 0px));
    display: flex;
    flex-direction: column;
    gap: 10px;
    --sheet-cap: calc(var(--sheet-vh, 100dvh) - env(safe-area-inset-top, 0px) - 8px);
    max-height: min(80dvh, var(--sheet-cap));
    overflow-y: auto;
    overscroll-behavior: contain;
    -webkit-overflow-scrolling: touch;
    box-shadow: 0 -8px 32px rgba(0, 0, 0, 0.3);
    /* Item 1065: a short swipe springs back instead of jumping. */
    transition: transform 0.28s cubic-bezier(0.2, 0.9, 0.25, 1.08);
  }
  @media (prefers-reduced-motion: reduce) {
    .sheet {
      transition: none;
    }
  }
  .grabber {
    width: 36px;
    height: 5px;
    border-radius: 3px;
    background: var(--line2);
    margin: 0 auto 6px;
    flex: none;
  }
  /* Item 334: the Hosts sheet's way into the speech test. */
  .speech-link {
    all: unset;
    cursor: pointer;
    align-self: center;
    font-size: 13px;
    color: var(--dim);
    text-decoration: underline;
    padding: 8px;
  }
  .sheet-title {
    font-weight: 600;
    font-size: 17px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sheet-sub,
  .sheet-note {
    font-size: 13px;
    color: var(--dim);
    margin: -6px 0 0;
  }
  .menu {
    display: flex;
    flex-direction: column;
    background: var(--paper);
    border-radius: 16px;
    overflow: hidden;
    /* 300 F4 (A10): never shrunk by the sheet's max-height — that clipped
       its last rows (Delete) out of reach; the sheet scrolls instead. */
    flex: none;
  }
  .menu button {
    all: unset;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 52px;
    padding: 0 16px;
    cursor: pointer;
    font-size: 16px;
  }
  .menu button + button {
    border-top: 1px solid var(--line);
  }
  /* Item 799: the contents list — the kind word as the divider's, the name cut at two lines. */
  .chapter-menu button {
    gap: 10px;
    padding: 8px 16px;
    position: relative;
  }
  .chapter-menu button.here::before {
    content: "";
    position: absolute;
    left: 0;
    top: 10px;
    bottom: 10px;
    width: 3px;
    border-radius: 0 2px 2px 0;
    background: var(--accent);
  }
  .chapter-menu .cm-kind {
    flex: none;
    width: 64px;
    font-family: var(--mono);
    font-size: 10.5px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--ink2);
  }
  .chapter-menu .cm-name {
    min-width: 0;
    font-size: 15px;
    line-height: 1.35;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .menu button:disabled {
    opacity: 0.4;
  }
  .menu .grow {
    flex: 1;
  }
  .menu .ico {
    color: var(--ink2);
  }

  /* ---- wave 1C: long-press, removed turns, photos ---- */
  /* A long-press opens the message menu (Copy is in it), so the phone's
     own text selection and callout stay off the turns (blocker 690). */
  .turn.user .bubble,
  .turn.reply {
    -webkit-user-select: none;
    user-select: none;
    -webkit-touch-callout: none;
  }
  .turn.removed .bubble,
  .turn.reply.removed .md {
    opacity: 0.5;
  }
  .turn.removed .bubble {
    border: 1.5px dashed var(--line2);
  }
  .sheet-note.bad {
    color: var(--failed);
    margin: 0;
  }
  .part-gone,
  .tool.removed {
    color: var(--dim);
    font-size: 13px;
    font-style: italic;
  }
  .tool.removed .tool-sum {
    text-decoration: line-through;
  }
  .ran-card {
    white-space: normal;
    min-width: 0;
  }
  .ran-head {
    font-size: 12px;
    opacity: 0.75;
  }
  .ran-cmd,
  .ran-card pre {
    font-family: var(--mono, monospace);
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    margin: 4px 0 0;
  }
  .ran-card summary {
    margin-top: 4px;
    font-size: 12px;
  }
  /* Item 706: the wrap-up as a Nightloom hand-off card on his side, folded. */
  .hb-card {
    white-space: normal;
    min-width: 0;
    border-left: 3px solid var(--accent);
    padding-left: 8px;
  }
  .hb-head {
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-ink, var(--accent));
  }
  .hb-headline {
    margin-top: 2px;
    overflow-wrap: anywhere;
  }
  .hb-goal {
    margin-right: 6px;
    font-size: 11px;
    font-weight: 600;
    opacity: 0.7;
  }
  .hb-card summary {
    margin-top: 4px;
    font-size: 12px;
    opacity: 0.75;
  }
  .hb-card pre {
    font-family: inherit;
    font-size: 12.5px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    margin: 4px 0 0;
    max-height: 50vh;
    overflow: auto;
  }
  /* Item 1352 (4): what he sent, as small pictures above his words (tap to view, as in the composer). */
  .pic-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 6px;
  }
  .pic-thumb {
    width: 72px;
    height: 72px;
    object-fit: cover;
    border-radius: 10px;
    border: 1px solid var(--line, rgba(127, 127, 127, 0.25));
    cursor: zoom-in;
    transition: transform 140ms ease, box-shadow 140ms ease;
  }
  .pic-thumb:hover {
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent, #c96) 45%, transparent);
  }
  .pic-thumb:active {
    transform: scale(0.96);
  }
  .pics {
    display: block;
    font-size: 12px;
    color: var(--dim);
  }
  /* Item 515: a file he sent, as the Mac's card — the accent edge on the
     well — not the note for the CLI as his words. */
  .file-card {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin: 0 0 6px;
    padding: 6px 10px;
    border: 1px solid var(--accent-soft);
    border-left: 3px solid var(--accent);
    border-radius: 8px;
    background: var(--well);
    font-size: 14px;
    white-space: normal;
  }
  .file-card:last-child {
    margin-bottom: 0;
  }
  .file-badge {
    flex: none;
    font-family: var(--mono, monospace);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.05em;
    color: var(--accent-ink);
  }
  .file-name {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .new-row.quiet {
    color: var(--ink2);
    font-weight: 400;
  }

  /* ---- wave 2C: gestures, search, the new project sheet ---- */
  /* The strip a swipe right starts on: under the top bar, above the dock,
     narrower than the chat's own padding so it covers nothing tappable. */
  .edge {
    position: fixed;
    left: 0;
    top: calc(64px + env(safe-area-inset-top, 0px));
    bottom: calc(96px + env(safe-area-inset-bottom, 0px));
    /* Item 300 (A8): as wide as client.ts EDGE, so a thumb a little in from
       Safari's own back-swipe strip still catches the drawer. */
    width: 32px;
    z-index: 5;
    touch-action: none;
    -webkit-user-select: none;
    user-select: none;
    -webkit-touch-callout: none;
  }
  /* Item 300 (A9): a long press on the chat's empty area, the bars or the
     drawer starts no page-wide selection or magnifier; the message menu
     (long-press a turn) has Copy, and fields stay selectable. */
  .page,
  .drawer {
    -webkit-user-select: none;
    user-select: none;
    -webkit-touch-callout: none;
  }
  .page :global(input),
  .page :global(textarea),
  .page :global([contenteditable="true"]) {
    -webkit-user-select: text;
    user-select: text;
    -webkit-touch-callout: default;
  }
  .drawer {
    touch-action: pan-y;
  }
  .drawer.dragging,
  .sheet.dragging {
    transition: none;
  }
  .grab {
    margin: -8px -16px 0;
    padding: 8px 0 8px;
    touch-action: none;
    cursor: grab;
    flex: none;
  }
  .grab .grabber {
    margin: 0 auto;
  }
  .sheet.tall {
    max-height: min(94dvh, var(--sheet-cap));
  }
  .sheet > .sheet-title,
  .sheet > .sheet-sub,
  .sheet > .sheet-note,
  .sheet > .actions {
    flex: none;
  }
  .pull {
    position: sticky;
    top: 0;
    height: 0;
    margin-bottom: -18px;
    display: flex;
    justify-content: center;
    z-index: 2;
    overflow: visible;
  }
  .drawer-list .pull {
    margin-bottom: 0;
  }
  /* 300 A6: the chat's pull — a gap above the first message, as tall as
     the pull, with a ring that fills as he pulls and spins while it
     refreshes. -18px cancels the column's gap, so at rest it is nothing. */
  /* 300 A27: another chat's turn waits on his answer. */
  .wait-bar {
    all: unset;
    position: sticky;
    top: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    padding: 0 14px;
    border-radius: 14px;
    background: var(--accent-soft);
    border: 1px solid var(--accent);
    color: var(--ink);
    font-size: 14px;
    cursor: pointer;
    box-sizing: border-box;
  }
  .wait-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .wait-bar b {
    color: var(--accent-ink);
  }
  .pull-gap {
    flex: none;
    margin-bottom: -18px;
    display: grid;
    place-items: center;
    overflow: hidden;
    transition: height 0.25s var(--ease);
  }
  .pull-gap.held {
    transition: none;
  }
  .pull-ring {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    background: conic-gradient(var(--dim) calc(var(--turn, 0) * 360deg), transparent 0);
    -webkit-mask: radial-gradient(farthest-side, transparent calc(100% - 3px), #000 calc(100% - 2.5px));
    mask: radial-gradient(farthest-side, transparent calc(100% - 3px), #000 calc(100% - 2.5px));
  }
  .pull-ring.ready {
    background: var(--accent);
  }
  .pull-ring.spin {
    background: conic-gradient(var(--accent) 0 270deg, transparent 0);
    animation: pull-spin 0.8s linear infinite;
  }
  @keyframes pull-spin {
    to {
      transform: rotate(360deg);
    }
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    white-space: nowrap;
  }
  .pull-pill {
    display: inline-block;
    margin-top: -32px;
    padding: 6px 14px;
    border-radius: 999px;
    background: var(--sheet);
    border: 1px solid var(--line);
    color: var(--dim);
    font-size: 13px;
    white-space: nowrap;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.15);
  }
  .pull-pill.ready,
  .pull-pill.spin {
    color: var(--accent-ink);
    border-color: var(--accent);
  }
  .scopes {
    display: flex;
    gap: 6px;
    margin: 0 14px 6px;
  }
  .found-sum {
    font-size: 12px;
    color: var(--dim);
    margin: 2px 10px 6px;
  }
  .hit {
    all: unset;
    display: flex;
    flex-direction: column;
    gap: 3px;
    width: 100%;
    box-sizing: border-box;
    padding: 10px;
    border-radius: 12px;
    cursor: pointer;
  }
  .hit:active {
    background: var(--well);
  }
  .hit-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .hit-row {
    font-size: 13px;
    color: var(--dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hit-more {
    font-size: 11px;
    color: var(--dim);
  }
  .proj-inst {
    resize: none;
  }

  .picker {
    display: none;
  }
  .attach {
    all: unset;
    width: 40px;
    height: 40px;
    flex: none;
    border-radius: 50%;
    display: grid;
    place-items: center;
    color: var(--ink2);
    cursor: pointer;
    margin: 1px 0 1px 2px;
  }
  .attach:active {
    background: var(--well);
  }
  .photos {
    display: flex;
    gap: 8px;
    overflow-x: auto;
    padding: 0 2px 8px;
  }
  .photo {
    position: relative;
    flex: none;
  }
  .photo img {
    width: 64px;
    height: 64px;
    object-fit: cover;
    border-radius: 12px;
    display: block;
    border: 1px solid var(--line);
  }
  /* A file in the composer (item 277): its badge over its name. */
  .photo-file {
    width: 64px;
    height: 64px;
    box-sizing: border-box;
    padding: 6px;
    border-radius: 12px;
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 10px;
    overflow: hidden;
    word-break: break-all;
  }
  .photo-file b {
    font-size: 9px;
    letter-spacing: 0.05em;
    opacity: 0.7;
  }
  .photo-x {
    all: unset;
    position: absolute;
    top: -6px;
    right: -6px;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    background: var(--ink);
    color: var(--paper);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .photo-x .ico {
    width: 14px;
    height: 14px;
    stroke-width: 2.4;
  }

  @keyframes pulse {
    50% {
      opacity: 0.3;
    }
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }
  @keyframes bounce {
    0%,
    80%,
    100% {
      transform: translateY(0);
      opacity: 0.5;
    }
    40% {
      transform: translateY(-5px);
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    :global(*),
    :global(*::before),
    :global(*::after) {
      animation-duration: 0.001ms !important;
      animation-iteration-count: 1 !important;
      transition-duration: 0.001ms !important;
      scroll-behavior: auto !important;
    }
  }

  /* Item 977: the line for the calls the tool-call view hides. */
  .tools-hidden {
    display: block;
    margin: 4px 0;
    padding: 6px 2px;
    min-height: 32px;
    background: none;
    border: none;
    font: inherit;
    font-size: 0.82em;
    color: var(--dim, var(--muted));
    text-align: left;
  }
  /* Item 974: with a hardware keyboard, the key that focuses a card's button, shown only while the card
     holds the focus (the phone page does not load the desktop's app.css). */
  .card:focus {
    outline: none;
  }
  :global(.card[data-keycard]:focus-within [data-kh]::before) {
    content: attr(data-kh);
    display: inline-block;
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 10px;
    line-height: 1.3;
    color: var(--dim);
    border: 1px solid currentColor;
    border-radius: 4px;
    padding: 0 4px;
    margin-right: 6px;
    opacity: 0.7;
  }
  /* ==== Item 1048: the round-2 shell (mock 1048-phone-r2.html; shared recipe in phoneR2.css) ==== */
  /* His 11:35 PM words: "the top of it is like blurred out" — no full-width blur on the top bar. */
  .top {
    -webkit-backdrop-filter: none;
    backdrop-filter: none;
    background: var(--paper);
  }
  .p2-tabwrap,
  .p2-tab {
    transform-origin: 0 50%;
    transition:
      transform 0.46s var(--spring),
      border-radius 0.3s ease,
      opacity 0.22s ease,
      visibility 0s;
  }
  .p2-tabwrap.off,
  .p2-tab.off {
    display: none;
  }
  /* Item 1065: one fixed layer always (it was static and turned fixed only as the drawer opened, so the page's box,
     its layer and every line of text were rebuilt in the first frame of the slide — the ☰ glitch with the copies). */
  .p2-tabwrap {
    position: fixed;
    inset: 0;
    z-index: 6;
  }
  /* "Fold into the tree" (mock phone 5): the drawer opens and the page slides right and sinks back on a spring,
     rounded. Item 1065: dimmed by the drawer's scrim alone — the old `filter: brightness()` re-drew every glyph each
     frame (and the gradient-clipped names), which read as letters flickering. */
  .p2-tabwrap.pushed,
  .p2-tab.pushed {
    transform: translate3d(min(86vw, 340px), 0, 0) scale(0.92);
    border-radius: 28px;
    overflow: hidden;
  }
  .p2-pagefx {
    position: fixed;
    inset: 0;
  }
  .p2-under {
    position: fixed;
    inset: 0;
    z-index: 5;
    background: color-mix(in srgb, var(--sheet, var(--paper)) 55%, #000);
    visibility: hidden;
    transition: visibility 0s linear 0.46s;
  }
  .p2-under.shown {
    visibility: visible;
    transition: none;
  }
  /* Item 1065: away (a chat or New chat is up) — kept mounted, faded and shrunk a touch; it comes back the same way. */
  .p2-tabwrap.away,
  .p2-tab.away {
    visibility: hidden;
    opacity: 0;
    transform: scale(0.97);
    pointer-events: none;
    transition:
      transform 0.24s var(--p2-ease),
      opacity 0.18s ease,
      visibility 0s linear 0.24s;
  }
  /* The tree's groups rise in a stagger each time the drawer opens (the animation is set as `.closed` goes). */
  .drawer:not(.closed) .p2-tg {
    animation: p2-tg-in 380ms var(--spring) calc(60ms + var(--d, 0s)) both;
  }
  @keyframes p2-tg-in {
    from {
      opacity: 0;
      transform: translate3d(-18px, 0, 0);
    }
  }
  .p2-tab {
    position: fixed;
    inset: 0;
    z-index: 6;
    overflow-y: auto;
    overflow-x: hidden;
    -webkit-overflow-scrolling: touch;
    background: var(--paper);
    color: var(--ink);
    padding: env(safe-area-inset-top, 0px) max(14px, env(safe-area-inset-right, 0px)) calc(120px + env(safe-area-inset-bottom, 0px)) max(14px, env(safe-area-inset-left, 0px));
    box-sizing: border-box;
  }
  .p2-tab > * {
    max-width: 760px;
    margin-left: auto;
    margin-right: auto;
  }
  .p2-tab .p2-rc {
    margin-bottom: 2px;
  }
  .p2-tabtop {
    position: sticky;
    top: 0;
    z-index: 3;
    padding: 0;
    margin-bottom: 6px;
    background: linear-gradient(180deg, var(--paper) 70%, transparent);
  }
  .p2-tab .p2-chips {
    margin: 4px auto 6px;
  }
  .p2-jobs {
    padding-top: 4px;
  }
  .p2-sfield input {
    flex: 1;
    min-width: 0;
    height: auto;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: none;
    box-shadow: none;
    outline: none;
    color: var(--ink);
    font-size: 16px;
  }
  .p2-sfield input::-webkit-search-cancel-button {
    display: none;
  }
  .p2-hwrap {
    position: relative;
    display: inline-flex;
    flex: none;
    border-radius: 999px;
  }
  .p2-set {
    margin-top: 12px;
  }
  .p2-set :global(.p2-r) {
    min-height: 54px;
  }
  /* the drawer: C2's tree */
  .p2-drhead {
    border-bottom: 0;
    gap: 8px;
    padding-right: 12px;
  }
  .p2-drchips {
    padding: 0 12px 4px 16px;
  }
  .p2-drchips .p2-chip {
    height: 30px;
    font-size: 12.5px;
    padding: 0 9px;
  }
  .p2-tree {
    padding: 0 12px 24px 16px;
  }
  /* Item 1061: the drawer as mock phone 5 draws it — a big title, one row of chips, no rule under them, a coloured
     dot on each project, roomier rows, a one-line foot. Jarvis only. */
  :global(:where(:root:not([data-layout="classic"]))) .p2-drhead {
    min-height: 64px;
    padding-left: 20px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2-drhead .drawer-title {
    font-size: 27px;
    font-weight: 700;
    letter-spacing: -0.025em;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2-drchips {
    padding: 2px 12px 10px 18px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2-drchips .p2-chip {
    height: 32px;
    font-size: 13.5px;
    padding: 0 12px 0 9px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2-tree {
    border-top: 0;
    padding: 0 14px 24px 18px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2-tree .p2-tg + .p2-tg {
    margin-top: 10px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2-tg-dot {
    margin: 0 2px 0 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2-tg-name {
    color: var(--ink);
    letter-spacing: 0.18em;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2-tree .p2-tg-row {
    height: 40px;
    font-size: 15.5px;
    margin-left: 3px;
    width: calc(100% - 3px);
    padding-left: 16px;
  }
  /* Item 1074: the row size above outranked "N more"'s own 12.5px, so it drew as a 15.5px Mono line. */
  :global(:where(:root:not([data-layout="classic"]))) .p2-tree .p2-tg-row.p2-tg-more {
    font-size: 12.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2-tree .p2-tg-row.here {
    border-left-width: 2.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2-tree .p2-tg-row .p2-ts {
    font-size: 11.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .drawer .drawer-foot {
    padding: 10px 20px 14px;
    border-top: 0;
    font-family: var(--mono);
    font-size: 11.5px;
    letter-spacing: 0.02em;
  }
  .p2-tg {
    animation: p2-rise 300ms var(--p2-ease) var(--d, 0s) both;
  }
  .p2-tg-name {
    all: unset;
    cursor: pointer;
    font: 500 10.5px var(--mono);
    letter-spacing: 0.14em;
    text-transform: uppercase;
  }
  .p2-tg-more {
    color: var(--dim);
    font-size: 12.5px;
  }
  @media (prefers-reduced-motion: reduce) {
    .p2-tabwrap,
    .p2-tab,
    .p2-tabwrap.away,
    .p2-tab.away,
    .p2-tg,
    .drawer:not(.closed) .p2-tg {
      transition: none;
      animation: none;
    }
  }

  /* Item 1173: the view switch centred on the live compaction's line; the Summary as wide as the chat's column.
     Item 1223: drawn under both looks, so it stands before the Filament IV block (every rule there is gated). */
  .fh-switch {
    align-self: stretch;
    display: flex;
    justify-content: center;
    margin: 2px 0 8px;
  }
  .fh-sum {
    align-self: stretch;
  }

  /* ==== Filament IV on the phone (item 572, stage 11; 521 report §2,
     mockups f4-phone-390, f4x-phone-390, f4-phonenew-390) ==============
     Every rule below is behind `:where(:root:not([data-layout="classic"]))`
     (G below), weightless, so under Classic (look.ts, his choice in Model
     and settings) none applies and the page is as it was. The token names
     the Filament rules read are given Classic-safe values first, then the
     Filament IV dark values for palette A in the dark scheme (a light
     Filament IV palette is not drawn — blocker 1687 — so light and the
     classic palettes B–D keep their surfaces and wear only the shapes). */
  :global(:root) {
    --raised: var(--sheet);
    --well2: color-mix(in srgb, var(--well) 88%, var(--ink));
    --term: color-mix(in srgb, var(--paper) 70%, #000);
    --signal: var(--live);
    --hot: #ff7d4f;
    --r1: 5px;
    --r2: 8px;
    --glow-signal: none;
  }
  :global(:root[data-scheme="light"]) {
    --term: color-mix(in srgb, var(--paper) 90%, var(--ink));
  }
  :global(:root:not([data-layout="classic"]):not([data-scheme="light"]):not([data-palette])) {
    --paper: #0b0d10;
    --sheet: #14181e;
    --raised: #1c212a;
    --well: #2a313d;
    --well2: #343c4a;
    --term: #07090c;
    --ink: #e9edf2;
    --ink2: #b9c2cd;
    --dim: #939eae;
    --line: #242b35;
    --line2: #414c5d;
    --accent: #ffb454;
    --accent-ink: #ffd08a;
    --accent-soft: #2e2414;
    --on-accent: #1a1206;
    --signal: #86d8f7;
    --done: #7cd69a;
    --failed: #f07f7f;
    --live: #86d8f7;
    --bubble: var(--raised);
    --glow-signal: 0 0 8px #86d8f7;
  }

  /* -- the header: boxed controls, the title left, the context row -- */
  :global(:where(:root:not([data-layout="classic"]))) .top {
    background: var(--sheet);
    -webkit-backdrop-filter: none;
    backdrop-filter: none;
    gap: 6px;
    padding: 8px 10px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .top:has(+ .ctx-row) {
    border-bottom-color: transparent;
  }
  :global(:where(:root:not([data-layout="classic"]))) .top > .icon-btn {
    width: 40px;
    height: 40px;
    border-radius: var(--r1);
    background: var(--raised);
    box-shadow: inset 0 0 0 1px var(--line2);
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .top > .icon-btn:active {
    background: var(--well2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .title-btn {
    align-items: flex-start;
    text-align: left;
    border-radius: var(--r1);
    padding: 0 2px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .title {
    font-size: 16.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .sub {
    font-size: 12.5px;
  }
  .st.run {
    color: var(--signal);
  }
  .hdr-dial {
    all: unset;
    flex: none;
    cursor: pointer;
    display: grid;
    place-items: center;
    font-size: 11px;
  }
  .ctx-row {
    all: unset;
    display: flex;
    align-items: baseline;
    gap: 6px;
    padding: 0 14px 8px;
    background: var(--sheet);
    border-bottom: 1px solid var(--line);
    font-size: 12.5px;
    color: var(--dim);
    font-variant-numeric: tabular-nums;
    position: relative;
    z-index: 2;
    cursor: pointer;
  }
  .ctx-row .ctx-k + .ctx-k {
    margin-left: 6px;
  }
  /* Wave O: the price takes its own line under the row, right-aligned
     under the cache part (warm or cold alike, so it never reads as the 5h
     figure's); the tooltip opens under the row's right end. */
  .ctx-row {
    flex-wrap: wrap;
    row-gap: 2px;
  }
  .ctx-row .ctx-k.ctx-price {
    margin-left: 0;
    flex-basis: 100%;
    text-align: right;
    font-family: var(--mono);
    color: var(--ink2, var(--ink));
    white-space: nowrap;
  }
  .ctx-cache.cold .ctx-v {
    color: var(--dim);
  }
  .ctx-tip {
    position: absolute;
    top: calc(100% + 4px);
    right: 10px;
    max-width: calc(100% - 20px);
    padding: 6px 9px;
    border-radius: 8px;
    background: var(--raised, var(--sheet));
    box-shadow: inset 0 0 0 1px var(--line2), 0 6px 18px rgba(0, 0, 0, 0.35);
    color: var(--ink);
    font-size: 12px;
    line-height: 1.4;
    white-space: pre-line;
    text-align: left;
  }
  .ctx-v {
    font-family: var(--mono);
    font-weight: 500;
    color: var(--ink);
  }
  .ctx-v.sig {
    color: var(--ink);
  }
  .ctx-v.hot {
    color: var(--hot);
  }

  /* -- his message: a card in front with his amber edge -- */
  :global(:where(:root:not([data-layout="classic"]))) .bubble {
    background: var(--raised);
    border: 1px solid var(--line2);
    border-radius: var(--r2);
    box-shadow: inset -3px 0 0 var(--accent);
    padding: 12px 18px 12px 16px;
    font-size: 16px;
    line-height: 1.5;
  }
  :global(:where(:root:not([data-layout="classic"]))) .turn.user .stamp {
    font-family: var(--mono);
    font-size: 11.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .turn.user .stamp::before {
    content: "You · ";
    color: var(--ink2);
  }

  /* -- the reply: a header in blue while it runs, the steps as a trace -- */
  .reply-head {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
    font-size: 15px;
  }
  .rh-ring {
    width: 13px;
    height: 13px;
    border-radius: 50%;
    border: 2px solid var(--signal);
    border-right-color: transparent;
    flex: none;
  }
  .rh-model {
    color: var(--dim);
  }
  .rh-sep {
    color: var(--dim);
  }
  .rh-st {
    color: var(--signal);
  }
  @media (prefers-reduced-motion: no-preference) {
    .rh-ring {
      animation: rh-spin 1s linear infinite;
    }
  }
  @keyframes rh-spin {
    to {
      transform: rotate(360deg);
    }
  }
  :global(:where(:root:not([data-layout="classic"]))) .tools {
    gap: 0;
    padding: 0 12px;
    border-radius: var(--r2);
    background: var(--sheet);
    border-color: var(--line2);
    counter-reset: step;
    overflow: hidden;
  }
  :global(:where(:root:not([data-layout="classic"]))) .tools-folded {
    padding: 0 12px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .tool {
    counter-increment: step;
    align-items: center;
    gap: 10px;
    min-height: 40px;
    margin: 0 -12px;
    padding-right: 12px;
    border-top: 1px solid var(--line);
  }
  :global(:where(:root:not([data-layout="classic"]))) .tool:first-child {
    border-top: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .tool::before {
    content: counter(step, decimal-leading-zero);
    margin-left: 12px;
    font-family: var(--mono);
    font-size: 12px;
    color: var(--dim);
    flex: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .tools .tool-dot {
    width: 8px;
    height: 8px;
    border-radius: 2px;
    animation: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .tools .tool-dot.ok {
    width: 9px;
    height: 5px;
    border-radius: 0;
    background: none;
    border-left: 2px solid var(--done);
    border-bottom: 2px solid var(--done);
    transform: translateY(-2px) rotate(-45deg);
  }
  :global(:where(:root:not([data-layout="classic"]))) .tools .tool-dot.run {
    background: var(--signal);
    box-shadow: var(--glow-signal);
  }
  :global(:where(:root:not([data-layout="classic"]))) .tool-name {
    font-size: 14.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .tool-sum {
    flex: 1;
    min-width: 0;
    font-size: 12.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .tools-toggle {
    margin: 0 -12px;
    padding: 10px 12px;
    border-top: 1px solid var(--line);
  }
  .tools.t4run::after {
    content: "";
    display: block;
    height: 2px;
    margin: -1px 35% 0;
    background: linear-gradient(90deg, transparent, var(--signal), transparent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .turn.reply {
    font-size: 16px;
  }

  /* -- code and cards -- */
  :global(:where(:root:not([data-layout="classic"]))) .md :global(pre) {
    background: var(--term);
    border-color: var(--line2);
    border-radius: var(--r2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .md :global(.code-box) {
    background: var(--term);
    border-color: var(--line2);
    border-radius: var(--r2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .md :global(.code-head) {
    background: var(--sheet);
    font-family: var(--mono);
  }
  :global(:where(:root:not([data-layout="classic"]))) .md :global(.code-body.more)::after {
    background: linear-gradient(to right, transparent, var(--term));
  }
  :global(:where(:root:not([data-layout="classic"]))) .md :global(:not(pre) > code) {
    background: var(--raised);
    border: 1px solid var(--line2);
    border-radius: 4px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .card {
    background: var(--raised);
    border-radius: var(--r2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .btn {
    border-radius: var(--r1);
    background: var(--well);
    min-height: 42px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .btn.small {
    min-height: 34px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .btn.accent {
    background: var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .btn.danger {
    background: transparent;
  }
  :global(:where(:root:not([data-layout="classic"]))) .toast {
    border-radius: var(--r1);
  }

  /* -- the composer: a card in front, the box over a row of controls -- */
  :global(:where(:root:not([data-layout="classic"]))) .composer {
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 6px 10px 10px;
    border-radius: var(--r2);
    background: var(--raised);
    box-shadow: none;
    transition: border-color 0.15s;
  }
  :global(:where(:root:not([data-layout="classic"]))) .composer:focus-within {
    border-color: var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .composer textarea {
    flex: 1 0 100%;
    order: -1;
    padding: 9px 6px 4px;
    font-size: 16px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .composer .attach + textarea {
    padding-left: 6px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .attach {
    margin: 0;
    border-radius: var(--r1);
    background: var(--well);
    box-shadow: inset 0 0 0 1px var(--line2);
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .composer :global(.mic) {
    margin: 0;
    border-radius: var(--r1);
  }
  :global(:where(:root:not([data-layout="classic"]))) .composer :global(.mic:not(.armed)) {
    background: var(--well);
    box-shadow: inset 0 0 0 1px var(--line2);
    color: var(--ink);
  }
  .model-btn,
  .aside-btn {
    all: unset;
    box-sizing: border-box;
    height: 40px;
    padding: 0 12px;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    border-radius: var(--r1);
    background: var(--well);
    box-shadow: inset 0 0 0 1px var(--line2);
    font-size: 15px;
    white-space: nowrap;
    cursor: pointer;
  }
  .model-btn {
    /* Basis 0, so the row fits before it would wrap; it grows to its own
       width and no further. */
    flex: 1 1 0;
    min-width: 0;
    max-width: max-content;
    overflow: hidden;
    text-overflow: ellipsis;
    margin-right: auto;
  }
  .model-btn .caret {
    font-size: 10px;
    color: var(--dim);
  }
  /* Item 1061: the effort chip sits beside the model and takes the push to the right in its place. */
  .model-btn:has(+ .effort-btn) {
    margin-right: 0;
  }
  .model-btn.effort-btn {
    flex: none;
    max-width: none;
    margin-right: auto;
  }
  :global(:where(:root:not([data-layout="classic"]))) .send {
    width: auto;
    min-width: 40px;
    height: 40px;
    padding: 0 16px;
    margin: 0;
    border-radius: var(--r1);
    display: inline-flex;
    gap: 8px;
    font-weight: 600;
    font-size: 15px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .send:not(.stop) .ico {
    display: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .send.stop {
    background: transparent;
    color: var(--ink);
    box-shadow: inset 0 0 0 1px var(--ink2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .send.stop .ico {
    width: 14px;
    height: 14px;
    color: var(--failed);
  }

  /* -- Item 1048 (finish): the chat page as mock phones 9–11 (1048-phone-r2.html) — round glass controls and a
     centred title, his message a soft glass bubble, whole replies with a Copy / More / cost row, the composer a glass
     box over its controls with a round amber Send, and the New chat sheet's chips. Jarvis only; every control kept. -- */
  :global(:where(:root:not([data-layout="classic"]))) .top {
    background: var(--paper);
    border-bottom-color: transparent;
    gap: 8px;
    padding: 8px 14px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .top > .icon-btn {
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: linear-gradient(180deg, rgba(255, 255, 255, 0.085), rgba(255, 255, 255, 0.015) 55%, rgba(0, 0, 0, 0.06)), color-mix(in srgb, var(--raised, var(--sheet)) 58%, transparent);
    box-shadow:
      inset 0 0 0 1px color-mix(in srgb, var(--accent) 12%, rgba(255, 255, 255, 0.1)),
      inset 0 1px 0 rgba(255, 255, 255, 0.15),
      0 8px 22px rgba(0, 0, 0, 0.32);
    transition:
      transform 140ms var(--p2-ease),
      box-shadow 140ms;
  }
  :global(:where(:root:not([data-layout="classic"]))) .top > .icon-btn:active {
    transform: scale(0.93);
    background: color-mix(in srgb, var(--accent) 14%, var(--term, var(--paper)));
  }
  :global(:where(:root:not([data-layout="classic"]))) .title-btn {
    align-items: center;
    text-align: center;
  }
  :global(:where(:root:not([data-layout="classic"]))) .title {
    font-size: 16px;
    font-weight: 600;
  }
  :global(:where(:root:not([data-layout="classic"]))) .sub {
    justify-content: center;
    font-family: var(--mono);
    font-size: 11px;
    letter-spacing: 0.02em;
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ctx-row {
    background: var(--paper);
    border-bottom-color: transparent;
    justify-content: center;
    font-size: 11.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .bubble {
    border-radius: 20px 20px 6px 20px;
    padding: 9px 14px;
    font-size: 15.5px;
    line-height: 1.45;
    background: linear-gradient(180deg, rgba(255, 255, 255, 0.06), rgba(255, 255, 255, 0.01)), var(--raised);
    border: 1px solid var(--line);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.08);
  }
  :global(:where(:root:not([data-layout="classic"]))) .turn.reply {
    font-size: 15.5px;
    line-height: 1.5;
  }
  :global(:where(:root:not([data-layout="classic"]))) .turn.reply .md :global(ol > li::marker) {
    color: var(--accent);
    font: 500 13px var(--mono);
  }
  :global(:where(:root:not([data-layout="classic"]))) .msg-acts {
    display: flex;
    align-items: center;
    gap: 2px;
    margin: 4px 0 0 -8px;
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ma-btn {
    all: unset;
    box-sizing: border-box;
    display: grid;
    place-items: center;
    flex: none;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    color: var(--dim);
    cursor: pointer;
    transition:
      color 140ms,
      background-color 140ms,
      transform 140ms;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ma-btn:hover {
    color: var(--ink);
    background: color-mix(in srgb, var(--well) 60%, transparent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ma-btn:active {
    transform: scale(0.9);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ma-btn :global(svg) {
    width: 16px;
    height: 16px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .msg-acts .reply-line {
    margin: 0 0 0 6px;
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]))) .composer {
    gap: 8px;
    padding: 10px 10px 8px 12px;
    border: 1px solid color-mix(in srgb, var(--accent) 12%, rgba(255, 255, 255, 0.1));
    border-radius: 26px;
    background: linear-gradient(180deg, rgba(255, 255, 255, 0.085), rgba(255, 255, 255, 0.015) 55%, rgba(0, 0, 0, 0.06)), color-mix(in srgb, var(--raised, var(--sheet)) 58%, transparent);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.15),
      0 8px 22px rgba(0, 0, 0, 0.32);
    transition:
      border-color 140ms,
      box-shadow 140ms;
  }
  :global(:where(:root:not([data-layout="classic"]))) .composer:focus-within {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.15),
      0 0 0 3px color-mix(in srgb, var(--accent) 14%, transparent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .composer textarea {
    padding: 4px 6px;
    font-size: 16.5px;
    background: transparent;
  }
  :global(:where(:root:not([data-layout="classic"]))) .attach {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: linear-gradient(180deg, rgba(255, 255, 255, 0.085), rgba(255, 255, 255, 0.015) 55%, rgba(0, 0, 0, 0.06)), color-mix(in srgb, var(--raised, var(--sheet)) 58%, transparent);
    box-shadow:
      inset 0 0 0 1px color-mix(in srgb, var(--accent) 12%, rgba(255, 255, 255, 0.1)),
      inset 0 1px 0 rgba(255, 255, 255, 0.15);
  }
  :global(:where(:root:not([data-layout="classic"]))) .model-btn,
  :global(:where(:root:not([data-layout="classic"]))) .aside-btn {
    position: relative;
    height: 34px;
    padding: 0 12px;
    border-radius: 17px;
    font-family: var(--mono);
    font-size: 13.5px;
    background: linear-gradient(180deg, rgba(255, 255, 255, 0.085), rgba(255, 255, 255, 0.015) 55%, rgba(0, 0, 0, 0.06)), color-mix(in srgb, var(--raised, var(--sheet)) 58%, transparent);
    box-shadow:
      inset 0 0 0 1px color-mix(in srgb, var(--accent) 12%, rgba(255, 255, 255, 0.1)),
      inset 0 1px 0 rgba(255, 255, 255, 0.15);
  }
  :global(:where(:root:not([data-layout="classic"]))) .model-btn::after {
    content: "";
    position: absolute;
    left: 30%;
    right: 30%;
    bottom: 1px;
    height: 1.5px;
    border-radius: 2px;
    background: var(--accent);
    box-shadow: 0 0 6px var(--accent);
    opacity: 0.8;
  }
  :global(:where(:root:not([data-layout="classic"]))) .composer :global(.mic:not(.armed)) {
    background: transparent;
    box-shadow: none;
    border-radius: 50%;
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]))) .send {
    position: relative;
    width: 38px;
    min-width: 38px;
    height: 38px;
    padding: 0;
    border-radius: 50%;
    justify-content: center;
    color: var(--on-accent);
    background: linear-gradient(180deg, #ffc678, var(--accent) 60%, #f0a040);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.4),
      var(--glow-main);
    transition:
      transform 140ms var(--p2-ease),
      filter 140ms,
      opacity 140ms;
  }
  :global(:where(:root:not([data-layout="classic"]))) .send:active {
    transform: scale(0.92);
  }
  :global(:where(:root:not([data-layout="classic"]))) .send:disabled {
    opacity: 0.45;
  }
  :global(:where(:root:not([data-layout="classic"]))) .send:not(.stop) .ico {
    display: block;
    width: 18px;
    height: 18px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .send .send-word {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  :global(:where(:root:not([data-layout="classic"]))) .send.stop {
    background: linear-gradient(180deg, rgba(255, 255, 255, 0.085), rgba(255, 255, 255, 0.015) 55%, rgba(0, 0, 0, 0.06)), color-mix(in srgb, var(--raised, var(--sheet)) 58%, transparent);
    color: var(--ink);
    box-shadow:
      inset 0 0 0 1.5px var(--ink2),
      inset 0 1px 0 rgba(255, 255, 255, 0.15);
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2nc {
    width: 100%;
    max-width: 440px;
    margin: 4px auto auto;
    padding: 0 2px 3vh;
    box-sizing: border-box;
  }
  /* Item 1061: with no model chip (the New chat page), the mic and Send keep to the right. (Item 1065: the page's
     project/model/effort chips are now the card's rows and the composer's .nc5-chips, screens1065.css.) */
  :global(:where(:root:not([data-layout="classic"]))) .composer:not(:has(.model-btn)) :global(.mic-wrap) {
    margin-left: auto;
  }
  :global(:where(:root:not([data-layout="classic"]))) .composer:not(:has(.model-btn)):not(:has(:global(.mic-wrap))) .p2-hwrap {
    margin-left: auto;
  }
  :global(:where(:root:not([data-layout="classic"]))) .p2nc-read {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    margin: 18px 6px 0;
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--dim);
  }

  /* -- the drawer and the sheets -- */
  :global(:where(:root:not([data-layout="classic"]))) .drawer {
    background: var(--sheet);
  }
  :global(:where(:root:not([data-layout="classic"]))) .recents-head {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 12px 0 4px;
    font-family: var(--mono);
    font-size: 10.5px;
    font-weight: 500;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--ink2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .recents-head::after {
    content: "";
    flex: 1;
    height: 1px;
    background: var(--line2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .chat-row,
  :global(:where(:root:not([data-layout="classic"]))) .new-row {
    border-radius: var(--r1);
  }
  :global(:where(:root:not([data-layout="classic"]))) .chat-row.here {
    background: var(--well);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .search {
    border-radius: var(--r1);
    background: var(--term);
    box-shadow: inset 0 0 0 1px var(--line2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .sheet {
    background: var(--raised);
    border-radius: 14px 14px 0 0;
    box-shadow:
      0 -1px 0 var(--line2),
      0 -8px 32px rgba(0, 0, 0, 0.4);
  }
  :global(:where(:root:not([data-layout="classic"]))) .menu {
    background: var(--sheet);
    border-radius: var(--r2);
    box-shadow: inset 0 0 0 1px var(--line);
  }
</style>
