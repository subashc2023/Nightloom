<script module lang="ts">
  /**
   * The pane he left, and when (nightshift backlog 109): reopening within
   * two minutes lands on it, later on the default. Module state rather
   * than `app`, since nothing outside this modal reads it; the modal is
   * unmounted on close, so the instance's own state cannot carry it.
   */
  let lastPane: { pane: string; closedAt: number } | null = null;
  export const REMEMBER_PANE_MS = 2 * 60 * 1000;
  /** The remembered pane if it was left within the window, else null. */
  export function recentPane(now = Date.now()): string | null {
    return lastPane && now - lastPane.closedAt <= REMEMBER_PANE_MS ? lastPane.pane : null;
  }
</script>

<script lang="ts">
  import { tip } from "./tip";
  import { buildLabel } from "./buildNumber";
  import { hourLabel } from "./nightshiftFace";
  import { setLinkPref, web as webTabs } from "./webtabs.svelte";
  import { STOP_SHAPES } from "./stopButton";
  import { setStopShape, stopPref } from "./stopShape.svelte";
  // Item 542: the layout, Filament IV or Classic (the look before item 525).
  import { LAYOUTS, classic, layout, setLayout } from "./layout.svelte";
  // Item 876: his default zoom — what ⌘0 returns to and where the top bar's zoom chip hides.
  import { ZOOM_STEPS, setZoomDefault, zoomLabel } from "./zoom";
  import { zoomNow } from "./zoomLevel.svelte";
  // Filament IV's accent and instrument light (item 571, stage 7).
  import { ACCENTS, LIGHTS, look, setAccent, setLight, applyLook } from "./settings/look.svelte";
  // Item 629/630: the new-chat layout and the motion colour, their own choices.
  import { NEW_CHATS, MOTION_INKS, setNewChat, setMotionInk } from "./settings/look.svelte";
  // Item 631: a slide when a segmented choice changes, one style for Settings.
  import { pickMotion as pickSlide } from "./settings/pickMotion";
  import { COMPOSER_ROWS, composerRow, setComposerRow } from "./composerRow.svelte";
  import { ASK_CARD_LOOKS, askCardLook, setAskCardLook } from "./askCardLook.svelte";
  import { CACHE_LOOKS, cacheLook, setCacheLook } from "./cacheLook.svelte";
  // Item 826: Touch ID unlock and the pre-arm card.
  import KeepersList from "./KeepersList.svelte";
  import BitwardenTouch from "./BitwardenTouch.svelte";
  import BitwardenPreArm from "./BitwardenPreArm.svelte";
  import CacheLookPreview from "./CacheLookPreview.svelte";
  // Item 589: the running step's motion in the turn trace.
  import { STEP_MOTIONS, stepMotion, setStepMotion, type StepMotion } from "./stepMotion.svelte";
  import StepMotionPreview from "./StepMotionPreview.svelte";
  // Item 632 (agent E, wave 5): the new-chat page's background.
  import { GROUND_STYLES, GROUND_MENU } from "./newChatGround";
  import { groundPick, setGroundPick } from "./newChatGroundPick.svelte";
  import GroundPreview from "./GroundPreview.svelte";
  import { wholeCardPicks } from "./settings/wholeCard";
  import { tabPlace } from "./tabPlace"; // Item 715: the view keeps its scroll across close and reopen.
  // End item 632.
  // Item 640: Settings offers Horizon, Radar and Default (Weft); a stored look
  // no longer offered shows as one more card, the earlier pick, until he picks.
  const groundCards = $derived.by(() => {
    if (GROUND_MENU.some((g) => g.id === groundPick.value)) return GROUND_MENU;
    const old = GROUND_STYLES.find((g) => g.id === groundPick.value);
    return old ? [...GROUND_MENU, { ...old, name: `${old.name} (earlier pick)` }] : GROUND_MENU;
  });
  // Item 617 (own block): Reply text — Line reveal or Word rise.
  import { REPLY_LOOKS, replyLook, setReplyLook } from "./replyLook.svelte";
  import ThinkingArrivalSample from "./ThinkingArrivalSample.svelte"; // Item 716 part 5: the real thinking block.
  import ReplyLookDemo from "./ReplyLookDemo.svelte"; // Item 716: the looping demo of each look.
  // End item 617.
  import ContextDial from "./ContextDial.svelte";
  import ImageToolCalls from "./ImageToolCalls.svelte"; // Item 823: the image tool's count.
  import { planDials, surfaceShares, paceLine, weekGone, resetsWhen } from "./settingsUsage";
  /** The Layout choice: the layout, then the accent again (no accent is stamped under Classic). */
  function pickLayout(l: (typeof LAYOUTS)[number]["id"]): void {
    setLayout(l);
    applyLook();
  }
  import {
    app,
    applyDraft,
    scheduleApply, // item 612: the Binary row (Subscription → Updates)
    currentModelId,
    fetchModels,
    openChatInstructions,
    openModelInstructions,
    refreshPlanUsage,
    refreshProviders,
    refreshSearchBackends,
    saveDreamPrefs,
    maybeBackfill,
    runDailyPass,
    setDailyPrefs,
    setPalette,
    setPrefs,
    setAutoLayers,
    useKnowledgeDir,
    useProjectsFolder,
    loadContextLimits,
    PALETTES,
    subagentRules,
    setDefaultRules,
    addToast,
  } from "./state.svelte";
  import * as api from "./api";
  /** A palette's name: "A" is Jarvis under Filament IV (item 628, his name
   *  for it; was "Filament IV", the layout's name too — labels only, the
   *  stored id stays "A"), and 1d4ca17's charcoal & amber under Classic
   *  (item 542; blocker 1700). */
  function paletteName(id: string): string {
    if (id === "A" && !classic()) return "Jarvis";
    return PALETTES.find((p) => p.id === id)?.name ?? id;
  }
  /** Item 630: a classic palette's own accent, the word after "&" in its name ("copper"). */
  function paletteAccent(id: string): string {
    const n = PALETTES.find((p) => p.id === id)?.name ?? "";
    return n.split("&")[1]?.trim() ?? "its own";
  }
  import { DEFAULT_USAGE_LIMITS, parseLimit } from "./autoPass";
  import { parseBackfillCap } from "./state/prefs.svelte";
  import { backfillSentence } from "./backfill";
  import {
    TOOL_VIEWS,
    TRANSCRIPT_FONTS,
    TRANSCRIPT_SIZES,
    setToolView,
    setTranscriptFont,
    setTranscriptSize,
    transcript,
  } from "./transcriptPrefs.svelte";
  import {
    CURATED,
    PROVIDER_NOTES,
    formatWindow,
    groupModels,
    instructionFileFor,
    modelInstructionFile,
    modelOfInstructionFile,
    modelsFor,
    providerLabel,
    type ModelEntry,
    type ModelSection,
  } from "./catalog";
  import { modelList, saveModelList } from "./modelList.svelte";
  import { addModel as addListModel, moveModel, removeModel } from "./modelList";
  import type { CouncilTurnRow, Note, ProviderCredit, ProviderInfo, RemoteStatus, SearchBackendInfo, UsageSummary } from "./types";
  import {
    awayHeadline,
    awaySetAll,
    markAllState,
    unmarkAllPrompt,
    awaySetProject,
    awaySetUrl,
    awayStatus,
    awaySyncNow,
    clock12,
    markedLine,
    orderedProjects,
    remoteSelfTest,
    selfTestLine,
    tokenLine,
    urlProblem,
    type AwayStatus,
    type SelfTest,
  } from "./awaySettings";
  import {
    addPhoneLine,
    awayPathLine,
    awayPathOk,
    macPathLine,
    macPathOk,
    maskedLink,
    phoneWanted,
    remoteNavLine,
  } from "./phoneSettings";
  import PhoneKeys from "./PhoneKeys.svelte";
  import {
    MAX_SEATS as COUNCIL_MAX_SEATS,
    MIN_SEATS as COUNCIL_MIN_SEATS,
    loadCouncilPrefs,
    saveCouncilPrefs,
    type CouncilMode,
    type CouncilPrefs,
  } from "./council";
  import { exactTime, relativeTime } from "./time";
  import { dreamEngineRows, dreamModelPills, dreamSentence } from "./dreamRows";
  import { chatName, loadNotifyPrefs, notifyUsageRefreshed, saveNotifyPrefs, type NotifyPrefs } from "./notify";
  import {
    COST_PANE,
    USAGE_COST_GROUP,
    USAGE_PANE,
    canonicalPane,
    groupKey,
    openingPane,
    readStamp,
    refreshUsageAndCost,
    settingsGroups,
  } from "./settingsUsage";
  import { loadSleepPrefs, saveSleepPrefs, type SleepPrefs } from "./sleep";
  import { checkCli, cli, curatedAnthropic, setAutoUpdate } from "./cliUpdate.svelte";
  import { cliNoticeDetail } from "./cliUpdate";
  import CliUpdateActions from "./CliUpdateActions.svelte";
  import SettingsGroup from "./settings/SettingsGroup.svelte";
  import SettingRow from "./settings/SettingRow.svelte";
  // Item 1120: Settings → Accounts (Claude and ChatGPT sign-in).
  import AccountsPane from "./settings/AccountsPane.svelte";
  import { rows as accountRows } from "./settings/accounts.svelte";
  import { navLine as accountsNavLine } from "./settings/accountsPane";
  // Item 800: saved message prompts with blanks.
  import { blankWords, AUTO_BLANKS } from "./savedPrompts";
  import {
    saved as savedPrompts,
    loadSaved,
    startEdit as startPromptEdit,
    setDraft as setPromptDraft,
    draftDirty as promptDraftDirty,
    draftProblem as promptDraftProblem,
    saveDraft as savePromptDraft,
    discardDraft as discardPromptDraft,
    trashPrompt,
    untrashPrompt,
    restorePromptVersion,
    movePrompt,
  } from "./savedPromptsStore.svelte";
  import {
    CONTROLS as SUB_CONTROLS,
    GROUPS as SUB_GROUPS,
    controlMatches,
    filterWords,
    handoffSummary,
    matchCount,
    matchingControls,
    modelsSummary,
    subagentsSummary,
    updatesSummary,
    cacheSummary,
    bitwardenSummary,
    type GroupId as SubGroupId,
  } from "./settings/subscriptionPane";
  import { keepWarm, loadHold, loadKeepWarmDefault, rescoreHold, setHoldRule, setHoldSleep, setKeepWarmDefault } from "./keepWarm.svelte";
  import { autoCompactDefaults, loadAutoCompactDefault, setAutoCompactDefault } from "./autoCompact.svelte";
  // Item 1246: Settings → Tuning, values read at use time (no build to change one).
  import { loadTuning, refreshPrices, resetAllTuning, resetTuningField, setTuningField, tuning } from "./settings/tuning.svelte";
  import { changed as tuningChanged, defaultWords as tuningDefault, pricesWords, shown as tuningShown, usdWords, tuningSummary, type TuningField } from "./settings/tuning";
  import { AUTO_COMPACT_LABEL, autoCompactSubline } from "./autoCompact";
  import { flyWarm, loadFlyWarm, setFlyWarm } from "./flyWarm.svelte";
  import { FLY_WARM_LABEL, flyWarmSubline } from "./flyWarm";
  import { boardWords, liveOvertake, nameIn, overtakeWords, ruleWords, sleepSource } from "./holdRule";
  import { hourWords, keeperRows } from "./keepWarm";
  import { paneFilter, setPaneFilter, setOpen } from "./settings/paneState.svelte";
  // Item 844: the search box at the top of the nav.
  import { paneTitle, searchSettings, settingsIndex, type SettingHit } from "./settings/searchIndex";
  import {
    WRAP_UP,
    clearDefaultReadOrder,
    defaultMessage as handoffDefaultMessage,
    defaultReadOrder,
    hasOwnDefaultMessage,
    hasOwnDefaultReadOrder,
    replacedMessage,
    restoreReplacedMessage,
    hasOwnThreshold as hasOwnHandoffThreshold,
    reconsider as reconsiderHandoff,
    setDefaultReadOrder,
    setDefaultMessage as setHandoffDefaultMessage,
    setThreshold as setHandoffThreshold,
    threshold as handoffThreshold,
    cap as handoffCap,
    setCap as setHandoffCap,
  } from "./handoff.svelte";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { isMac } from "./platform";
  import Icon from "./Icon.svelte";
  import FilamentMark from "./FilamentMark.svelte"; // Item 716: the real controls in the Composer row previews.
  import CopyButton from "./CopyButton.svelte";
  import { COPIED_MS } from "./copyIcon";
  import Kbd from "./Kbd.svelte";
  import { OFFERED_STYLES, chosenArrival, play as playArrival, setChosenArrival, type ArrivalStyle } from "./thinkingArrival";
  import { reducedMotion } from "./sendMotion";
  import {
    DURATION as MOTION_MS,
    OFFERED_MOTIONS,
    chosenMotion,
    prepareDelete,
    prepareRewind,
    setChosenMotion,
    type MotionKind,
    type MotionStyle,
  } from "./messageMotion";
  import { REMOVED_PLACEHOLDER } from "./edit";
  import { setTypedMathOn, typedMathPrefs } from "./typedMathPrefs.svelte";
  import { replyPagePrefs, setPagesCollapsed } from "./replyPagePrefs.svelte";
  import { KIT_NAMES } from "./pageKit";
  // Item 768: wrap up while the cache is warm; the cold-return chip.
  import { MODES as WARM_MODES, modeLabel as warmModeLabel, isMode as isWarmMode } from "./warmWrap";
  import { setWarmMinTokens, setWarmMode, warmWrap } from "./warmWrap.svelte";
  import { allowSource, checkReach, home, homeProject, refreshHome, refreshReach, refreshSources, saveBrief, setBriefDraft, setReach, setSource } from "./home.svelte";
  import { MESSAGES_STEP, isRead, sourceButton, sourceStatusWords, sourcesSummary } from "./homeSources";
  import { REACH_GROUPS, reachName, reachNote, reachStatusWords, reachSummary } from "./home";
  import HomeJobs from "./HomeJobs.svelte";
  // Item 795: Quick Entry's shortcut recorder.
  import QuickEntrySetting from "./QuickEntrySetting.svelte";
  // Item 767: Outside control's switch and its nav word.
  import DoorSetting from "./DoorSetting.svelte";
  import { doorWord } from "./door";
  import { door, loadDoorCard } from "./door.svelte";
  void loadDoorCard();
  // Item 848: the System → Quick Entry row says the shortcut.
  import { shortcutLabel } from "./quickEntry";
  import { quickEntry } from "./quickEntry.svelte";
  import { revealFolder } from "./state.svelte";

  /**
   * Redesigned 2026-09-13 (nightshift surface-redesign-2026-09-13, canvas
   * rows 4 and 6; blockers 032–034): the nav carries each row's key state,
   * the pane header carries the picker switch and the ×, the API key card
   * leads only until a key exists and then folds to one line at the foot,
   * and the model picker is rows — checkbox · id · default · dated releases
   * · context window — under a strip of everything that is on, in the
   * picker's order. `candidates`, `modelOn`, `toggleModel`, `setSection` and
   * `showFolded` are untouched: the order rule and the pin rule live there.
   */

  // Opens on the pane a round trip asked for — back from a model's
  // instruction file — else on the pane he left within the last two
  // minutes (backlog 109), else on the top pane, Usage & Cost → Usage (was
  // the rail's provider until 2026-09-25; `openingPane` says why). `cost`
  // is its own tab again (backlog 206), so a remembered Cost reopens there.
  let selected = $state(openingPane(app.settingsOpenOn, recentPane()));
  app.settingsOpenOn = null;
  onDestroy(() => {
    lastPane = { pane: selected, closedAt: Date.now() };
  });
  // Appearance → Animations (nightshift backlog 395): the thinking block's
  // arrival, A or B, stored by thinkingArrival.ts and read at each arrival.
  let arrival = $state<ArrivalStyle>(chosenArrival());
  const arrivalBlock: Record<string, HTMLElement | null> = {};
  const arrivalFrom: Record<string, HTMLElement | null> = {};
  /** Each card's running preview, by look: the cards replay side by side (item 413). */
  const stopPreview: Partial<Record<ArrivalStyle, () => void>> = {};
  /** Play a look on its card's sample block, its streak leaving from the card's own composer. */
  function previewArrival(style: ArrivalStyle) {
    stopPreview[style]?.();
    delete stopPreview[style];
    // Item 716 part 5: the look plays on the real block's `.activity`, the node a reply's own arrival plays on.
    const node = arrivalBlock[style]?.querySelector<HTMLElement>(".activity") ?? null;
    if (!node) return;
    stopPreview[style] = playArrival(node, reducedMotion() ? "fade" : style, 0, null, arrivalFrom[style] ?? null);
  }
  function pickArrival(style: ArrivalStyle) {
    arrival = style;
    setChosenArrival(style);
    previewArrival(style);
  }
  onDestroy(() => Object.values(stopPreview).forEach((f) => f?.()));
  // Item 610: the Thinking motion's previews loop on their own (the trace's
  // CSS); Preview, or picking one, starts that card's loop over.
  let motionRun = $state<Partial<Record<StepMotion, number>>>({});
  const motionStill = reducedMotion();
  function replayStepMotion(m: StepMotion) {
    motionRun[m] = (motionRun[m] ?? 0) + 1;
  }
  function pickStepMotion(m: StepMotion) {
    setStepMotion(m);
    replayStepMotion(m);
  }

  // The rewind and delete picks (396 + 397 pass 2, his yes 2026-10-19,
  // default A for both). Each choice card holds a small thread; Preview
  // runs the real prepare → change → commit on it, as Transcript does,
  // then puts the thread back once the motion is over.
  let motionPick = $state<Record<MotionKind, MotionStyle>>({ rewind: chosenMotion("rewind"), delete: chosenMotion("delete") });
  /** Which sample threads are showing the changed state, by `kind:style`. */
  let motionDone = $state<Record<string, boolean>>({});
  const motionView: Record<string, HTMLElement | null> = {};
  const motionBox: Record<string, HTMLElement | null> = {};
  const motionReset: Record<string, ReturnType<typeof setTimeout>> = {};
  const MOTION_KINDS: { kind: MotionKind; title: string; note: string }[] = [
    { kind: "rewind", title: "Rewinding a message", note: "How the thread goes back when you rewind to one of your messages." },
    { kind: "delete", title: "Deleting a message", note: "How one of your messages leaves the context when you delete it." },
  ];
  async function previewMotion(kind: MotionKind, style: MotionStyle) {
    const key = `${kind}:${style}`;
    clearTimeout(motionReset[key]);
    if (motionDone[key]) {
      motionDone[key] = false;
      await tick();
    }
    const prep = kind === "rewind" ? prepareRewind : prepareDelete;
    const m = prep(motionView[key], 1, { style, composer: motionBox[key] ?? null });
    motionDone[key] = true;
    await tick();
    m?.commit();
    const ms = reducedMotion() ? MOTION_MS[kind].fade : MOTION_MS[kind][style];
    // A held frame (the harness's `__messageMotionHold`) never ends, so the thread is left changed under it.
    if (typeof (window as unknown as { __messageMotionHold?: number }).__messageMotionHold === "number") return;
    motionReset[key] = setTimeout(() => (motionDone[key] = false), ms + 900);
  }
  function pickMotion(kind: MotionKind, style: MotionStyle) {
    motionPick[kind] = style;
    setChosenMotion(kind, style);
    void previewMotion(kind, style);
  }
  onDestroy(() => Object.values(motionReset).forEach(clearTimeout));

  // The previews play themselves (item 413, his ask 2026-10-25: "automatically
  // running every like 2-3 seconds"): while Animations is the pane shown,
  // every card replays each `PREVIEW_EVERY_MS`, staggered a little so they
  // do not all fire at once. Preview still replays one at once.
  const PREVIEW_EVERY_MS = 2500;
  const PREVIEW_STAGGER_MS = 180;
  $effect(() => {
    if (selected !== "animations") return;
    const timers: ReturnType<typeof setTimeout>[] = [];
    const round = () => {
      const plays: (() => void)[] = [
        ...OFFERED_STYLES.map((st) => () => previewArrival(st.id)),
        ...MOTION_KINDS.flatMap((mk) => OFFERED_MOTIONS[mk.kind].map((st) => () => void previewMotion(mk.kind, st.id))),
      ];
      timers.length = 0; // the last round's have all fired by now
      plays.forEach((play, i) => timers.push(setTimeout(play, i * PREVIEW_STAGGER_MS)));
    };
    const first = setTimeout(round, 400);
    const every = setInterval(round, PREVIEW_EVERY_MS);
    return () => {
      clearTimeout(first);
      clearInterval(every);
      timers.forEach(clearTimeout);
    };
  });
  let keyDraft = $state("");
  let keyBusy = $state(false);
  let keyError = $state<string | null>(null);
  let filter = $state("");
  let addDraft = $state("");
  /** Fold groups the user has opened, keyed by the canonical id they fold into. */
  let expanded = $state<Record<string, boolean>>({});
  /** The demoted key row's Replace… — shows the card again at the foot. */
  let replacing = $state(false);

  // One selection across both nav groups, with search backends namespaced so
  // a backend and a provider can never collide on a bare name.
  const searchSel = $derived(
    selected.startsWith("search:")
      ? (app.searchBackends.find((b) => b.name === selected.slice(7)) ?? null)
      : null,
  );
  const provider = $derived(
    searchSel ? undefined : app.providers.find((p) => p.kind === selected),
  );

  /**
   * Where this key sits in the chain. Worth a sentence rather than a badge:
   * a spare that is never reached looks identical to a key that does nothing,
   * and the difference is the reason to have set it.
   */
  function chainNote(b: SearchBackendInfo): string {
    if (b.order === null) return "";
    if (b.order === 1) return " Searches are sent here first.";
    const ahead = app.searchBackends
      .filter((o) => o.order !== null && o.order < b.order!)
      .map((o) => o.label)
      .join(" and ");
    return ` Held in reserve: searches go here if ${ahead} cannot answer.`;
  }
  const fetchState = $derived(app.modelFetch[selected]);

  void refreshSearchBackends();

  /** Everything checkable for the selected provider: curated ∪ custom ∪ fetched. */
  const candidates = $derived.by(() => {
    const seen = new Set<string>();
    const all: string[] = [];
    // Fetched before custom, deliberately. `customModels` is also the *storage*
    // for "this id is on", so an id that came from the API lands in it the
    // moment it is switched on — and with custom read first, turning a chip on
    // moved it (and its whole family, which sorts by its first member's index)
    // to the top of the list under the user's cursor. Read in the order the
    // lists were *sourced* and a toggle changes nothing but the chip.
    for (const m of [
      ...(CURATED[selected] ?? []),
      ...(app.modelLists[selected] ?? []),
      ...(app.prefs.customModels[selected] ?? []),
    ]) {
      if (!seen.has(m)) {
        seen.add(m);
        all.push(m);
      }
    }
    const q = filter.trim().toLowerCase();
    return q ? all.filter((m) => m.toLowerCase().includes(q)) : all;
  });

  /** The same list folded by release tag and split into families. */
  const sections = $derived(groupModels(candidates));
  const onCount = $derived(
    sections.reduce(
      (n, s) => n + s.entries.filter((e) => modelOn(selected, e.id)).length,
      0,
    ),
  );

  // Opening a provider's pane fetches its live model list once (if it has a key).
  $effect(() => {
    if (provider?.available) void fetchModels(selected);
  });

  /**
   * The per-model instruction files (nightshift backlog 044): every
   * `~/.nightloom/models/*.md`, read when the modal opens for the nav's
   * count and again whenever the pane is shown, since the editor may have
   * added or emptied one in between. Listed by id rather than file name —
   * the `__` in the name is the `/` of a router id.
   */
  let modelFiles = $state<Note[]>([]);
  async function refreshModelFiles() {
    try {
      modelFiles = await api.listNotes("models");
    } catch {
      modelFiles = [];
    }
  }
  void refreshModelFiles();
  $effect(() => {
    if (selected === "models") void refreshModelFiles();
  });
  /**
   * The Chat instructions (nightshift backlog 102): one file beside the
   * models' folder, `~/.nightloom/CHAT.md`, read by chats of the Chat kind.
   * Its path for the card, and whether it has anything in it — read the
   * way the editor reads it, so a missing file is empty text, not an error.
   */
  let chatPath = $state<string | null>(null);
  let chatBytes = $state<number | null>(null);
  async function refreshChatFile() {
    try {
      chatPath = await api.chatInstructionsPath();
      const text = await api.readNote("chat", "CHAT.md");
      chatBytes = new TextEncoder().encode(text).length;
    } catch {
      chatBytes = null;
    }
  }
  void refreshChatFile();
  $effect(() => {
    if (selected === "models") void refreshChatFile();
  });
  /**
   * The practices layer (nightshift item 738): how he works, in every chat,
   * from `~/.claude/practices/nightloom-chat.md`. One switch for all chats,
   * kept by the backend and read at each connect — a running chat takes a
   * flip at its next cold moment, like a changed file.
   */
  let practices = $state<api.PracticesLayer | null>(null);
  async function refreshPractices() {
    try {
      practices = await api.practicesLayer();
    } catch {
      practices = null;
    }
  }
  void refreshPractices();
  $effect(() => {
    if (selected === "models") void refreshPractices();
  });
  async function flipPractices(on: boolean): Promise<void> {
    try {
      practices = await api.setPracticesLayer(on);
    } catch (e) {
      addToast(`Practices: ${e}`);
      void refreshPractices();
    }
  }
  /** The model the "+ add" control names: the rail's, by the same rule the
   *  popover's pencil uses. */
  const addModel = $derived(currentModelId());
  /** Whether the current model already has a file — then "+ add" is "edit". */
  const addExists = $derived(
    !!addModel && modelFiles.some((f) => f.name === modelInstructionFile(addModel)),
  );

  /**
   * The any-model picker (nightshift backlog 053): a provider and a model
   * chosen here rather than in the popover, so Fable's file can be read or
   * started while the chat is on Opus. The provider list is every one the
   * app knows plus the Claude Code engine, which is not a provider but has
   * files of its own (named after the alias the picker sends). The model
   * list is what the provider's Settings pane would show — curated, fetched
   * where a key exists, custom — plus its default, since a chat may be on
   * that without it appearing anywhere; and an id in none of those can be
   * typed, because some providers only list with a key. The file is
   * `modelInstructionFile(id)`: the one rule, the same the preamble reads.
   */
  const AGENT_KIND = "claude-code";
  /** The model select's "type one instead" row; not a model id. */
  const OTHER = "<other>";
  let pickProvider = $state(
    app.draft.engine === "claude-code"
      ? AGENT_KIND
      : app.draft.provider || app.providers[0]?.kind || "",
  );
  let pickModel = $state("");
  let pickOther = $state(false);
  let pickText = $state("");
  let pickBusy = $state(false);
  let pickError = $state<string | null>(null);
  const pickProviders = $derived([
    ...app.providers.map((p) => ({ kind: p.kind, label: providerLabel(p.kind) })),
    { kind: AGENT_KIND, label: "Subscription engine" },
  ]);
  const pickModels = $derived.by(() => {
    if (pickProvider === AGENT_KIND) return modelList.models;
    const p = app.providers.find((p) => p.kind === pickProvider);
    const seen = new Set<string>();
    const all: string[] = [];
    // The same sources in the same order as `candidates` above, and the
    // provider's default last if it is in none of them.
    for (const m of [
      ...(CURATED[pickProvider] ?? []),
      ...(app.modelLists[pickProvider] ?? []),
      ...(app.prefs.customModels[pickProvider] ?? []),
      ...(p?.default_model ? [p.default_model] : []),
    ]) {
      if (!seen.has(m)) {
        seen.add(m);
        all.push(m);
      }
    }
    return all;
  });
  // A provider with a key has its live list fetched once, as opening its
  // pane does — the same `fetchModels`, so the two never disagree.
  $effect(() => {
    const p = app.providers.find((p) => p.kind === pickProvider);
    if (p?.available) void fetchModels(pickProvider);
  });
  // The model follows the provider: the first of the new list, or the text
  // field when the list is empty (OpenAI-compatible with nothing added).
  // `untrack` so a pick of our own does not re-run this.
  $effect(() => {
    const list = pickModels;
    untrack(() => {
      if (!list.includes(pickModel)) {
        pickModel = list[0] ?? "";
        pickOther = list.length === 0;
      }
    });
  });
  function pickModelChanged(e: Event) {
    const v = (e.currentTarget as HTMLSelectElement).value;
    if (v === OTHER) {
      pickOther = true;
    } else {
      pickOther = false;
      pickModel = v;
    }
    pickError = null;
  }
  /** The id the picker names, whichever way it was chosen. */
  const pickId = $derived((pickOther ? pickText : pickModel).trim());
  /** Its file, when one exists — the dot, the size, and Open over Create. */
  const pickFile = $derived(
    pickId ? (modelFiles.find((f) => f.name === modelInstructionFile(pickId)) ?? null) : null,
  );
  /**
   * Open the picked pair's file, creating it first when there is none: one
   * header line naming the pair, written by the note call the editor's own
   * Save uses, then the editor on the same path the current-model row
   * opens. `api.saveNote` directly rather than the store's: the store's
   * re-connects the chat, and a header for a model the chat is not on is a
   * no-op there while the editor's Save re-connects anyway.
   */
  async function openPicked() {
    if (!pickId || pickBusy) return;
    if (!pickFile) {
      pickBusy = true;
      pickError = null;
      try {
        const { name, header } = instructionFileFor(pickProvider, pickId);
        await api.saveNote("models", name, header);
        await refreshModelFiles();
      } catch (e) {
        pickError = String(e);
        return;
      } finally {
        pickBusy = false;
      }
    }
    openModelInstructions(pickId, "settings");
  }

  /**
   * The usage ledger (nightshift backlog 045): what Claude Code has cost,
   * read from `~/.claude/usage-ledger.csv` and priced by the rates table
   * beside it — the user-global collector's files, never written here.
   * Read once when the modal opens, for the nav's 7-day figure, and again
   * whenever the pane is shown, since the collector runs on its own clock.
   * A missing ledger is `available: false` with the reason, not a failure;
   * a failed call reads as the same thing so Settings still opens.
   */
  let usage = $state<UsageSummary | null>(null);
  /** When this modal last read the ledger (backlog 153: each half says when it was read). */
  let ledgerReadAt = $state<Date | null>(null);
  /** When this modal last asked for the plan's two windows. */
  let planReadAt = $state<Date | null>(null);
  async function refreshUsage() {
    try {
      usage = await api.usageLedger();
      ledgerReadAt = new Date();
    } catch (e) {
      usage = {
        available: false,
        reason: String(e),
        dir: "~/.claude",
        collector: "~/.claude/usage-ledger.py",
        first_date: null,
        last_date: null,
        updated_at: null,
        today: null,
        week: null,
        month: null,
        surfaces: null,
        unpriced_models: [],
      };
    }
  }
  void refreshUsage();
  // Either Usage & Cost tab (backlog 206) reads the ledger and asks for a
  // fresh plan sample, the top bar's own reading — the nav rows show a
  // figure from each, so both are read whichever tab is open.
  $effect(() => {
    if (selected === USAGE_PANE || selected === COST_PANE) {
      // Untracked (item 571): `refreshPlanUsage` reads `app.planUsage`
      // before its first await and then writes it, so a tracked call made
      // this effect its own trigger — the plan was re-read without end
      // while either tab was open (the 571 harness froze on it).
      untrack(() => {
        void refreshUsage();
        void refreshPlanUsage().then(() => (planReadAt = new Date()));
      });
    }
  });
  // The button: run the collector now rather than wait for its six-hourly
  // turn, and — since backlog 153, kept by 206's two tabs — re-read the
  // plan gauges (the CLI's print-mode `/usage`: zero tokens, ~12 s) and the
  // provider credits in the same press, so both tabs are current whichever
  // one it was pressed on. The tab says so while it runs — and, since he pressed it (nightshift
  // backlog 116), a native banner when it lands, focused or not, whose
  // click opens this pane. The periodic refresh never posts one: it does
  // not come through here.
  let usageRefreshing = $state(false);
  let usageRefreshNote = $state<string | null>(null);
  async function refreshUsageNow() {
    if (usageRefreshing) return;
    usageRefreshing = true;
    usageRefreshNote = null;
    let error: string | null = null;
    try {
      const r = await refreshUsageAndCost({
        ledger: () => api.refreshUsageLedger(),
        plan: () => refreshPlanUsage(true),
        credits: () => refreshCredits(),
      });
      planReadAt = r.readAt;
      if (r.usage) {
        usage = r.usage;
        ledgerReadAt = r.ledgerReadAt;
        usageRefreshNote = "Collector run, plan and credits re-read; Usage and Cost are both current.";
      } else {
        error = r.error;
        usageRefreshNote = `The collector failed (${r.error}); the plan and the credits were re-read.`;
      }
    } finally {
      usageRefreshing = false;
    }
    void notifyUsageRefreshed(usage, app.planUsage, error, notifyPrefs);
  }
  /** Dollars as the ledger's own report prints them: two places, grouped. */
  function usd(n: number): string {
    return "$" + n.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  }
  /** One model's dollars in one window, or a dash when it had no traffic there. */
  function usdOf(w: { by_model: { model: string; usd: number; unpriced: boolean }[] } | null, model: string): string {
    const m = w?.by_model.find((x) => x.model === model);
    if (!m) return "–";
    return m.unpriced ? "unpriced" : usd(m.usd);
  }
  /** Every model with traffic in the 30-day window, in that window's order (largest first). */
  const usageModels = $derived(usage?.month?.by_model.map((m) => m.model) ?? []);
  /** A surfaces percent, or a dash for a blank cell. */
  function pct(n: number | null): string {
    return n === null ? "–" : `${n}%`;
  }
  /** The plan card (backlog 127): the top bar's reading, said in full. */
  const plan = $derived(app.planUsage && app.planUsage.source !== "none" ? app.planUsage : null);
  const planWhere = $derived(
    !plan
      ? ""
      : plan.source === "turn"
        ? "the last Claude Code turn's rate-limit event"
        : plan.source === "desktop"
          ? "the Claude app's sample"
          : "the CLI's /usage cache",
  );
  const planAge = $derived(
    !plan || plan.age_seconds == null
      ? "age unknown"
      : plan.age_seconds < 90
        ? "sampled just now"
        : `sampled ${Math.round(plan.age_seconds / 60)} min ago`,
  );
  function resetsAt(iso: string | null): string {
    if (!iso) return "reset time unknown";
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? "reset time unknown" : `resets ${exactTime(d)}`;
  }

  function size(bytes: number): string {
    if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${bytes} B`;
  }

  // Item 800: the saved-prompts pane's own folds and confirms.
  void loadSaved();
  const livePrompts = $derived(savedPrompts.list.filter((p) => !p.deleted));
  const trashedPrompts = $derived(savedPrompts.list.filter((p) => !!p.deleted));
  let promptDiscardArmed = $state(false);
  let promptDeleteArmed = $state<string | null>(null);
  let promptVersionsOpen = $state<string | null>(null);

  function select(kind: string) {
    selected = canonicalPane(kind);
    keyDraft = "";
    keyError = null;
    filter = "";
    addDraft = "";
    replacing = false;
    // The nav column scrolls, and a pane picked by key (backlog 109) can
    // sit past its edge — ⌘7 at the bottom while the column shows the
    // providers, ⌘1 at the top while it shows Palette. Bring the row in
    // (his ask, 2026-09-16); `nearest` leaves a visible row where it is.
    void tick().then(() =>
      navEl?.querySelector<HTMLElement>(".nav-item.active")?.scrollIntoView({ block: "nearest" }),
    );
  }
  let navEl = $state<HTMLElement | null>(null);
  // Item 763: the Home pane's discard is two clicks, and the pane re-reads Home when opened.
  let briefDiscardArmed = $state(false);
  $effect(() => {
    if (selected === "home")
      untrack(() => {
        void refreshHome();
        // Item 804: what Home can reach, from the last check.
        void refreshReach();
        // Item 808: the Mac's own stores, status only.
        void refreshSources();
      });
  });
  // Item 808: a status changes in System Settings or in macOS's dialog, so
  // the rows are re-read whenever the window comes back to the front.
  $effect(() => {
    if (selected !== "home") return;
    const again = () => {
      if (document.visibilityState === "visible") void refreshSources();
    };
    window.addEventListener("focus", again);
    document.addEventListener("visibilitychange", again);
    return () => {
      window.removeEventListener("focus", again);
      document.removeEventListener("visibilitychange", again);
    };
  });
  // Item 808: the phone asked while Settings was already open — go to Home
  // and bring the asked row into view.
  $effect(() => {
    const want = app.settingsOpenOn;
    if (want === null) return;
    untrack(() => {
      selected = want;
      app.settingsOpenOn = null;
    });
  });
  $effect(() => {
    const id = home.sourceAsked;
    if (selected !== "home" || id === null || home.sources === null) return;
    requestAnimationFrame(() => document.getElementById(`home-source-${id}`)?.scrollIntoView({ block: "center" }));
  });

  /** Which of the key card's states a provider is in. */
  function keyState(p: ProviderInfo): "stored" | "env" | "local" | "none" {
    if (p.key_source === "stored") return "stored";
    if (p.key_source === "env") return "env";
    return p.kind === "openai-chat" ? "local" : "none";
  }
  /** The nav's mono state for a provider row. */
  function navState(p: ProviderInfo): { cls: string; text: string } {
    switch (keyState(p)) {
      case "stored":
        return { cls: "ok", text: "key" };
      case "env":
        return { cls: "env", text: "env" };
      case "local":
        return { cls: "", text: "local" };
      default:
        return { cls: "", text: "no key" };
    }
  }

  /**
   * The strip at the top of the Models card: every id that is on, in the
   * order the popover lists them — `modelsFor` is the popover's own list, so
   * the two can never disagree.
   */
  const pickerOrder = $derived(
    provider ? modelsFor(provider.kind, app.prefs, provider.default_model) : [],
  );
  const total = $derived(sections.reduce((n, s) => n + s.entries.length, 0));

  // Context windows for the rows and their snapshots; blank when unknown.
  $effect(() => {
    if (!provider) return;
    const ids = sections.flatMap((s) => s.entries.flatMap((e) => [e.id, ...e.folded]));
    void loadContextLimits(provider.kind, ids);
  });
  const windows = $derived(provider ? (app.contextLimits[provider.kind] ?? {}) : {});

  function close() {
    app.showSettings = false;
  }

  /**
   * The native folder dialog, opened at the current vault so "choose folder"
   * starts where the user last was rather than at a project they are not
   * thinking about.
   */
  async function pickKnowledge() {
    const picked = await api.pickFolder(
      "Choose a knowledge base folder",
      app.knowledge?.dir,
    );
    if (picked) await useKnowledgeDir(picked);
  }

  /** The picker for where new projects go, opened at the current folder. */
  async function pickProjectsFolder() {
    const picked = await api.pickFolder(
      "Choose where new projects go",
      app.projectsFolder?.dir,
    );
    if (picked) await useProjectsFolder(picked);
  }

  function railVisible(kind: string): boolean {
    return !app.prefs.hiddenProviders.includes(kind);
  }
  function toggleRail(kind: string) {
    setPrefs((p) => {
      const i = p.hiddenProviders.indexOf(kind);
      if (i >= 0) p.hiddenProviders.splice(i, 1);
      else p.hiddenProviders.push(kind);
    });
  }

  /** A model is "on" when the rail dropdown would offer it. */
  function modelOn(kind: string, model: string): boolean {
    if ((CURATED[kind] ?? []).includes(model)) {
      return !(app.prefs.hiddenModels[kind] ?? []).includes(model);
    }
    return (app.prefs.customModels[kind] ?? []).includes(model);
  }
  function toggleModel(kind: string, model: string) {
    setPrefs((p) => {
      if ((CURATED[kind] ?? []).includes(model)) {
        const hidden = (p.hiddenModels[kind] ??= []);
        const i = hidden.indexOf(model);
        if (i >= 0) hidden.splice(i, 1);
        else hidden.push(model);
      } else {
        const custom = (p.customModels[kind] ??= []);
        const i = custom.indexOf(model);
        if (i >= 0) custom.splice(i, 1);
        else custom.push(model);
      }
    });
  }

  // ---- the dream row (nightshift backlog 071) ----
  //
  // Which engine and model a dream (and the capture pass, the same knob —
  // blocker 054) runs on, as rows and pills rather than a dropdown and a
  // typed id. Presentation only: the preference is still `provider` (a
  // provider kind, the Claude Code engine's `DREAM_ENGINE`, or "" for the
  // rail's connection) and `model` ("" for the engine's default), and
  // `passTargetFor` reads it as before. The rows and pills are built by
  // `dreamRows.ts`, which the suite pins.

  const dreamEngines = $derived(dreamEngineRows(app.providers, app.draft));
  const dreamModels = $derived(
    dreamModelPills(app.dreamPrefs.provider, app.dreamPrefs.model, app.providers, app.prefs),
  );
  const backfillLine = $derived(
    backfillSentence(app.backfill, app.dreamPrefs.backfill, app.backfilling),
  );
  const dreamSummary = $derived(
    dreamSentence(dreamEngines, app.dreamPrefs.provider, app.dreamPrefs.model, app.draft),
  );

  function pickDreamEngine(value: string) {
    if (value === app.dreamPrefs.provider) return;
    app.dreamPrefs.provider = value;
    // The model lists differ per engine (an alias is not a provider id), so
    // a change of engine starts from that engine's default.
    app.dreamPrefs.model = "";
    saveDreamPrefs();
  }
  function pickDreamModel(value: string) {
    app.dreamPrefs.model = value;
    saveDreamPrefs();
  }

  // The turn-end banner's switches (nightshift backlog 079): read from
  // localStorage when the modal opens, written on each change; `notify.ts`
  // reads the store again at each turn, so nothing here needs to be live.
  let notifyPrefs = $state<NotifyPrefs>(loadNotifyPrefs());
  /** Item 848: how many of the three banners are on, for the nav row. */
  const notifyOn = $derived([notifyPrefs.turnEnd, notifyPrefs.needsYou, notifyPrefs.usageRefresh].filter(Boolean).length);
  function setNotify(key: keyof NotifyPrefs, on: boolean) {
    notifyPrefs = { ...notifyPrefs, [key]: on };
    saveNotifyPrefs(notifyPrefs);
  }

  // The phone page over the tailnet (nightshift backlog 091, Shape B):
  // the listener's switch lives in Rust (`remote.rs`), so the card reads
  // its state on open and after every change rather than keeping one of
  // its own. Off by default; nothing binds until the switch is thrown.
  let remote = $state<RemoteStatus | null>(null);
  let remoteBusy = $state(false);
  let remoteError = $state<string | null>(null);
  let remotePort = $state("");
  let remoteRevealed = $state(false);
  // The token's Copy (item 402: the copy icon, a check for COPIED_MS). Straight
  // to the clipboard, as before — not through the clip ring's history.
  let tokenCopied = $state(false);
  async function copyToken(): Promise<void> {
    try {
      if (!navigator.clipboard || !remote?.token) return;
      await navigator.clipboard.writeText(remote.token);
      tokenCopied = true;
      setTimeout(() => (tokenCopied = false), COPIED_MS);
    } catch {
      // The webview refused the clipboard; nothing to show but the button.
    }
  }
  async function remoteRun(call: () => Promise<RemoteStatus>) {
    if (remoteBusy) return;
    remoteBusy = true;
    remoteError = null;
    try {
      remote = await call();
      remotePort = String(remote.port);
    } catch (e) {
      remoteError = String(e);
      // Item 588: a start that failed leaves the switch on (waiting for
      // Tailscale); read the card again so it says so.
      try {
        remote = await api.remoteStatus();
      } catch {
        // The error above already says what went wrong.
      }
    } finally {
      remoteBusy = false;
    }
  }
  function remoteRefresh() {
    void remoteRun(() => api.remoteStatus());
  }
  function remoteToggle(on: boolean) {
    const port = Number(remotePort);
    void remoteRun(() => (on ? api.remoteStart(Number.isInteger(port) && port > 0 ? port : undefined) : api.remoteStop()));
  }
  $effect(() => {
    if (selected === "remote") untrack(remoteRefresh);
  });

  // "Test from this Mac" (backlog 154's Mac half): the listener asked at
  // its own address and port, from this process.
  let selfTest = $state<SelfTest | null>(null);
  let selfTesting = $state(false);
  async function runSelfTest() {
    if (selfTesting) return;
    selfTesting = true;
    try {
      selfTest = await remoteSelfTest();
    } catch (e) {
      selfTest = { ok: false, ms: null, message: String(e) };
    } finally {
      selfTesting = false;
    }
  }

  // The away server (item 268 step 3): the sync's URL, its token's
  // presence, Sync now, the last push / pull, and which projects go up.
  // The state lives in Rust (`away.rs`); the card reads it on open and
  // every 20 s while open, so a background pass shows up.
  let away = $state<AwayStatus | null>(null);
  let awayBusy = $state(false);
  let awayError = $state<string | null>(null);
  let awayUrl = $state("");
  let awayUrlTouched = $state(false);
  let awayFilter = $state("");
  // Item 1045: the "Mark all" switch. Unmarking everything asks first.
  let awayUnmarkAsk = $state(false);
  const awayAllState = $derived(markAllState(away?.projects ?? []));
  function awayMarkAllClick(e: MouseEvent) {
    e.preventDefault();
    if (awayBusy) return;
    if (awayAllState === "all") {
      awayUnmarkAsk = true;
      return;
    }
    awayUnmarkAsk = false;
    const ps = away?.projects ?? [];
    void awayRun(async () => (await awaySetAll(ps, true)) ?? (await awayStatus()));
  }
  function awayUnmarkAll() {
    awayUnmarkAsk = false;
    const ps = away?.projects ?? [];
    void awayRun(async () => (await awaySetAll(ps, false)) ?? (await awayStatus()));
  }
  async function awayRun(call: () => Promise<AwayStatus>) {
    if (awayBusy) return;
    awayBusy = true;
    awayError = null;
    try {
      away = await call();
      if (!awayUrlTouched) awayUrl = away.url;
    } catch (e) {
      awayError = String(e);
    } finally {
      awayBusy = false;
    }
  }
  function awaySaveUrl() {
    const problem = urlProblem(awayUrl);
    if (problem) {
      awayError = problem;
      return;
    }
    awayUrlTouched = false;
    void awayRun(() => awaySetUrl(awayUrl));
  }
  function awayRefresh() {
    void awayRun(awayStatus);
  }
  // Item 1060: the nav's Phone and Away server rows read `remote` and
  // `away`, which only their own pane loaded — so each read "off" until he
  // clicked into it. Both load when Settings opens (the modal mounts on
  // open); each pane reads again when it is picked.
  function loadRemoteOnOpen() {
    void remoteRun(() => api.remoteStatus());
    void awayRun(awayStatus);
  }
  onMount(loadRemoteOnOpen);
  $effect(() => {
    // Item 1060: the away server's card is on the Phone page now.
    if (selected !== "remote") return;
    untrack(awayRefresh);
    const timer = setInterval(() => {
      if (!awayBusy) void awayStatus().then((s) => (away = s)).catch(() => {});
    }, 20_000);
    return () => clearInterval(timer);
  });

  // Sleep-safe turns (nightshift backlog 101): the same idiom as the
  // banner switches — read when the modal opens, written on each change;
  // `saveSleepPrefs` also hands the keep-awake pair to Rust.
  let sleepPrefs = $state<SleepPrefs>(loadSleepPrefs());
  function setSleep(key: keyof SleepPrefs, on: boolean) {
    sleepPrefs = { ...sleepPrefs, [key]: on };
    saveSleepPrefs(sleepPrefs);
  }

  // The hand-off's defaults (nightshift backlog 086 pass 2, blocker 120):
  // the threshold every chat starts from and the wrap-up message Wrap up
  // now sends unless the chat has edited its own. Both live in
  // `handoff.svelte.ts`'s reactive store, so the composer's notice and the
  // Context page follow a change here at once.
  const handoffDefaultPct = $derived(Math.round(handoffThreshold(null) * 100));
  function setHandoffDefaultPct(v: string): void {
    const n = Number(v);
    if (!Number.isFinite(n)) return;
    setHandoffThreshold(null, Math.min(100, Math.max(1, Math.round(n))) / 100);
  }

  // The token cap on the default (backlog 436, blocker 1569): the hand-off
  // is asked at the percent or at this many tokens, whichever comes first;
  // shown and typed in thousands. 0 turns the cap off.
  const handoffCapK = $derived(Math.round(handoffCap() / 1000));
  function setHandoffCapK(v: string): void {
    const n = Number(v);
    if (!Number.isFinite(n) || n < 0) return;
    setHandoffCap(Math.round(n) * 1000);
    if (handoffChat) reconsiderHandoff(handoffChat);
  }

  // The open chat's own mark (nightshift backlog 258, 2026-09-29): it
  // lived only at the foot of the Context page's Layers tab, where he did
  // not find it; he looks here, beside the default. Named by the chat it
  // applies to; "Use the default" drops the chat's own.
  const handoffChat = $derived(app.activeSessionId);
  const handoffChatName = $derived.by(() => {
    const s = app.sessions.find((x) => x.id === handoffChat);
    return s ? chatName(s.title, s.first_user) : "this chat";
  });
  const handoffChatPct = $derived(Math.round(handoffThreshold(handoffChat) * 100));
  const handoffChatOwn = $derived(hasOwnHandoffThreshold(handoffChat));
  function setHandoffChatPct(v: string): void {
    const n = Number(v);
    if (!handoffChat || !Number.isFinite(n)) return;
    setHandoffThreshold(handoffChat, Math.min(100, Math.max(1, Math.round(n))) / 100);
    reconsiderHandoff(handoffChat);
  }
  function clearHandoffChatPct(): void {
    if (!handoffChat) return;
    setHandoffThreshold(handoffChat, 0);
    reconsiderHandoff(handoffChat);
  }

  // The Subscription pane, grouped and searchable (nightshift backlog 546):
  // the filter's text, which controls it keeps, and each folded group's
  // one-line summary. The inventory is `settings/subscriptionPane.ts`.
  const subFilter = $derived(paneFilter("subscription"));
  const subFiltering = $derived(filterWords(subFilter).length > 0);
  function subShown(id: string): boolean {
    const c = SUB_CONTROLS.find((x) => x.id === id);
    return !c || controlMatches(c, subFilter);
  }
  function subMatches(g: SubGroupId): number {
    return matchingControls(g, subFilter).length;
  }
  function subTitle(g: SubGroupId): string {
    return SUB_GROUPS.find((x) => x.id === g)?.title ?? g;
  }
  function onSubFilterKey(e: KeyboardEvent): void {
    if (e.key === "Escape" && subFilter) {
      e.stopPropagation();
      setPaneFilter("subscription", "");
    }
  }
  // Item 766 part 2: the Bitwarden group's rules and session (read below).
  let bwRules = $state<api.BitwardenRule[] | null>(null);
  // Item 825: rules dropped on load because their prefix was a wrapper.
  let bwDropped = $state<api.BitwardenDropped[]>([]);
  let bwSession = $state(false);
  // Item 826: Touch ID unlock and the pre-arm (a marker read; no Keychain, no bw).
  let bwTouch = $state<api.BitwardenTouchStatus | null>(null);
  function loadBwTouch(): void {
    void api
      .bitwardenTouchStatus()
      .then((t) => {
        bwTouch = t;
        bwSession = t.session;
      })
      .catch(() => (bwTouch = { stored: false, session: false, armed: null }));
  }
  const subSummaries = $derived({
    handoff: handoffSummary({
      pct: handoffDefaultPct,
      capK: handoffCapK,
      chatPct: handoffChat ? handoffChatPct : null,
      chatOwn: handoffChatOwn,
      messageEdited: hasOwnDefaultMessage(),
      readOrderEdited: hasOwnDefaultReadOrder(),
    }),
    models: modelsSummary(modelList.models, modelList.awayDefault),
    subagents: subagentsSummary(subagentRules.store.default),
    updates: updatesSummary({
      installed: cli.status?.installed ?? null,
      latest: cli.status?.latest ?? null,
      behind: !!cli.status?.behind,
      auto: cli.prefs.auto,
      layersAtCold: app.layerPrefs.autoAtCold,
    }),
    cache: cacheSummary(keepWarm.defaultOn, keeperRows(keepWarm.byChat, Date.now()).length),
    bitwarden: bitwardenSummary(bwRules?.length ?? null, bwSession),
    tuning: tuningSummary(tuning.values),
  });
  // Item 766 part 2: the secret card's "always" rules, read once the pane
  // opens (a file read; `bw` is not run).
  $effect(() => {
    void api
      .bitwardenRules()
      .then((r) => {
        bwRules = r.rules;
        bwDropped = r.dropped ?? [];
        bwSession = r.session;
      })
      .catch(() => (bwRules = []));
    loadBwTouch();
  });
  async function removeBwRule(id: string): Promise<void> {
    try {
      bwRules = await api.bitwardenRemoveRule(id);
    } catch (e) {
      addToast(`Bitwarden: ${String(e)}`);
    }
  }
  async function clearBwDropped(): Promise<void> {
    try {
      await api.bitwardenClearDropped();
      bwDropped = [];
    } catch (e) {
      addToast(`Bitwarden: ${String(e)}`);
    }
  }
  async function forgetBwSession(): Promise<void> {
    await api.bitwardenForgetSession();
    bwSession = false;
    loadBwTouch();
  }
  // Item 608: the keep-warm default, read once the pane opens.
  $effect(() => {
    void loadKeepWarmDefault();
    void loadHold(); // item 878: the hold rule and its scoreboard
    void loadAutoCompactDefault(); // item 1063: automatic compaction's default and floor
    void loadFlyWarm(); // item 1063b: keeping chats warm from the away server
    void loadTuning(); // item 1246: Settings → Tuning
  });
  // Item 1246: one Tuning field saved from what he typed; a refusal puts the
  // saved value back in the box, and its words stay under the field.
  async function saveTuning(field: TuningField, input: HTMLInputElement, raw: string): Promise<void> {
    const err = await setTuningField(field, raw);
    if (err && tuning.values) {
      if (input.type === "checkbox") input.checked = tuning.values[field] === true;
      else input.value = tuningShown(field, tuning.values);
    }
  }
  // Item 878: the hold rule's controls.
  const hold = $derived(keepWarm.hold);
  const holdOvertake = $derived(hold ? liveOvertake(hold) : null);
  const HOURS = Array.from({ length: 24 }, (_, h) => h);
  async function switchHoldRule(id: string): Promise<void> {
    const refused = await setHoldRule(id);
    if (refused) addToast(`Keep warm: ${refused}`);
  }
  async function changeSleep(start: number | null, end: number | null): Promise<void> {
    const refused = await setHoldSleep(start, end);
    if (refused) addToast(`Keep warm: ${refused}`);
  }
  async function flipKeepWarmDefault(on: boolean): Promise<void> {
    const refused = await setKeepWarmDefault(on);
    if (refused) addToast(`Keep warm: ${refused}`);
  }
  /** Item 1063: "Compact idle chats automatically". */
  async function flipAutoCompactDefault(on: boolean): Promise<void> {
    const refused = await setAutoCompactDefault(on);
    if (refused) addToast(`Auto-compact: ${refused}`);
  }

  /** Item 1063b: "Keep chats warm from the away server while this Mac is closed". */
  async function flipFlyWarm(on: boolean): Promise<void> {
    const refused = await setFlyWarm(on);
    if (refused) addToast(`Away keep-warm: ${refused}`);
  }

  /** Turn a whole family on or off in one write rather than one per chip. */
  function setSection(kind: string, s: ModelSection, on: boolean) {
    setPrefs((p) => {
      for (const e of s.entries) {
        const curated = (CURATED[kind] ?? []).includes(e.id);
        const list = curated ? (p.hiddenModels[kind] ??= []) : (p.customModels[kind] ??= []);
        // For a curated id the list holds what is *off*, for a custom id what
        // is *on* — so the same membership edit inverts between them.
        const want = curated ? !on : on;
        const i = list.indexOf(e.id);
        if (want && i < 0) list.push(e.id);
        if (!want && i >= 0) list.splice(i, 1);
      }
    });
  }
  function sectionAllOn(kind: string, s: ModelSection): boolean {
    return s.entries.every((e) => modelOn(kind, e.id));
  }

  /**
   * Folded snapshots stay hidden until asked for — except one the user already
   * turned on, which must stay visible or there would be a model in the rail's
   * dropdown with no switch anywhere in here to turn it back off.
   */
  function showFolded(kind: string, e: ModelEntry): boolean {
    return expanded[e.id] || e.folded.some((f) => modelOn(kind, f));
  }

  function addCustom() {
    const model = addDraft.trim();
    if (!model) return;
    setPrefs((p) => {
      const custom = (p.customModels[selected] ??= []);
      if (!custom.includes(model)) custom.push(model);
    });
    addDraft = "";
  }

  async function saveKey() {
    const key = keyDraft.trim();
    if (!key || keyBusy) return;
    keyBusy = true;
    keyError = null;
    try {
      await api.setApiKey(selected, key);
      keyDraft = "";
      await refreshProviders();
      void fetchModels(selected, true);
      // First key for the provider the rail points at: connect right away.
      if (selected === app.draft.provider && !app.connection) {
        void applyDraft();
      }
    } catch (e) {
      keyError = String(e);
    } finally {
      keyBusy = false;
    }
  }

  async function saveSearchKey(clear = false) {
    if (!searchSel || keyBusy) return;
    const key = clear ? "" : keyDraft.trim();
    if (!key && !clear) return;
    keyBusy = true;
    keyError = null;
    try {
      await api.setSearchKey(searchSel.name, key);
      keyDraft = "";
      await refreshSearchBackends();
      // The tool set changes with the key, and the rail's chip is read off
      // the connection — so re-connect rather than leave it stale.
      if (app.draft.tools && app.draft.web) void applyDraft();
    } catch (e) {
      keyError = String(e);
    } finally {
      keyBusy = false;
    }
  }

  async function clearKey() {
    if (keyBusy) return;
    keyBusy = true;
    keyError = null;
    try {
      await api.clearApiKey(selected);
      await refreshProviders();
    } catch (e) {
      keyError = String(e);
    } finally {
      keyBusy = false;
    }
  }

  /*
   * The council (nightshift backlog 149, blockers 239 and 244): the
   * default roster and mode every chat's popover starts from, and the
   * table of recent council turns; the provider-credits row lives on the
   * Cost pane. The default is in localStorage (`council.ts`); a chat's
   * own roster is the window's, in `state.svelte.ts`.
   */
  let council = $state<CouncilPrefs>(loadCouncilPrefs());
  const councilModels = $derived(modelList.models);

  // Item 272: the Models card (Subscription pane) — the list every Claude
  // Code picker offers and the away server's default, saved to
  // `~/.nightloom/model-list.json` on each change, so a new model is a
  // choice without a new build.
  let newModelId = $state("");
  function setModelList(models: string[], awayDefault: string | null = modelList.awayDefault) {
    void saveModelList(models, awayDefault);
  }
  function addModelId() {
    const next = addListModel(modelList.models, newModelId);
    if (next !== modelList.models) setModelList(next);
    newModelId = "";
  }
  function keepCouncil(): void {
    saveCouncilPrefs(council);
  }
  function councilSetModel(i: number, model: string): void {
    council.seats[i] = { ...council.seats[i], model };
    keepCouncil();
  }
  function councilRemove(i: number): void {
    if (council.seats.length <= COUNCIL_MIN_SEATS) return;
    council.seats.splice(i, 1);
    keepCouncil();
  }
  function councilAdd(): void {
    if (council.seats.length >= COUNCIL_MAX_SEATS) return;
    const last = council.seats[council.seats.length - 1];
    council.seats.push({ model: last?.model ?? "opus", engine: "subscription" });
    keepCouncil();
  }
  function councilSetMode(mode: CouncilMode): void {
    council.mode = mode;
    keepCouncil();
  }
  let councilTurns = $state<CouncilTurnRow[] | null>(null);
  let councilTurnsError = $state<string | null>(null);
  async function refreshCouncilTurns(): Promise<void> {
    try {
      councilTurns = await api.councilTurns(30);
      councilTurnsError = null;
    } catch (e) {
      councilTurnsError = String(e);
      councilTurns = [];
    }
  }
  let credits = $state<ProviderCredit[] | null>(null);
  let creditsBusy = $state(false);
  /** When the credits were last asked for (backlog 153's last-read stamps). */
  let creditsReadAt = $state<Date | null>(null);
  async function refreshCredits(): Promise<void> {
    creditsBusy = true;
    try {
      credits = await api.providerCredits();
      creditsReadAt = new Date();
    } catch (e) {
      credits = [{ kind: "credits", status: "error", detail: String(e) }];
    } finally {
      creditsBusy = false;
    }
  }
  $effect(() => {
    if (selected === "council" && councilTurns === null) void refreshCouncilTurns();
    if (selected === COST_PANE && credits === null) void refreshCredits();
  });

  /**
   * The nav's groups in order, each with its panes (nightshift backlog
   * 109): ⌘1…⌘8 is the group — its first pane, or the next pane of the
   * group when already in it, so ⌘1 again steps through the providers —
   * and ⌘] / ⌘[ walk every pane in nav order. Groups rather than panes
   * because the panes number well past nine (six providers, the
   * backends, and five more); the chip on each group title says which
   * key. Scoped to the modal: `App.svelte` stands aside from these chords
   * while it is open, and the app's own ⌘-digits are back on close.
   */
  // The order is his (nightshift backlog 127, 2026-09-16): Usage and
  // Cost at the top — one group since backlog 153 — Providers and Web
  // search just above Appearance. `settingsUsage.ts` holds the list.
  const groups = $derived(
    settingsGroups(
      app.providers.map((p) => p.kind),
      app.searchBackends.map((b) => b.name),
    ),
  );
  /** The ⌘-chip on a group's title, by title, so a merge or a move cannot misnumber it. */
  function keyOf(title: string): string {
    return groupKey(groups, title);
  }
  function selectGroup(n: number) {
    const g = groups[n - 1];
    if (!g || g.panes.length === 0) return;
    const at = g.panes.indexOf(selected);
    select(at < 0 ? g.panes[0] : g.panes[(at + 1) % g.panes.length]);
  }
  function stepPane(dir: 1 | -1) {
    const all = groups.flatMap((g) => g.panes);
    if (all.length === 0) return;
    const at = all.indexOf(selected);
    select(all[(at < 0 ? 0 : at + dir + all.length) % all.length]);
  }

  // ---- Item 844: search every setting from the top of the nav. The words
  // stay in the box across closing and reopening Settings (paneState's
  // filter rule: not across a relaunch); while there are words the nav
  // lists the matches instead of the panes, as macOS's System Settings
  // does, so he can step through them and each stays one click away.
  const SEARCH_KEY = "settings-search";
  const searchQuery = $derived(paneFilter(SEARCH_KEY));
  const searchProviders = $derived((app.providers ?? []).map((p) => ({ kind: p.kind, label: providerLabel(p.kind) })));
  const searchBackends = $derived((app.searchBackends ?? []).map((b) => ({ name: b.name, label: b.label })));
  const searchIndexNow = $derived(settingsIndex(searchProviders, searchBackends));
  const searchHits = $derived(
    searchSettings(
      searchIndexNow,
      searchQuery,
      (p) => paneTitle(p, searchProviders, searchBackends),
      (p) => groups.find((g) => g.panes.includes(p))?.title ?? "",
    ),
  );
  const searching = $derived(searchQuery.trim().length > 0);
  let searchAt = $state(0);
  let searchPicked = $state<SettingHit | null>(null);
  let searchEl = $state<HTMLInputElement | null>(null);
  let hitTimer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(hitTimer));

  function setSearch(text: string): void {
    setPaneFilter(SEARCH_KEY, text);
    searchAt = 0;
    searchPicked = null;
  }

  /** The element a hit points at, once its pane is drawn: the control, else its card, else the pane's head. */
  function hitTarget(hit: SettingHit): HTMLElement | null {
    const pane = document.querySelector<HTMLElement>(".modal .pane");
    if (!pane) return null;
    const e = hit.entry;
    if (e.fold) {
      return (
        pane.querySelector<HTMLElement>(`[data-fold="${e.fold.row}"]`) ??
        pane.querySelector<HTMLElement>(`[data-fold="${e.fold.group}"]`)
      );
    }
    const card =
      [...pane.querySelectorAll<HTMLElement>(".card")].find(
        (c) => c.querySelector(".ch .t")?.textContent?.trim() === e.section,
      ) ?? pane.querySelector<HTMLElement>(`section[aria-label="${CSS.escape(e.section)}"]`);
    if (card && e.label) {
      const want = e.label.toLowerCase();
      const inner = [...card.querySelectorAll<HTMLElement>("label, [aria-label], [role=radiogroup]")].find(
        (el) =>
          el.getAttribute("aria-label")?.toLowerCase() === want ||
          (el.tagName === "LABEL" && (el.textContent ?? "").toLowerCase().includes(want)),
      );
      if (inner) return inner;
    }
    return card ?? pane.querySelector<HTMLElement>(".pane-head");
  }

  /** Open a hit's pane, bring the setting into view and light it for a moment. */
  async function openHit(hit: SettingHit): Promise<void> {
    searchPicked = hit;
    searchAt = Math.max(0, searchHits.indexOf(hit));
    const e = hit.entry;
    if (e.fold) {
      // A Subscription filter that would hide the row is cleared; the group is opened (and stays open, as his fold).
      setPaneFilter("subscription", "");
      setOpen(e.fold.group, true);
    }
    // Item 1060: a card under Phone's Advanced opens the fold (and it stays open, as his fold).
    if (e.openFold) setOpen(e.openFold, true);
    if (selected !== e.pane) select(e.pane);
    await tick();
    // The pane may still be laying out what it shows: one frame more (or
    // 60 ms, for a window macOS is not drawing, where frames do not come).
    await new Promise((r) => {
      requestAnimationFrame(() => r(null));
      setTimeout(() => r(null), 60);
    });
    const el = hitTarget(hit);
    if (!el) return;
    // tabPlace restores the pane's last scroll for 1.5 s after it is drawn
    // and stops at the first wheel; this jump is his, so it stops it.
    el.closest(".pane")?.dispatchEvent(new WheelEvent("wheel", { bubbles: false }));
    const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    el.scrollIntoView({ block: "center", behavior: reduce ? "auto" : "smooth" });
    document.querySelectorAll(".search-hit").forEach((x) => x.classList.remove("search-hit"));
    el.classList.add("search-hit");
    clearTimeout(hitTimer);
    hitTimer = setTimeout(() => el.classList.remove("search-hit"), 2600);
  }

  function onSearchKey(e: KeyboardEvent): void {
    if (e.key === "Escape") {
      if (!searchQuery) return; // an empty box: Escape closes Settings as before
      e.preventDefault();
      e.stopPropagation();
      setSearch("");
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (searchHits.length === 0) return;
      e.preventDefault();
      const n = searchHits.length;
      searchAt = (searchAt + (e.key === "ArrowDown" ? 1 : n - 1)) % n;
      void tick().then(() =>
        navEl?.querySelector<HTMLElement>(".hit.at")?.scrollIntoView({ block: "nearest" }),
      );
    } else if (e.key === "Enter") {
      const h = searchHits[searchAt];
      if (!h) return;
      e.preventDefault();
      void openHit(h);
    }
  }

  function onkeydown(e: KeyboardEvent) {
    // Item 844: ⌘F (Ctrl+F elsewhere) puts the cursor in the search box, its words selected.
    if ((isMac ? e.metaKey : e.ctrlKey) && !e.altKey && !e.shiftKey && e.code === "KeyF") {
      e.preventDefault();
      searchEl?.focus();
      searchEl?.select();
      return;
    }
    if (e.key === "Escape") {
      app.showSettings = false;
      return;
    }
    const primary = isMac ? e.metaKey : e.ctrlKey;
    if (!primary || e.altKey || e.shiftKey) return;
    if (/^Digit[1-9]$/.test(e.code)) {
      e.preventDefault();
      selectGroup(Number(e.code.slice(5)));
    } else if (e.code === "BracketRight" || e.code === "BracketLeft") {
      e.preventDefault();
      stepPane(e.code === "BracketRight" ? 1 : -1);
    }
  }
</script>

<svelte:window {onkeydown} />

<!-- The API key card, in its six states (board 3c): no key, typing, stored,
     from the environment, local (no key needed), save failed. One snippet
     for providers and search backends alike; `env` names the variable when
     the backend told us it (search backends do, providers do not). -->
{#snippet keyCard(
  state: "stored" | "env" | "local" | "none",
  label: string,
  env: string | null,
  save: () => void,
  clear: (() => void) | null,
  extra: string,
  cancel: (() => void) | null,
)}
  <section class="card keycard">
    <div class="ch">
      <span class="t"><Icon name="key" size={13} /> API key</span>
    </div>
    <div class="kstate">
      {#if state === "stored"}
        <span class="ns-pill done"><span class="dot"></span>stored in the keychain</span>
        <span class="dim small">
          Kept in the OS credential store. Nightloom never shows it again — paste a
          new one to replace it.{extra}
        </span>
      {:else if state === "env"}
        <span class="ns-pill live"><span class="dot"></span>from {env ?? "the environment"}</span>
        <span class="dim small">Read from the environment at launch. A key saved here wins over it.{extra}</span>
      {:else if state === "local"}
        <span class="ns-pill grey">no key needed</span>
        <span class="dim small">
          Local servers don't need one. Set the base URL in the model popover; a
          key pasted here is sent as a bearer token.
        </span>
      {:else}
        <span class="ns-pill grey">no key</span>
        <span class="dim small">
          Paste a {label} API key to use it. Stored in the OS credential store,
          never in a file.
        </span>
      {/if}
    </div>
    <form
      class="kf"
      onsubmit={(e) => {
        e.preventDefault();
        save();
      }}
    >
      <!-- svelte-ignore a11y_autofocus -->
      <input
        type="password"
        bind:value={keyDraft}
        placeholder={state === "stored"
          ? "paste a new key to replace it…"
          : state === "env"
            ? "paste a key to store one instead…"
            : state === "local"
              ? "paste an API key (optional)…"
              : "paste API key…"}
        autocomplete="off"
        autofocus={state === "none"}
        disabled={keyBusy}
        aria-label="API key"
      />
      <button type="submit" class="ns-btn accent" disabled={keyBusy || !keyDraft.trim()}>
        Save key
      </button>
      {#if state === "stored" && clear}
        <button type="button" class="ns-btn ghost" onclick={clear} disabled={keyBusy}>
          <Icon name="trash" size={13} />
          Remove
        </button>
      {/if}
      {#if cancel}
        <button type="button" class="ns-btn ghost" onclick={cancel} disabled={keyBusy}>
          Cancel
        </button>
      {/if}
    </form>
    {#if keyError}
      <div class="error">{keyError}</div>
    {/if}
  </section>
{/snippet}

<!-- Item 631: every radio group in Settings moves when its pick changes (`settings/pickMotion.ts`). -->
<div class="modal" use:pickSlide>
  <nav class="nav" bind:this={navEl} use:tabPlace={"settings:nav"}>
    <div class="nav-h">Settings</div>
    <!-- Item 844: search every setting. Words here replace the panes below
         with the matches; a pick opens its pane, scrolled to it and lit. -->
    <div class="set-search">
      <Icon name="search" size={13} />
      <input data-no-swap
        bind:this={searchEl}
        type="text"
        autocorrect="off"
        autocapitalize="off"
        spellcheck="false"
        placeholder="Search settings"
        aria-label="Search settings"
        aria-controls="set-hits"
        value={searchQuery}
        oninput={(e) => setSearch(e.currentTarget.value)}
        onkeydown={onSearchKey}
      />
      {#if searching}
        <button class="sub-clear" aria-label="Clear the search" use:tip={"Clear (esc)"} onclick={() => (setSearch(""), searchEl?.focus())}><Icon name="x" size={12} /></button>
      {:else}
        <Kbd keys={isMac ? "⌘F" : "Ctrl+F"} dim />
      {/if}
    </div>
    {#if searching}
      <div class="hits" id="set-hits" role="listbox" aria-label="Matching settings">
        <div class="nav-title hits-count">{searchHits.length === 0 ? "No setting matches" : `${searchHits.length} match${searchHits.length === 1 ? "" : "es"}`}</div>
        {#each searchHits as h, i (h.entry.pane + "|" + h.entry.section + "|" + (h.entry.label ?? ""))}
          <button
            class="nav-item hit"
            class:at={i === searchAt}
            class:active={searchPicked === h}
            role="option"
            aria-selected={i === searchAt}
            onmouseenter={() => (searchAt = i)}
            onclick={() => void openHit(h)}
          >
            <span class="hit-t">{h.title}</span>
            <span class="hit-w">{h.where}</span>
            {#if h.snippet}<span class="hit-s">{h.snippet}</span>{/if}
          </button>
        {/each}
        {#if searchHits.length === 0}
          <p class="hits-none">Try another word — a setting's name, what it does, or its pane.</p>
        {/if}
      </div>
    {:else}
    <!-- Usage & Cost (nightshift backlog 206): one category, two tabs —
         what the plan has left, then what it would have cost. 153 had made
         them one page, which squeezed this row's title to "U." beside both
         figures (walk 2026-09-25 part 3); each tab now carries its own
         figure, and the title never gives up width to it (`keep`/`fit`). -->
    <div class="nav-title">{USAGE_COST_GROUP}<Kbd keys={keyOf(USAGE_COST_GROUP)} dim /></div>
    <button
      class="nav-item"
      class:active={selected === USAGE_PANE}
      onclick={() => select(USAGE_PANE)}
    >
      <span class="nav-label keep">Usage</span>
      <span class="st fit">
        <span class="dot" class:ok={app.planUsage?.five_hour != null}></span>
        <span class="st-t">{app.planUsage?.five_hour != null ? `5h ${app.planUsage.five_hour}%` : "none"}</span>
      </span>
    </button>
    <button
      class="nav-item"
      class:active={selected === COST_PANE}
      onclick={() => select(COST_PANE)}
    >
      <span class="nav-label keep">Cost</span>
      <span class="st fit">
        <span class="dot" class:ok={!!usage?.available}></span>
        <span class="st-t">{usage?.available && usage.week ? `${usd(usage.week.usd)} / 7d` : "none"}</span>
      </span>
    </button>
    <!-- The Claude Code engine's own pane (nightshift backlog 086 pass 2):
         not a provider — no key, no model list — but the place its
         defaults live: the hand-off, and the cards other items add. -->
    <div class="nav-title">Subscription<Kbd keys={keyOf("Subscription")} dim /></div>
    <button
      class="nav-item"
      class:active={selected === "claude-code"}
      onclick={() => select("claude-code")}
    >
      <span class="nav-label">Subscription</span>
      <span class="st">hand-off {handoffDefaultPct}%</span>
    </button>
    <button
      class="nav-item"
      class:active={selected === "accounts"}
      onclick={() => select("accounts")}
    >
      <span class="nav-label">Accounts</span>
      <span class="st">{accountsNavLine(accountRows().claude, accountRows().codex)}</span>
    </button>
    <button
      class="nav-item"
      class:active={selected === "council"}
      onclick={() => select("council")}
    >
      <span class="nav-label">Council</span>
      <span class="st">{council.seats.length} seats · {council.mode}</span>
    </button>
    <div class="nav-title">Knowledge<Kbd keys={keyOf("Knowledge")} dim /></div>
    <button
      class="nav-item"
      class:active={selected === "knowledge"}
      onclick={() => select("knowledge")}
    >
      <span class="nav-label">Knowledge base</span>
      <span class="st">
        <span class="dot" class:ok={!!app.knowledge}></span>
        {app.knowledge ? `${app.knowledge.notes} note${app.knowledge.notes === 1 ? "" : "s"}` : "none"}
      </span>
    </button>
    <button
      class="nav-item"
      class:active={selected === "models"}
      onclick={() => select("models")}
    >
      <span class="nav-label">Model instructions</span>
      <span class="st">
        <span class="dot" class:ok={modelFiles.length > 0}></span>
        {modelFiles.length === 0 ? "none" : `${modelFiles.length} model${modelFiles.length === 1 ? "" : "s"}`}
      </span>
    </button>
    <!-- Item 800: message prompts /name puts in any box (not system prompts). -->
    <button
      class="nav-item"
      class:active={selected === "saved-prompts"}
      onclick={() => select("saved-prompts")}
    >
      <span class="nav-label">Saved prompts</span>
      <span class="st">
        <span class="dot" class:ok={livePrompts.length > 0}></span>
        {savedPrompts.draft ? "unsaved" : `${livePrompts.length}`}
      </span>
    </button>
    <div class="nav-title">Projects<Kbd keys={keyOf("Projects")} dim /></div>
    <!-- Item 763: Home's brief and its scan time. -->
    <button
      class="nav-item"
      class:active={selected === "home"}
      onclick={() => select("home")}
    >
      <span class="nav-label">Home</span>
      <span class="st">
        <span class="dot" class:ok={!!home.info}></span>
        {home.briefDraft !== null ? "unsaved" : home.info ? "on" : "none"}
      </span>
    </button>
    <button
      class="nav-item"
      class:active={selected === "projects"}
      onclick={() => select("projects")}
    >
      <span class="nav-label">Projects folder</span>
      <span class="st">
        <span class="dot" class:ok={!!app.projectsFolder}></span>
        {app.projectsFolder ? (app.projectsFolder.is_default ? "default" : "set") : "none"}
      </span>
    </button>
    <div class="nav-title">Providers<Kbd keys={keyOf("Providers")} dim /></div>
    {#each app.providers as p (p.kind)}
      {@const st = navState(p)}
      <button
        class="nav-item"
        class:active={p.kind === selected}
        class:muted={!railVisible(p.kind)}
        onclick={() => select(p.kind)}
      >
        <span class="nav-label">{providerLabel(p.kind)}</span>
        <span class="st">
          {#if !railVisible(p.kind)}<span class="eye" use:tip={"Hidden from the model picker"}><Icon name="eye-off" size={12} /></span>{/if}
          <span class="dot {st.cls}"></span>{st.text}
        </span>
      </button>
    {/each}
    <div class="nav-title">Web search<Kbd keys={keyOf("Web search")} dim /></div>
    {#each app.searchBackends as b (b.name)}
      <button
        class="nav-item"
        class:active={"search:" + b.name === selected}
        onclick={() => select("search:" + b.name)}
      >
        <span class="nav-label">{b.label}</span>
        <span class="st">
          <span class="dot" class:ok={b.key_source === "stored"} class:env={b.key_source === "env"}></span>
          {b.key_source === "stored" ? "key" : b.key_source === "env" ? "env" : "no key"}
        </span>
      </button>
    {/each}
    <div class="nav-title">Appearance<Kbd keys={keyOf("Appearance")} dim /></div>
    <button
      class="nav-item"
      class:active={selected === "appearance"}
      onclick={() => select("appearance")}
    >
      <span class="nav-label">Palette</span>
      <!-- The palette's name, not its letter: "B" read as a key (backlog 109). -->
      <span class="st">{paletteName(app.palette)}</span>
    </button>
    <button
      class="nav-item"
      class:active={selected === "animations"}
      onclick={() => select("animations")}
    >
      <span class="nav-label">Animations</span>
      <!-- Names, not letters: a bare "B" read as a key (backlog 109). The thinking pick only; the row has no room for three. -->
      <span class="st">{OFFERED_STYLES.find((s) => s.id === arrival)?.name ?? arrival}</span>
    </button>
    <div class="nav-title">Remote<Kbd keys={keyOf("Remote")} dim /></div>
    <button
      class="nav-item"
      class:active={selected === "remote"}
      onclick={() => select("remote")}
    >
      <span class="nav-label">Phone</span>
      <!-- Item 1060: one row for both paths (the Away server folded into this page). -->
      <span class="st">
        <span class="dot" class:ok={macPathOk(remote) || awayPathOk(away)}></span>
        {remoteNavLine(remote, away)}
      </span>
    </button>
    <!-- Item 767: what a script or another agent on this Mac may do. -->
    <button
      class="nav-item"
      class:active={selected === "outside"}
      onclick={() => select("outside")}
    >
      <span class="nav-label">Outside control</span>
      <span class="st">
        <span class="dot" class:ok={!!door.card?.writes}></span>
        {doorWord(door.card)}
      </span>
    </button>
    <!-- Item 848: Quick Entry, Notifications and Sleep, each its own row. -->
    <div class="nav-title">System<Kbd keys={keyOf("System")} dim /></div>
    <button
      class="nav-item"
      class:active={selected === "quick-entry"}
      onclick={() => select("quick-entry")}
    >
      <span class="nav-label">Quick Entry</span>
      <span class="st">
        <span class="dot" class:ok={!!quickEntry.shortcut}></span>
        {quickEntry.shortcut ? shortcutLabel(quickEntry.shortcut) : "off"}
      </span>
    </button>
    <button
      class="nav-item"
      class:active={selected === "notifications"}
      onclick={() => select("notifications")}
    >
      <span class="nav-label">Notifications</span>
      <span class="st">
        <span class="dot" class:ok={notifyOn > 0}></span>
        {notifyOn === 0 ? "off" : `${notifyOn} of 3`}
      </span>
    </button>
    <button
      class="nav-item"
      class:active={selected === "sleep"}
      onclick={() => select("sleep")}
    >
      <span class="nav-label">Sleep</span>
      <span class="st">
        <span class="dot" class:ok={sleepPrefs.keepAwake}></span>
        {sleepPrefs.keepAwake ? "kept awake" : "off"}
      </span>
    </button>
    {/if}
    <div class="nav-spacer"></div>
    <!-- Item 832: which release build is running ("dev" for a dev build). -->
    <div class="nav-foot"><div>{buildLabel()}</div>Esc or click outside to close</div>
  </nav>

  {#if selected === "appearance"}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Palette</h2>
        <span class="slug">{app.palette}</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <!-- The layout (item 542): Filament IV, or Classic — every screen as
           it was before item 525, kept so a Filament IV bug never blocks
           his work. One switch; applies at once; remembered. -->
      <section class="card" data-layout-pick>
        <div class="ch"><span class="t">Layout</span></div>
        <p class="note small">
          Classic puts every screen back the way it was before Jarvis —
          the chat, the composer, the sidebar, the tabs, the top bar, the
          terminal strip — with its four palettes (A is charcoal &amp; amber
          again). Applies at once and is remembered; switch back any time.
        </p>
        <div class="type-rows">
          <div class="type-row">
            <span class="type-label">Layout</span>
            <div class="seg" role="radiogroup" aria-label="Layout">
              {#each LAYOUTS as l (l.id)}
                <button
                  class:on={layout.value === l.id}
                  role="radio"
                  aria-checked={layout.value === l.id}
                  use:tip={l.note}
                  onclick={() => pickLayout(l.id)}
                >{l.name}</button>
              {/each}
            </div>
          </div>
        </div>
      </section>
      <!-- Item 876 (his words, 2026-11-19: 90 % "is kind of my default
           zoom"): the default zoom. ⌘0 and the top bar's zoom chip return
           to it, and the chip hides while the app sits at it. -->
      <section class="card" data-zoom-default>
        <div class="ch"><span class="t">Zoom</span></div>
        <p class="note small">
          Your default zoom: ⌘0 returns here, and the top bar's zoom chip
          shows only when the app is zoomed to something else. If the app is
          at the old default it moves to the new one. Now at
          {zoomLabel(zoomNow.level)}.
        </p>
        <div class="type-rows">
          <div class="type-row">
            <span class="type-label">Default</span>
            <div class="seg" role="radiogroup" aria-label="Default zoom">
              {#each ZOOM_STEPS as z (z)}
                <button
                  class:on={zoomNow.def === z}
                  role="radio"
                  aria-checked={zoomNow.def === z}
                  onclick={() => void setZoomDefault(z, "settings")}
                >{zoomLabel(z)}</button>
              {/each}
            </div>
          </div>
        </div>
      </section>
      <!-- ==== Item 629/630 (agent C, wave 5): each control says what it
           changes and changes only that. Palette first (colours), then
           Jarvis's accent, the light, and the two choices that used to
           ride on the palette and the light: the new-chat page's layout
           and the motion colour. Classic's note and order are as before
           (its f4-only cards are hidden). ==== -->
      {#if classic()}
        <p class="note">
          Four dark palettes. Surfaces and the accent change; the colours that
          mean something — done, partial, failed, live, added, removed — are the
          same in all four. Applies at once, everywhere, and is remembered.
        </p>
      {:else}
        <p class="note" data-palette-note>
          <b>Palette</b> sets colours and nothing else: the surfaces, the ink and
          the accent. Jarvis has its own status colours; the other three share
          one set. The layout, the light, the new-chat page and the motion
          colour below are their own choices. Applies at once and is remembered.
        </p>
      {/if}
      <div class="swatches" role="radiogroup" aria-label="Palette">
        {#each PALETTES as p (p.id)}
          <button
            class="swatch"
            class:on={app.palette === p.id}
            role="radio"
            aria-checked={app.palette === p.id}
            data-palette={p.id === "A" && classic() ? "classic-A" : p.id}
            onclick={() => setPalette(p.id)}
          >
            <span class="swatch-paper">
              <span class="swatch-sheet">
                <span class="swatch-title">Aa</span>
                <span class="swatch-accent"></span>
              </span>
            </span>
            <span class="swatch-name"><b>{p.id}</b> {paletteName(p.id)}</span>
          </button>
        {/each}
      </div>
      <!-- Filament IV's own choices (item 571; f4-settings-appearance.png):
           the accent and the instrument light. Not drawn
           under Classic, whose palettes carry their own accent and no
           light. The hand-off line lives only in Subscription → Hand-off (his ask 2026-11-10: one place for one setting).
           Item 630: Accent is Jarvis's alone — B, C and D carry their own
           accent in their name — so under them the card says so and its
           choices rest (picking one there used to change nothing). -->
      <section class="card f4-only" aria-label="Accent" data-accent-card>
        <div class="ch"><span class="t">Accent</span><span class="dim small">Jarvis palette only</span></div>
        {#if app.palette === "A"}
          <p class="note small">The colour of what you press — buttons, Send, the selected row, the brackets. It does not change the motion colour (below).</p>
        {:else}
          <p class="note small" data-accent-own>{paletteName(app.palette)} carries its own accent, {paletteAccent(app.palette)}. Pick Jarvis (A) above to choose one here.</p>
        {/if}
        <div class="pick3" class:rests={app.palette !== "A"} role="radiogroup" aria-label="Accent">
          {#each ACCENTS as a (a.id)}
            <button class="pick" class:on={look.accent === a.id} role="radio" aria-checked={look.accent === a.id} disabled={app.palette !== "A"} onclick={() => setAccent(a.id)}>
              <span class="pick-h"><i class="radio" aria-hidden="true"></i>{a.name}</span>
              <span class="pick-n">{a.note}</span>
              <span class="pick-sw" aria-hidden="true"><i style:background={a.swatch}></i><i class="sig"></i><i class="ctl"></i></span>
            </button>
          {/each}
        </div>
      </section>
      <section class="card f4-only" aria-label="Instrument light">
        <div class="ch"><span class="t">Instrument light</span><span class="dim small">every palette</span></div>
        <div class="pick2" role="radiogroup" aria-label="Instrument light">
          {#each LIGHTS as l (l.id)}
            <button class="pick" class:on={look.light === l.id} role="radio" aria-checked={look.light === l.id} onclick={() => setLight(l.id)}>
              <span class="pick-h"><i class="radio" aria-hidden="true"></i>{l.name}</span>
              <span class="pick-n">{l.note}</span>
            </button>
          {/each}
        </div>
      </section>
      <!-- Item 630 (his "I like both of those designs, and those should be
           both choices"): the new-chat page's layout, once Calm's and B/C/D's
           side effect. -->
      <section class="card f4-only" aria-label="New-chat page">
        <div class="ch"><span class="t">New-chat page</span></div>
        <div class="pick2" role="radiogroup" aria-label="New-chat page">
          {#each NEW_CHATS as n (n.id)}
            <button class="pick" class:on={look.newChat === n.id} role="radio" aria-checked={look.newChat === n.id} onclick={() => setNewChat(n.id)}>
              <span class="pick-h"><i class="radio" aria-hidden="true"></i>{n.name}</span>
              <span class="pick-n">{n.note}</span>
            </button>
          {/each}
        </div>
      </section>
      <!-- Item 630 + 627: what flies (the send thread, the rewind's strike,
           the notes card's shuttle, the trace's motion) — once palette A's
           cyan and B/C/D's accent, now a choice; each option is the current
           palette's own colour, so it follows the palette and the accent. -->
      <section class="card f4-only" aria-label="Motion colour">
        <div class="ch"><span class="t">Motion colour</span></div>
        <p class="note small">The colour of what moves: the send thread, the rewind's strike, the notes card's shuttle, the running step in the trace. Each option is the current palette's own colour.</p>
        <div class="type-rows">
          <div class="type-row">
            <span class="type-label">Colour</span>
            <div class="seg" role="radiogroup" aria-label="Motion colour">
              {#each MOTION_INKS as m (m.id)}
                <button
                  class:on={look.motionInk === m.id}
                  role="radio"
                  aria-checked={look.motionInk === m.id}
                  use:tip={m.note}
                  onclick={() => setMotionInk(m.id)}
                ><i class="ink-dot {m.id}" aria-hidden="true"></i>{m.name}</button>
              {/each}
            </div>
          </div>
        </div>
      </section>
      <!-- Item 618b (his pick, blocker 1845): the look of the composer's
           row — every control on the bar beside Send, and the box. Each
           choice previews itself: a small box drawn with the real rules
           (src/composerRow.css), its own choice stamped on it; the lit
           Council is how a control looks under the pointer. -->
      <section class="card f4-only" aria-label="Composer row">
        <div class="ch"><span class="t">Composer row</span></div>
        <div class="pick2 crow-picks" role="radiogroup" aria-label="Composer row">
          {#each COMPOSER_ROWS as r (r.id)}
            <button class="pick" class:on={composerRow.value === r.id} role="radio" aria-checked={composerRow.value === r.id} onclick={() => setComposerRow(r.id)}>
              <span class="pick-h"><i class="radio" aria-hidden="true"></i>{r.name}</span>
              <span class="pick-n">{r.note}</span>
              <span class="composer crow-pv" data-composer-row={r.id} aria-hidden="true">
                <!-- Item 716: the composer's own controls — its markup, under its own rules
                     (src/composerControls.css, lifted out of Composer.svelte) and this
                     row's (composerRow.css). Spans, not buttons, inside the pick button;
                     pointing at one runs its hover as in a chat (Send's scan line). -->
                <span class="card">
                  <span class="pv-text">Ask anything…</span>
                  <span class="row">
                    <span class="ns-btn ghost small attach"><Icon name="plus" /></span>
                    <span class="pick-wrap"><span class="pick-btn"><span class="pick-dot"></span><span class="pick-name">Opus 5.5</span><span class="pick-chev"><Icon name="chev" size={11} /></span></span></span>
                    <span class="pv-gap"></span>
                    <span class="council-wrap"><span class="ns-btn ghost small fil-btn fil-ghost"><FilamentMark kind="council" /><span class="council-ico"><Icon name="agent" size={13} /></span><span class="council-word">Council</span></span></span>
                    <span class="send-split"><span class="ns-btn accent send fil-btn fil-send"><span class="fil-scan"></span><span class="fil-edge"></span><FilamentMark kind="send" />Send</span><span class="ns-btn accent sched-caret">▾</span></span>
                  </span>
                </span>
                <span class="bottom-row">
                  <span class="ns-chip bottom-toggle"><span class="bottom-mark">✦</span>thinking</span>
                  <span class="ns-chip bottom-toggle on"><span class="bottom-mark">⚒</span>tools</span>
                </span>
              </span>
            </button>
          {/each}
        </div>
      </section>
      <!-- Item 596 (his idea, 2026-11-10): the chat's prompt cache drawn on
           the message box's frame, warm → cold; the agent's pick is the
           default (blocker 1898). -->
      <section class="card f4-only" aria-label="Cache on the box">
        <div class="ch"><span class="t">Cache on the box</span></div>
        <div class="pick2" role="radiogroup" aria-label="Cache on the box">
          {#each CACHE_LOOKS as c (c.id)}
            <button class="pick" class:on={cacheLook.value === c.id} role="radio" aria-checked={cacheLook.value === c.id} onclick={() => setCacheLook(c.id)}>
              <span class="pick-h"><i class="radio" aria-hidden="true"></i>{c.name}</span>
              <span class="pick-n">{c.note}</span>
              <!-- Item 716: the look live on a small real box, over a sped-up hour. -->
              <CacheLookPreview look={c.id} />
            </button>
          {/each}
        </div>
      </section>
      <!-- Item 884b (his "jus make both of htem options in settings", 2026-11-20): the question cards' look —
           the reply's question box, the live card under the chat, and a closed card. Rows is the default. -->
      <section class="card f4-only" aria-label="Question cards">
        <div class="ch"><span class="t">Question cards</span></div>
        <div class="pick2" role="radiogroup" aria-label="Question cards">
          {#each ASK_CARD_LOOKS as a (a.id)}
            <button class="pick" class:on={askCardLook.value === a.id} role="radio" aria-checked={askCardLook.value === a.id} onclick={() => setAskCardLook(a.id)}>
              <span class="pick-h"><i class="radio" aria-hidden="true"></i>{a.name}</span>
              <span class="pick-n">{a.note}</span>
            </button>
          {/each}
        </div>
      </section>

      <!-- The transcript's type (nightshift backlog 051). No sample card:
           the change lands in the open transcript behind this pane, which
           is where a face is judged — a sample at the same size read as
           "too big" to him. -->
      <section class="card">
        <div class="ch"><span class="t">Transcript type</span></div>
        <p class="note small">
          The face and size of replies and your own messages, and which tool
          calls a reply lists. Applies at once to the transcript behind this
          window and is remembered. The rest of the interface stays in Plex Sans.
        </p>
        <div class="type-rows">
          <div class="type-row">
            <span class="type-label">Face</span>
            <div class="seg" role="radiogroup" aria-label="Transcript face">
              {#each TRANSCRIPT_FONTS as f (f.id)}
                <button
                  class:on={transcript.font === f.id}
                  role="radio"
                  aria-checked={transcript.font === f.id}
                  style:font-family={f.css}
                  onclick={() => setTranscriptFont(f.id)}
                >{f.name}</button>
              {/each}
            </div>
          </div>
          <div class="type-row">
            <span class="type-label">Size</span>
            <div class="seg" role="radiogroup" aria-label="Transcript size">
              {#each TRANSCRIPT_SIZES as n (n)}
                <button
                  class:on={transcript.size === n}
                  role="radio"
                  aria-checked={transcript.size === n}
                  onclick={() => setTranscriptSize(n)}
                >{n} px</button>
              {/each}
            </div>
          </div>
          <!-- Item 977: which tool calls a reply's trace lists. A call waiting on you and the model's
               question always show; a hidden run leaves a line that counts it. -->
          <div class="type-row">
            <span class="type-label">Tool calls</span>
            <div class="seg" role="radiogroup" aria-label="Tool calls in replies">
              {#each TOOL_VIEWS as t (t.id)}
                <button
                  class:on={transcript.toolView === t.id}
                  role="radio"
                  aria-checked={transcript.toolView === t.id}
                  data-tool-view={t.id}
                  use:tip={t.id === "failed" ? "Lists only calls that failed, were refused or still run" : t.id === "none" ? "Lists no calls; one line counts them" : "Lists every call"}
                  onclick={() => setToolView(t.id)}
                >{t.name}</button>
              {/each}
            </div>
          </div>
        </div>
      </section>

      <!-- Where a clicked link opens (nightshift backlog 172). The browser
           until he picks — pass 0's behaviour; ⌘-click goes to the other
           place (blocker 315). -->
      <section class="card">
        <div class="ch"><span class="t">Links</span></div>
        <p class="note small">
          Where a link in a reply, a note or an aside opens when you click it.
          A Nightloom tab opens beside the chat, with back, forward and Open in
          browser; ⌘-click opens it in the other place.
        </p>
        <div class="type-rows">
          <div class="type-row">
            <span class="type-label">Open in</span>
            <div class="seg" role="radiogroup" aria-label="Links open in">
              <button
                class:on={webTabs.pref === "browser"}
                role="radio"
                aria-checked={webTabs.pref === "browser"}
                onclick={() => setLinkPref("browser")}>Your browser</button
              >
              <button
                class:on={webTabs.pref === "tab"}
                role="radio"
                aria-checked={webTabs.pref === "tab"}
                onclick={() => setLinkPref("tab")}>A Nightloom tab</button
              >
            </div>
          </div>
        </div>
      </section>

      <!-- The Stop button's shape (item 411, blocker 1524): the square is
           his pick; the others stay here as choices. -->
      <section class="card">
        <div class="ch"><span class="t">Stop button</span></div>
        <p class="note small">
          The button that takes Send's place while a reply comes in. Applies
          at once and is remembered.
        </p>
        <div class="type-rows">
          <div class="type-row">
            <span class="type-label">Shape</span>
            <div class="seg" role="radiogroup" aria-label="Stop button shape">
              {#each STOP_SHAPES as sh (sh.id)}
                <button
                  class="stop-choice"
                  class:on={stopPref.shape === sh.id}
                  role="radio"
                  aria-checked={stopPref.shape === sh.id}
                  onclick={() => setStopShape(sh.id)}
                ><!-- Item 716 part 4: the composer's own Stop, its markup under its own rules
                     (src/composerControls.css), at its real size; ~~a small drawing (stop-swatch)~~.
                     A span inside the choice button; pointing at it runs its hover as in a chat. -->
                  <span class="composer stop-pv" aria-hidden="true"
                    ><span class="ns-btn danger send stop shape-{sh.id}"
                      ><span class="stop-size">Send</span><span class="stop-ico"><Icon name="stop" size={sh.id === "wide" ? 16 : 12} />{#if sh.id === "labelled"}<span class="stop-word">Stop</span>{/if}</span></span
                    ></span
                  >{sh.name}</button>
              {/each}
            </div>
          </div>
        </div>
      </section>

      <!-- Item 456: the composer's typed-maths offer, beside the Stop
           button, the other message-box option here. On by default. -->
      <section class="card">
        <div class="ch"><span class="t">Typed maths</span></div>
        <p class="note small">
          When a message has maths typed as text (s^2, x_1, sqrt(x), “s squared”),
          a bar above the box offers it as formulas after a pause. Tab or
          Use maths wraps it as LaTeX, Esc or × keeps it as typed. Nothing
          changes unless you accept.
        </p>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={typedMathPrefs.on}
            onchange={(e) => setTypedMathOn(e.currentTarget.checked)}
          />
          <span>Offer typed maths as formulas</span>
        </label>
      </section>

      <!-- Item 770: a page a reply writes (a chart, a diagram, a table to
           click through) is drawn inside the reply; this turns every page
           down to a one-line card with Show. A page he opened or folded
           himself keeps that. -->
      <section class="card">
        <div class="ch"><span class="t">Pages in replies</span></div>
        <p class="note small">
          A reply can hold a small interactive page — a chart, a diagram, a
          table with controls — drawn where the reply wrote it. A page runs
          in a sandbox with no network and nothing of the app; its libraries
          ({KIT_NAMES.join(", ")}) come from inside Nightloom. Each page has
          Hide, Source and Copy on its card.
        </p>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={replyPagePrefs.collapsed}
            onchange={(e) => setPagesCollapsed(e.currentTarget.checked)}
          />
          <span>Show pages as a one-line card until I click Show</span>
        </label>
      </section>
    </div>
  <!-- Item 848 (his words: "gang i dont see a notifications section bro"):
       Notifications, Quick Entry and Sleep were three cards at the foot of
       Appearance → Palette, where he did not look. Each is its own pane now,
       under a System group of the nav (⌘9), the cards unchanged. -->
  {:else if selected === "accounts"}
    <!-- Item 1120: which subscriptions Nightloom is signed in to, with Sign in and Sign out. The rows are AccountsPane. -->
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Accounts</h2>
        <span class="slug">the subscriptions your chats run on</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <section class="card">
        <div class="ch"><span class="t">Your subscriptions</span></div>
        <AccountsPane />
      </section>
    </div>
  {:else if selected === "outside"}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Outside control</h2>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <!-- Item 767: the door (door.rs, nightloom_service::door). Read only
           until he switches it on; read at every call, so no restart. -->
      <section class="card">
        <div class="ch"><span class="t">Outside control</span></div>
        <p class="note small">
          A terminal, a script or another agent on this Mac can list and read your chats (never an incognito one)
          through Nightloom's command and its MCP tools. A chat started that way runs off screen, leaves the chat
          you are in alone, and shows in the sidebar marked ↗ with who started it. It works only while Nightloom
          is running.
        </p>
        <DoorSetting />
      </section>
    </div>
  {:else if selected === "quick-entry"}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Quick Entry</h2>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <!-- Item 795: Quick Entry — a system-wide shortcut opens a small box
           (quick_entry.rs, quick/QuickEntry.svelte). Off until he picks one. -->
      <section class="card">
        <div class="ch"><span class="t">Quick Entry</span></div>
        <p class="note small">
          A shortcut that works from any app: it opens a small box over what you are in, without bringing Nightloom
          forward. Send goes to the chat you last used, a new chat in a project, or an aside on the last chat; the box
          remembers which. It takes typing, dictation and ⌘V (the clipboard only, so macOS asks for no permission).
          Closing it keeps what you typed. It works only while Nightloom is running.
        </p>
        <QuickEntrySetting />
      </section>
    </div>
  {:else if selected === "notifications"}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Notifications</h2>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <!-- The turn-end banner (nightshift backlog 079): two switches, one
           per kind. The rule they cannot change is the focus one — a
           window in front is never notified. -->
      <section class="card">
        <div class="ch"><span class="t">Notifications</span></div>
        <p class="note small">
          A native banner while Nightloom is behind another window, on either
          engine. Never for the window in front — except the Refresh-now one,
          which you asked for by pressing the button. Clicking one brings
          Nightloom forward.
        </p>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={notifyPrefs.turnEnd}
            onchange={(e) => setNotify("turnEnd", e.currentTarget.checked)}
          />
          <span>When a turn finishes — files changed, tokens, time</span>
        </label>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={notifyPrefs.needsYou}
            onchange={(e) => setNotify("needsYou", e.currentTarget.checked)}
          />
          <span>When a turn needs you — a permission, a question, a plan</span>
        </label>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={notifyPrefs.usageRefresh}
            onchange={(e) => setNotify("usageRefresh", e.currentTarget.checked)}
          />
          <span>When Usage & Cost → Refresh now finishes — the figures; clicking it opens that page. Never for the automatic refresh</span>
        </label>
      </section>
    </div>
  {:else if selected === "sleep"}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Sleep</h2>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <!-- Sleep-safe turns (nightshift backlog 101): his `caffeinate -dis`
           made automatic while anything runs, and the turn a closed lid
           cut off resumed on wake. Here, under Notifications, per blocker
           129's default (2026-09-25; it sat in the Subscription pane from
           086 pass 2): the assertion is held for provider turns, dreams,
           captures and asides too, so the Claude-plan engine's pane was the
           wrong roof, and this is the pane of per-machine behaviour. -->
      <section class="card">
        <div class="ch"><span class="t">Sleep</span></div>
        <p class="note small">
          While a turn, dream or capture runs — on either engine — the Mac is
          kept awake (a caffeinate assertion — see it under pmset -g
          assertions). A closed lid on battery still sleeps it; on wake, a
          turn that was cut off is continued.
        </p>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={sleepPrefs.keepAwake}
            onchange={(e) => setSleep("keepAwake", e.currentTarget.checked)}
          />
          <span>Keep the Mac awake while a turn runs</span>
        </label>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={sleepPrefs.keepDisplayAwake}
            disabled={!sleepPrefs.keepAwake}
            onchange={(e) => setSleep("keepDisplayAwake", e.currentTarget.checked)}
          />
          <span>Keep the display on too</span>
        </label>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={sleepPrefs.resumeAfterSleep}
            onchange={(e) => setSleep("resumeAfterSleep", e.currentTarget.checked)}
          />
          <span>Resume a turn interrupted by sleep</span>
        </label>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={sleepPrefs.resumeAsks}
            disabled={!sleepPrefs.resumeAfterSleep}
            onchange={(e) => setSleep("resumeAsks", e.currentTarget.checked)}
          />
          <span>Ask first (a Resume toast) instead of resuming automatically</span>
        </label>
      </section>
    </div>
  {:else if selected === "animations"}
    <!-- Appearance → Animations (nightshift backlog 395, his ask 2026-10-19:
         "put both A and B as two diff options for the thinking block's
         animation"). One card per animated moment; the rewind and the
         delete (396, 397) join as cards of their own below this one. -->
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Animations</h2>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <p class="note">
        How things arrive and leave in the transcript. Each choice applies to
        the next time it happens and is remembered. With Reduce motion on in
        macOS, every one of them is a plain fade.
      </p>
      <section class="card">
        <div class="ch"><span class="t">Thinking block</span></div>
        <p class="note small">How a reply's thinking block comes in when the model starts thinking.</p>
        <div class="anims" role="radiogroup" aria-label="Thinking block arrival">
          {#each OFFERED_STYLES as s (s.id)}
            <div class="anim" use:wholeCardPicks class:on={arrival === s.id}>
              <button
                class="anim-pick"
                role="radio"
                aria-checked={arrival === s.id}
                onclick={() => pickArrival(s.id)}
              >
                <span class="anim-name"><b>{s.id}</b> {s.name}</span>
                <span class="anim-blurb">{s.blurb}</span>
              </button>
              <div class="anim-stage" aria-hidden="true">
                <!-- Item 716 part 5: the real reply's thinking block, ~~a stand-in drawing (anim-block)~~. -->
                <div class="arr-host" bind:this={arrivalBlock[s.id]}><ThinkingArrivalSample /></div>
                <div class="anim-composer" bind:this={arrivalFrom[s.id]}></div>
              </div>
              <div class="anim-foot">
                <button class="ns-btn ghost small" onclick={() => previewArrival(s.id)}>Preview</button>
                {#if arrival === s.id}<span class="anim-on">In use</span>{/if}
              </div>
            </div>
          {/each}
        </div>
        <!-- Item 610 (his ask 2026-11-10: "put it in like the thinking block
             section with animations"): the Thinking motion (589, moved here
             from its own card by 609) joins this card under its own
             sub-heading — arrival above, the motion while it thinks below.
             Each choice's stage is the real reply running that motion
             (StepMotionPreview); Preview starts its loop over. Filament IV
             only, as before (Classic's trace has no running motion). -->
        {#if !classic()}
          <div class="f4-only motion-sub">
            <div class="sub-h">While it thinks</div>
            <p class="note small">
              How the running step moves while the model works: the light on its thread, its mark and the bar's head.
              {#if motionStill}Reduce motion is on in macOS, so the step holds still.{/if}
            </p>
            <div class="anims three motion-picks" role="radiogroup" aria-label="Thinking motion">
              {#each STEP_MOTIONS as m (m.id)}
                <div class="anim" use:wholeCardPicks class:on={stepMotion.value === m.id}>
                  <button
                    class="anim-pick"
                    role="radio"
                    aria-checked={stepMotion.value === m.id}
                    onclick={() => pickStepMotion(m.id)}
                  >
                    <span class="anim-name">{m.name}</span>
                    <span class="anim-blurb">{m.note}</span>
                  </button>
                  <div class="anim-stage motion-stage" aria-hidden="true">
                    <StepMotionPreview motion={m.id} run={motionRun[m.id] ?? 0} />
                  </div>
                  <div class="anim-foot">
                    <button class="ns-btn ghost small" onclick={() => replayStepMotion(m.id)}>Preview</button>
                    {#if stepMotion.value === m.id}<span class="anim-on">In use</span>{/if}
                  </div>
                </div>
              {/each}
            </div>
          </div>
          <!-- Item 617 (own block): how a reply's text arrives while it streams. Filament IV only (Classic keeps the word rise). -->
          <div class="f4-only motion-sub">
            <div class="sub-h">Reply text</div>
            <p class="note small">
              How a reply's words show while it streams.
              {#if motionStill}Reduce motion is on in macOS, so the text shows as it arrives.{/if}
            </p>
            <div class="anims motion-picks" role="radiogroup" aria-label="Reply text">
              {#each REPLY_LOOKS as l (l.id)}
                <div class="anim" use:wholeCardPicks class:on={replyLook.value === l.id}>
                  <button class="anim-pick" role="radio" aria-checked={replyLook.value === l.id} onclick={() => setReplyLook(l.id)}>
                    <span class="anim-name">{l.name}</span>
                    <span class="anim-blurb">{l.note}</span>
                  </button>
                  <!-- Item 716: a sample reply streaming in this look, looping (the real motion). -->
                  <div class="anim-stage rl-stage" aria-hidden="true"><ReplyLookDemo look={l.id} /></div>
                  <div class="anim-foot">
                    {#if replyLook.value === l.id}<span class="anim-on">In use</span>{/if}
                  </div>
                </div>
              {/each}
            </div>
          </div>
          <!-- End item 617. -->
        {/if}
      </section>
      {#each MOTION_KINDS as mk (mk.kind)}
        <section class="card">
          <div class="ch"><span class="t">{mk.title}</span></div>
          <p class="note small">{mk.note}</p>
          <div class="anims three" role="radiogroup" aria-label={mk.title}>
            {#each OFFERED_MOTIONS[mk.kind] as s (s.id)}
              {@const key = `${mk.kind}:${s.id}`}
              {@const done = !!motionDone[key]}
              <div class="anim" use:wholeCardPicks class:on={motionPick[mk.kind] === s.id}>
                <button
                  class="anim-pick"
                  role="radio"
                  aria-checked={motionPick[mk.kind] === s.id}
                  onclick={() => pickMotion(mk.kind, s.id)}
                >
                  <span class="anim-name"><b>{s.id}</b> {s.name}</span>
                  <span class="anim-blurb">{s.blurb}</span>
                </button>
                <div class="anim-stage msg-stage" aria-hidden="true">
                  <div class="mini-view" bind:this={motionView[key]}>
                    <div class="mini-inner">
                      <div class="mini-reply">Sure — it hashes the lockfile.</div>
                      {#if mk.kind === "rewind" && done}
                        <div class="mini-rewound">2 messages rewound</div>
                      {:else}
                        <div class="user-turn mini-turn" class:removed={mk.kind === "delete" && done} data-turn="1">
                          <div class="user-bubble mini-bubble" class:gone={mk.kind === "delete" && done}>
                            {mk.kind === "delete" && done ? REMOVED_PLACEHOLDER : "Why does CI still miss?"}
                          </div>
                        </div>
                        <div class="mini-reply">The toolchain bump changes the key.</div>
                      {/if}
                    </div>
                  </div>
                  <div class="anim-composer mini-box" bind:this={motionBox[key]}>
                    {#if mk.kind === "rewind" && done}<span class="mini-typed">Why does CI still miss?</span>{/if}
                  </div>
                </div>
                <div class="anim-foot">
                  <button class="ns-btn ghost small" onclick={() => previewMotion(mk.kind, s.id)}>Preview</button>
                  {#if motionPick[mk.kind] === s.id}<span class="anim-on">In use</span>{/if}
                </div>
              </div>
            {/each}
          </div>
        </section>
      {/each}
      <!-- Item 632 (agent E, wave 5; his ask 2026-11-11: "something more
           interesting in the background"): the new-chat page's ground, each
           look looping on its card. Filament only — Classic's new-chat page
           has its own. Under Reduce motion the page keeps the still dots. -->
      {#if !classic()}
        <section class="card">
          <div class="ch"><span class="t">New-chat background</span></div>
          <p class="note small">
            What moves behind the wheel on the new-chat page.
            {#if motionStill}Reduce motion is on in macOS, so Horizon and Radar hold one still pose and Default keeps the still dots.{/if}
          </p>
          <div class="anims three" role="radiogroup" aria-label="New-chat background">
            {#each groundCards as g (g.id)}
              <div class="anim" use:wholeCardPicks class:on={groundPick.value === g.id}>
                <button class="anim-pick" role="radio" aria-checked={groundPick.value === g.id} onclick={() => setGroundPick(g.id)}>
                  <span class="anim-name">{g.name}</span>
                  <span class="anim-blurb">{g.note}</span>
                </button>
                <GroundPreview look={g.id} />
                <div class="anim-foot">
                  {#if groundPick.value === g.id}<span class="anim-on">In use</span>{/if}
                </div>
              </div>
            {/each}
          </div>
        </section>
      {/if}
      <!-- End item 632. -->
    </div>
  {:else if selected === "remote"}
    <!-- Item 1060 (his words, 2026-11-30: "the entire remote section of the
         settings … is kind of confusing"): one page for how the phone
         reaches Nightloom. On top, one sentence per path — this Mac (over
         Tailscale, nightshift backlog 091: a listener bound to the Mac's
         Tailscale address and nothing else, off by default) and the away
         server (item 268) — then the one code that adds a phone (item 588:
         it pairs both hosts when the away server is set), the phones
         allowed to send, and the projects that go along. Tokens, addresses,
         the Mac's self-test and the port sit under Advanced, which keeps
         its fold. Every control of the old Phone and Away server pages is
         here; none was removed. -->
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Phone</h2>
        <span class="slug">{remoteNavLine(remote, away)}</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>

      <section class="card">
        <div class="ch"><span class="t">How your phone reaches Nightloom</span></div>
        <label class="dream-auto phone-switch">
          <input
            type="checkbox"
            checked={phoneWanted(remote)}
            disabled={remoteBusy}
            onchange={(e) => remoteToggle(e.currentTarget.checked)}
          />
          <span>Phone can reach Nightloom</span>
        </label>
        <p class="path-line"><span class="dot" class:ok={macPathOk(remote)}></span><span>{macPathLine(remote)}</span></p>
        <p class="path-line"><span class="dot" class:ok={awayPathOk(away)}></span><span>{awayPathLine(away)}</span></p>
        {#if remoteError}<p class="error">{remoteError}</p>{/if}
        {#if away?.last_error}<p class="error">{away.last_error}</p>{/if}
        {#if awayError}<p class="error">{awayError}</p>{/if}
        {#if away?.url}
          <div class="remote-actions">
            <button class="ns-btn" disabled={awayBusy || !away?.url} onclick={() => void awayRun(awaySyncNow)}>
              {awayBusy || away?.running ? "Syncing…" : "Sync now"}
            </button>
            <span class="note small">Last sent up: {clock12(away?.last_push ?? null)} · Last brought down: {clock12(away?.last_pull ?? null)}</span>
          </div>
        {/if}
      </section>

      <section class="card">
        <div class="ch"><span class="t">Add a phone</span></div>
        <p class="note small">{addPhoneLine(remote)}</p>
        {#if phoneWanted(remote) && remote?.phone_qr_svg}
          <div class="remote-qr">{@html remote.phone_qr_svg}</div>
        {/if}
      </section>

      <!-- Item 993g: the phones allowed to send from a card; a phone's ask waits here for his Allow. -->
      <section class="card">
        <div class="ch"><span class="t">Phones allowed to send</span></div>
        <PhoneKeys />
      </section>

      <!-- Item 268 step 3 / 1045: which projects go along to the away server. Behaviour unchanged by 1060; only moved here. -->
      <section class="card">
        <div class="ch"><span class="t">Projects available away</span></div>
        <p class="note small">
          {markedLine(away?.projects ?? [])} A project that is not marked sends
          nothing; unmarking one removes its copies from the server at the next
          sync. Incognito chats are never sent.
        </p>
        {#if (away?.projects.length ?? 0) > 8}
          <input autocorrect="off" autocapitalize="off" spellcheck="false" class="away-filter" type="search" placeholder="Filter projects" bind:value={awayFilter} aria-label="Filter projects" />
        {/if}
        {#if (away?.projects.length ?? 0) > 0}
          <label class="dream-auto away-all">
            <input
              type="checkbox"
              checked={awayAllState === "all"}
              indeterminate={awayAllState === "mixed"}
              disabled={awayBusy}
              aria-label="Mark all projects available away"
              onclick={awayMarkAllClick}
            />
            <span>Mark all</span>
          </label>
          {#if awayUnmarkAsk}
            <div class="remote-actions away-unmark-ask">
              <span class="note small">{unmarkAllPrompt(away?.projects ?? [])}</span>
              <button class="ns-btn" disabled={awayBusy} onclick={awayUnmarkAll}>Unmark all</button>
              <button class="ns-btn" onclick={() => (awayUnmarkAsk = false)}>Cancel</button>
            </div>
          {/if}
        {/if}
        <div class="away-projects">
          {#each orderedProjects(away?.projects ?? [], awayFilter) as p (p.id)}
            <label class="dream-auto">
              <input
                type="checkbox"
                checked={p.available}
                disabled={awayBusy}
                onchange={(e) => void awayRun(() => awaySetProject(p.id, e.currentTarget.checked))}
              />
              <span>{p.name}</span>
            </label>
          {/each}
        </div>
      </section>

      <SettingsGroup fold="remote/advanced" title="Advanced" summary="tokens, addresses, the Mac's test, the port">
        <div class="remote-adv">
        <p class="note">
          This Mac, over Tailscale: the open project's chats, a chat's
          transcript as it streams, Send, Stop, and the approval cards.
          Reachable only from devices on your tailnet — the listener binds the
          Mac's Tailscale address and nothing else. The turn still runs here.
        </p>
        <p class="note">
          The away server is a copy of Nightloom on a server, for when the Mac
          is asleep. While the app is open the Mac sends it your memory, the
          vault and the projects marked "available away" every {away?.interval_minutes ?? 15} minutes
          and at quit, and brings home the chats you started there. A Mac
          chat continued from the phone comes back as a copy beside the
          original; the original is never changed on the server.
        </p>

        <section class="card">
          <div class="ch"><span class="t">The phone's link</span></div>
          <p class="note small">What the "Add a phone" code opens, its tokens hidden.</p>
          {#if phoneWanted(remote) && remote?.phone_url}
            <p class="note small remote-mono">{maskedLink(remote.phone_url)}</p>
          {:else}
            <p class="note small">No link while the switch is off.</p>
          {/if}
        </section>

        <!-- The away server (item 268 step 3). The token is read from a file by the app and never shown. -->
        <section class="card">
          <div class="ch"><span class="t">Away server</span></div>
          <p class="note small">{awayHeadline(away)}</p>
          <label class="handoff-row">
            <span>Address</span>
            <input
              type="url"
              class="away-url"
              placeholder="https://… (empty = off)"
              bind:value={awayUrl}
              oninput={() => (awayUrlTouched = true)}
              onkeydown={(e) => {
                if (e.key === "Enter") awaySaveUrl();
              }}
              disabled={awayBusy}
              aria-label="The away server's address"
            />
            <button class="ns-btn" disabled={awayBusy || !awayUrlTouched} onclick={awaySaveUrl}>Save</button>
          </label>
          <p class="note small remote-mono">{tokenLine(away)}</p>
          {#if away?.last_summary && !away?.last_error}<p class="note small">{away.last_summary}</p>{/if}
        </section>

        <section class="card">
          <div class="ch"><span class="t">This Mac's listener</span></div>
          <label class="handoff-row">
            <span>Port</span>
            <input
              type="number"
              min="1"
              max="65535"
              step="1"
              bind:value={remotePort}
              disabled={remoteBusy || !!remote?.on}
              aria-label="The listener's port"
            />
            <span class="remote-mono">{remote?.address ? `bound to ${remote.address}` : "Tailscale is not up on this Mac"}</span>
          </label>
          <label class="dream-auto">
            <input
              type="checkbox"
              checked={!!remote?.keep_awake}
              disabled={remoteBusy}
              onchange={(e) => void remoteRun(() => api.remoteSetKeepAwake(e.currentTarget.checked))}
            />
            <span>Keep the Mac awake while remote is on (needs System → Sleep's first switch; a closed lid on battery still sleeps it)</span>
          </label>
          <div class="remote-actions">
            <button class="ns-btn" disabled={selfTesting || !remote?.on} onclick={() => void runSelfTest()}>
              {selfTesting ? "Testing…" : "Test from this Mac"}
            </button>
          </div>
          {#if selfTest}
            <!-- The listener asked at its own address from this Mac: if this
                 fails, the phone cannot reach it either (backlog 154). -->
            <p class="note small" class:error={!selfTest.ok}>{selfTestLine(selfTest)}</p>
          {/if}
        </section>

        <section class="card">
          <div class="ch"><span class="t">This Mac's own code</span></div>
          <p class="note small">
            The phone's key. Scan the code with the camera — Safari opens the
            page with the token in it, once — or paste the text into the page.
            Regenerate when a phone should stop having it; every phone then
            scans again, and asks again before it can send.
          </p>
          {#if remote?.qr_svg}
            <div class="remote-qr">{@html remote.qr_svg}</div>
            <!-- The address without the token: the token is the QR's and the
                 Show button's to reveal, not the page's to print (review
                 2026-09-17 FA10, backlog 132). -->
            <p class="note small remote-mono">{remoteRevealed ? remote.setup_url : (remote.setup_url ?? "").replace(/#token=.*$/, "#token=…")}</p>
          {:else if remote?.has_token}
            <p class="note small">The code needs the Tailscale address — open the Tailscale app and sign in.</p>
          {:else}
            <p class="note small">No token yet: one is made when the listener first goes on.</p>
          {/if}
          <div class="remote-actions">
            {#if remote?.token}
              <button class="ns-btn" onclick={() => (remoteRevealed = !remoteRevealed)}>{remoteRevealed ? "Hide" : "Show"} the token</button>
              <CopyButton copied={tokenCopied} label="Copy the token" onclick={() => void copyToken()} />
            {/if}
            <button class="ns-btn" disabled={remoteBusy} onclick={() => void remoteRun(() => api.remoteToken(!!remote?.has_token))}>
              {remote?.has_token ? "Regenerate" : "Make a token"}
            </button>
          </div>
          {#if remoteRevealed && remote?.token}<p class="note small remote-mono">{remote.token}</p>{/if}
        </section>
        </div>
      </SettingsGroup>
    </div>
  {:else if selected === "claude-code"}
    <!-- The Claude Code engine's pane (nightshift backlog 086 pass 2,
         blocker 120; grouped and searchable since backlog 546, 2026-11-10:
         "i always get lost in all of the diff settings in there"). Four
         folded groups, each header saying what it is set to; the filter
         narrows to matching controls; each long explanation is behind the
         "?" beside its control. Every control and binding is as it was. -->
    <div class="pane sub-pane">
      <div class="pane-head">
        <h2 class="pane-title">Subscription</h2>
        <span class="slug">the engine on your Claude plan — its defaults</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>

      <div class="sub-filter">
        <Icon name="search" size={13} />
        <input data-no-swap
          type="text"
          autocorrect="off"
          autocapitalize="off"
          spellcheck="false"
          placeholder="Find a setting — hand-off, model, update…"
          aria-label="Find a Subscription setting"
          value={subFilter}
          oninput={(e) => setPaneFilter("subscription", e.currentTarget.value)}
          onkeydown={onSubFilterKey}
        />
        {#if subFiltering}
          <span class="sub-count">{matchCount(subFilter)} of {SUB_CONTROLS.length}</span>
          <button class="sub-clear" aria-label="Clear the filter" use:tip={"Clear (esc)"} onclick={() => setPaneFilter("subscription", "")}><Icon name="x" size={12} /></button>
        {/if}
      </div>
      {#if subFiltering && matchCount(subFilter) === 0}
        <p class="note small">No setting here matches “{subFilter}”.</p>
      {/if}

      <SettingsGroup fold="subscription/handoff" title={subTitle("handoff")} summary={subSummaries.handoff} filtering={subFiltering} matches={subMatches("handoff")}>
        <SettingRow fold="subscription/handoff-default" shown={subShown("handoff-default")}>
          {#snippet label()}<span>Hand off every chat at</span>{/snippet}
          {#snippet control()}
            <label class="sub-num">
              <input
                type="number"
                min="1"
                max="100"
                step="1"
                value={handoffDefaultPct}
                aria-label="Hand-off threshold, percent of the context window, for every chat"
                onchange={(e) => setHandoffDefaultPct((e.currentTarget as HTMLInputElement).value)}
              />
              <span>% of the window</span>
            </label>
          {/snippet}
          {#snippet help()}
            For every chat without a mark of its own (70% to begin with). What a
            chat on this engine does when its context window fills: the CLI's
            own auto-compact is off on this engine; instead, past the mark, the
            composer shows a notice with <em>Wrap up now</em>, which sends the
            wrap-up message as a turn of its own — the model finishes what is
            half-done, writes <code>HANDOFF.md</code> (creating it in a project that has
            none), and
            ends with a start prompt that a linked new chat opens with, never sent by itself.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/handoff-cap" shown={subShown("handoff-cap")}>
          {#snippet label()}<span>or at</span>{/snippet}
          {#snippet control()}
            <label class="sub-num">
              <input
                type="number"
                min="0"
                step="10"
                value={handoffCapK}
                aria-label="Hand-off token cap, thousands of tokens, for every chat without a mark of its own"
                onchange={(e) => setHandoffCapK((e.currentTarget as HTMLInputElement).value)}
              />
              <span>k tokens, whichever first</span>
            </label>
          {/snippet}
          {#snippet help()}
            300k to begin with, the practices' stop point: 140k on a 200k
            window, 300k on a 1M one; 0 for no cap. A chat's own mark is not
            capped.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/handoff-chat" shown={subShown("handoff-chat")}>
          {#snippet label()}
            {#if handoffChat}
              <span>This chat, <em>{handoffChatName}</em>, at</span>
            {:else}
              <span class="dim">This chat — open a chat to give it a mark of its own</span>
            {/if}
          {/snippet}
          {#snippet control()}
            {#if handoffChat}
              <label class="sub-num">
                <input
                  type="number"
                  min="1"
                  max="100"
                  step="1"
                  value={handoffChatPct}
                  aria-label="Hand-off threshold, percent of the context window, for the open chat"
                  onchange={(e) => setHandoffChatPct((e.currentTarget as HTMLInputElement).value)}
                />
                <span>%{handoffChatOwn ? " — its own" : " — the default"}</span>
              </label>
              {#if handoffChatOwn}
                <button class="ns-btn ghost small" onclick={clearHandoffChatPct}>Use the default</button>
              {/if}
            {/if}
          {/snippet}
          {#snippet help()}
            The open chat's own mark, set here any time. At 100 it asks only
            when the window is full. <em>Use the default</em> drops the
            chat's own mark.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/handoff-away" shown={subShown("handoff-away")}>
          {#snippet label()}<span>When you are away</span>{/snippet}
          {#snippet control()}<span class="sub-val">queued by itself</span>{/snippet}
          {#snippet help()}
            Away from the chat — nothing sent or typed for a minute and the
            window not in front — when the mark is crossed, the wrap-up is put
            in the composer's queue and goes when the turn ends; the queue's ×
            takes it back. With you present, only the notice shows.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/handoff-warm" shown={subShown("handoff-warm")}>
          {#snippet label()}<span>Before the cache lapses</span>{/snippet}
          {#snippet control()}
            <select
              value={warmWrap.mode}
              aria-label="What Nightloom does when a big idle chat's cache is about to lapse"
              onchange={(e) => {
                const v = e.currentTarget.value;
                if (isWarmMode(v)) setWarmMode(v);
              }}
            >
              {#each WARM_MODES as m (m)}
                <option value={m}>{warmModeLabel(m)}</option>
              {/each}
            </select>
          {/snippet}
          {#snippet help()}
            Five minutes before a big chat's cache goes cold, with no turn running and
            keep-warm off: <em>Offer</em> (to begin with) shows a line over the box with
            <em>Wrap up now</em>; <em>Do it</em> sends the wrap-up then, when you are away
            (else it offers); <em>Off</em> does nothing. A wrap-up sent warm reads the history
            back from the cache — on Opus 5.5 about a fortieth of what it costs once cold,
            when it is all written again. Nothing is ever compacted.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/handoff-warm-size" shown={subShown("handoff-warm-size")}>
          {#snippet label()}<span>A big chat is over</span>{/snippet}
          {#snippet control()}
            <label class="sub-num">
              <input
                type="number"
                min="0"
                step="10"
                value={Math.round(warmWrap.minTokens / 1000)}
                aria-label="The size, thousands of tokens, past which a chat is offered the warm wrap-up and the cold chip"
                onchange={(e) => {
                  const n = Number((e.currentTarget as HTMLInputElement).value);
                  if (Number.isFinite(n) && n >= 0) setWarmMinTokens(Math.round(n) * 1000);
                }}
              />
              <span>k tokens</span>
            </label>
          {/snippet}
          {#snippet help()}
            150k to begin with; 0 for never. The same size gates the chip a cold chat shows
            when you come back to it: <em>Hand off</em> or <em>Keep</em>, each with what the
            next send costs.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/handoff-message" shown={subShown("handoff-message")} stack>
          {#snippet label()}
            <span>The wrap-up message</span>
            <span class="sub-tag">{hasOwnDefaultMessage() ? "edited" : "built-in"}</span>
          {/snippet}
          {#snippet control()}
            <textarea data-no-swap
              class="handoff-msg"
              rows="9"
              autocorrect="off"
              autocapitalize="off"
              spellcheck="false"
              aria-label="The default wrap-up message"
              value={handoffDefaultMessage()}
              oninput={(e) => setHandoffDefaultMessage((e.currentTarget as HTMLTextAreaElement).value)}
            ></textarea>
            {#if hasOwnDefaultMessage()}
              <div class="sub-actions"><button class="ns-btn ghost small" onclick={() => setHandoffDefaultMessage("")}>Reset to default</button></div>
            {/if}
            <!-- Item 760: his September copy, replaced once, offered back. -->
            {#if replacedMessage()}
              {@const r = replacedMessage()}
              <p class="handoff-replaced">
                On {new Date(r?.at ?? 0).toLocaleString("en-US", { month: "short", day: "numeric", hour: "numeric", minute: "2-digit", hour12: true })}
                Nightloom put the current wrap-up here in place of your September copy, which told the model to
                overwrite HANDOFF.md (losing every earlier hand-off) and asked for the old <code>start-prompt</code> fence.
                Your line about updating CLAUDE.md and other MD files is step 2 now.
              </p>
              <div class="sub-actions"><button class="ns-btn ghost small" onclick={restoreReplacedMessage}>Restore my old message</button></div>
            {/if}
          {/snippet}
          {#snippet help()}
            What <em>Wrap up now</em> sends, as typed. Keep the ask for a prompt between
            <code>&lt;handoff&gt;</code> and <code>&lt;/handoff&gt;</code>: that is what the new chat's first message
            is read out of, shown as a card with <em>Continue with this prompt</em> (a fenced <code>start-prompt</code> block still works); without one the chat box offers an unsent new chat with the read order alone. A chat can edit its
            own copy on the notice without changing this.
            {#if hasOwnDefaultMessage()}<em>Edited; Reset to default restores the built-in text (a box left empty reads as the built-in after a relaunch).</em>{:else}<em>The built-in text ({WRAP_UP.length} characters), for a project with a backlog/ or a HANDOFF.md; a project with neither gets a shorter built-in that still writes HANDOFF.md (creating it) but names no mdcheck or backlog step (items 1007, 1025). Your own text is sent as written in every project. Either way the next chat's first message ends with where this chat's full conversation can be searched.</em>{/if}
          {/snippet}
        </SettingRow>
        <!-- The read order (nightshift backlog 193; item 520): the new chat's
             box text when the wrap-up reply wrote no prompt. -->
        <SettingRow fold="subscription/handoff-readorder" shown={subShown("handoff-readorder")} stack>
          {#snippet label()}
            <span>The read order</span>
            <span class="sub-tag">{hasOwnDefaultReadOrder() ? "edited" : "built-in"}</span>
          {/snippet}
          {#snippet control()}
            <textarea data-no-swap
              class="handoff-msg"
              rows="6"
              autocorrect="off"
              autocapitalize="off"
              spellcheck="false"
              aria-label="The default read order a continued chat opens with"
              placeholder="No read order — a continued chat opens with the model's start prompt alone"
              value={defaultReadOrder()}
              oninput={(e) => setDefaultReadOrder((e.currentTarget as HTMLTextAreaElement).value)}
            ></textarea>
            {#if hasOwnDefaultReadOrder()}
              <div class="sub-actions"><button class="ns-btn ghost small" onclick={clearDefaultReadOrder}>Reset to default</button></div>
            {/if}
          {/snippet}
          {#snippet help()}
            Used only when a wrap-up reply wrote no prompt: the new chat's box
            opens with this text, unsent. When there is a prompt, <em>Continue
            with this prompt</em> sends the prompt alone — the wrap-up asks the
            model to open it with what to read. A copy a chat already has of its
            own stays with it and the chats that continue it.
            {#if hasOwnDefaultReadOrder()}<em>Edited; Reset to default restores the built-in read order.</em>{:else}<em>The built-in read order: the newest HANDOFF.md section, then the two indexes in a project with a backlog/; elsewhere the HANDOFF.md section alone.</em>{/if}
          {/snippet}
        </SettingRow>
      </SettingsGroup>

      <SettingsGroup fold="subscription/models" title={subTitle("models")} summary={subSummaries.models} filtering={subFiltering} matches={subMatches("models")}>
        <SettingRow fold="subscription/models-list" shown={subShown("models-list")} stack>
          {#snippet label()}<span>Model list</span>{/snippet}
          {#snippet control()}
            <ul class="model-list">
              {#each modelList.models as m, i (m)}
                <li class="model-row">
                  <code>{m}</code>
                  <span class="spacer"></span>
                  <button class="ns-btn ghost small" aria-label="Move {m} up" disabled={i === 0} onclick={() => setModelList(moveModel(modelList.models, m, -1))}>↑</button>
                  <button class="ns-btn ghost small" aria-label="Move {m} down" disabled={i === modelList.models.length - 1} onclick={() => setModelList(moveModel(modelList.models, m, 1))}>↓</button>
                  <button class="ns-btn ghost small" aria-label="Remove {m}" disabled={modelList.models.length === 1} onclick={() => setModelList(removeModel(modelList.models, m))}><Icon name="trash" size={12} /></button>
                </li>
              {/each}
            </ul>
            <div class="sub-actions">
              <button
                class="ns-btn ghost small"
                use:tip={"Back to the built-in aliases: fable, opus, sonnet, haiku"}
                onclick={() => setModelList([])}>Reset to built-in</button
              >
            </div>
          {/snippet}
          {#snippet help()}
            What every model picker on this engine offers — the rail, the
            composer's chip, the council, and the phone — in this order. An
            alias (<code>sonnet</code>) follows the CLI to the newest model of
            its family; a full id (<code>claude-sonnet-5-5</code>) stays put.
            A model released after this build: add its id below.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/models-add" shown={subShown("models-add")} stack>
          {#snippet label()}<span>Add a model</span>{/snippet}
          {#snippet control()}
            <div class="model-row">
              <input data-no-swap
                class="model-add"
                type="text"
                autocorrect="off"
                autocapitalize="off"
                spellcheck="false"
                placeholder="an alias or a full id, e.g. claude-sonnet-5-5"
                aria-label="A model to add"
                bind:value={newModelId}
                onkeydown={(e) => e.key === "Enter" && addModelId()}
              />
              <button class="ns-btn ghost small" disabled={!newModelId.trim()} onclick={addModelId}><Icon name="plus" size={12} /> Add</button>
            </div>
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/models-away" shown={subShown("models-away")}>
          {#snippet label()}<span>Away server's default</span>{/snippet}
          {#snippet control()}
            <select
              value={modelList.awayDefault ?? ""}
              aria-label="The away server's default model"
              onchange={(e) => setModelList(modelList.models, e.currentTarget.value || null)}
            >
              <option value="">the server's own (its --model)</option>
              {#each modelList.models as m (m)}
                <option value={m}>{m}</option>
              {/each}
              {#if modelList.awayDefault && !modelList.models.includes(modelList.awayDefault)}
                <option value={modelList.awayDefault}>{modelList.awayDefault}</option>
              {/if}
            </select>
          {/snippet}
          {#snippet help()}
            What a turn on the away server runs on when the phone's rail names
            no model. The server reads this file from the copy the Mac's sync
            sends; until one arrives it uses the model it was deployed with.
          {/snippet}
          {#if modelList.error}<p class="note small">{modelList.error}</p>{/if}
        </SettingRow>
      </SettingsGroup>

      <!-- His subagent rules in words, the default (nightshift backlog
           291): what a chat with no rules of its own states in its
           subagent rules layer. Saved as he types. -->
      <SettingsGroup fold="subscription/subagents" title={subTitle("subagents")} summary={subSummaries.subagents} filtering={subFiltering} matches={subMatches("subagents")}>
        <SettingRow fold="subscription/subagents-default" shown={subShown("subagents-default")} stack>
          {#snippet label()}<span>For every chat with none of its own</span>{/snippet}
          {#snippet control()}
            <textarea
              class="rules-default"
              rows="5"
              placeholder="e.g. At most two subagents at once. Only for broad searches or long research; do bounded tasks yourself."
              aria-label="Default subagent rules"
              value={subagentRules.store.default}
              oninput={(e) => setDefaultRules((e.currentTarget as HTMLTextAreaElement).value)}
            ></textarea>
          {/snippet}
          {#snippet help()}
            Your rules for subagents in plain words, for every chat that has
            none of its own (a chat's own are in the rail, under Subagent rules).
            They reach the model beside the exact limits, which Nightloom enforces
            whatever the words say. Saved as you type.
          {/snippet}
        </SettingRow>
      </SettingsGroup>

      <!-- (The Sleep card of backlog 101 stood here from 086 pass 2 until
           2026-09-25; it moved to Appearance → Palette, under
           Notifications, per blocker 129's default — see it there.) -->

      <!-- Claude Code's version (nightshift backlog 182): the check the
           bell's notice comes from, the same Update / Now… buttons, and
           the switch that updates by itself at a cold moment. -->
      <SettingsGroup fold="subscription/updates" title={subTitle("updates")} summary={subSummaries.updates} filtering={subFiltering} matches={subMatches("updates")}>
        <SettingRow fold="subscription/updates-cli" shown={subShown("updates-cli")}>
          {#snippet label()}
            <span>Claude Code
              {#if cli.status}<strong class="sub-mono">{cli.status.installed ?? "unknown"}</strong>{/if}
            </span>
          {/snippet}
          {#snippet control()}
            <button
              class="ns-btn ghost small"
              disabled={cli.checking || cli.updating}
              use:tip={"claude --version against the release feed — no tokens"}
              onclick={() => void checkCli(true)}>{cli.checking ? "Checking…" : "Check now"}</button
            >
          {/snippet}
          {#if cli.status}
            <p class="note small">
              Installed <strong>{cli.status.installed ?? "unknown"}</strong>{" "}
              {#if cli.status.latest}· newest on the {cli.status.channel} channel <strong>{cli.status.latest}</strong>{" "}{/if}
              · checked {relativeTime(cli.status.checked_at)}{cli.status.latest && !cli.status.behind ? " — up to date" : ""}.
            </p>
            <p class="note small remote-mono">{cli.status.binary}</p>
            {#if cli.status.error}<p class="note small">{cli.status.error}</p>{/if}
            {#if cli.status.updates_disabled}
              <p class="note small">Updates are switched off for the CLI ({cli.status.updates_disabled}), so Nightloom offers none.</p>
            {:else if cli.status.behind}
              <p class="note small">{cliNoticeDetail(cli.status, curatedAnthropic())}</p>
            {/if}
          {:else}
            <p class="note small">{cli.error ?? "Not checked yet — the first check runs shortly after launch, then every six hours."}</p>
          {/if}
          <CliUpdateActions />
          {#if cli.result}
            <details class="cli-out">
              <summary>The last update's output</summary>
              <pre>{cli.result.output || "(none)"}</pre>
            </details>
          {/if}
        </SettingRow>
        <!-- Item 612 (agent F, wave 5) — begin: the CLI's binary, moved here
             from the Model tab under Filament ("wtf is binary bro"); Classic's
             rail keeps its own field too. The same draft field, applied the
             same way (a reconnect on the Claude Code engine). -->
        <SettingRow fold="subscription/updates-binary" shown={subShown("updates-binary")}>
          {#snippet label()}<span>Claude Code binary</span>{/snippet}
          {#snippet control()}
            <input data-no-swap
              autocorrect="off"
              autocapitalize="off"
              spellcheck="false"
              type="text"
              class="cli-binary"
              placeholder="claude"
              aria-label="Claude Code binary"
              bind:value={app.draft.agentBinary}
              onchange={() => {
                if (app.draft.engine === "claude-code") scheduleApply();
              }}
            />
          {/snippet}
          {#snippet help()}
            Which <code>claude</code> program Nightloom runs. Leave it empty — it is
            looked for on your PATH, then in ~/.local/bin, /opt/homebrew/bin and
            /usr/local/bin. Only give a full path if you installed it somewhere else.
          {/snippet}
        </SettingRow>
        <!-- Item 612 — end. -->
        <SettingRow fold="subscription/updates-auto" shown={subShown("updates-auto")}>
          {#snippet label()}
            <label class="dream-auto cli-auto">
              <input type="checkbox" checked={cli.prefs.auto} onchange={(e) => setAutoUpdate(e.currentTarget.checked)} />
              <span>Keep Claude Code up to date</span>
            </label>
          {/snippet}
          {#snippet help()}
            Off (the default): a newer release shows in the bell and here, and
            waits for your Update. On: Nightloom runs <code>claude update</code>
            by itself at the first cold moment after a release — no turn
            running and every open chat's cache expired, so no chat pays a
            cache rewrite for it. Never during a turn or a Nightshift run. The
            CLI's own background updater (<code>autoUpdates</code> in
            <code>~/.claude.json</code>) is left as you set it.
          {/snippet}
        </SettingRow>
        <!-- Nightshift backlog 174: a changed memory or instructions file. -->
        <SettingRow fold="subscription/updates-layers" shown={subShown("updates-layers")}>
          {#snippet label()}
            <label class="dream-auto cli-auto">
              <input type="checkbox" checked={app.layerPrefs.autoAtCold} onchange={(e) => setAutoLayers(e.currentTarget.checked)} />
              <span>Give running chats a changed memory or instructions file at their next cold moment</span>
            </label>
          {/snippet}
          {#snippet help()}
            On (the default): a chat keeps the text it started with while its
            cache is warm, and takes the new file with its first message after
            the cache timer reads cold — the moment the prefix is rewritten
            anyway. Off: the Context page marks the layer <em>newer version
            exists</em> and waits for your Update. Either way <em>Update now</em>
            and <em>Keep this version</em> are on the mark.
          {/snippet}
        </SettingRow>
      </SettingsGroup>
      <!-- Item 608: keep-warm is automatic — on by default for every chat. -->
      <SettingsGroup fold="subscription/cache" title={subTitle("cache")} summary={subSummaries.cache} filtering={subFiltering} matches={subMatches("cache")}>
        <!-- Item 913: every chat kept warm now, each with Extend and Stop. -->
        <SettingRow fold="subscription/cache-keepers" shown={subShown("cache-keepers")} stack>
          {#snippet label()}<span>Chats kept warm now</span>{/snippet}
          {#snippet control()}<KeepersList />{/snippet}
          {#snippet help()}
            Every chat whose cache the pings are keeping warm right now, soonest
            to go cold first. Extend holds it 12 h, then 24 h, after its last
            reply; Stop ends the pings now (its switch stays as it is; showing
            the chat again starts them, as reopening its tab does).
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/cache-keepwarm" shown={subShown("cache-keepwarm")}>
          {#snippet label()}
            <label class="dream-auto cli-auto">
              <input
                type="checkbox"
                aria-label="Keep chats' caches warm automatically"
                checked={keepWarm.defaultOn ?? true}
                disabled={keepWarm.defaultOn === null}
                onchange={(e) => void flipKeepWarmDefault(e.currentTarget.checked)}
              />
              <span>Keep chats' caches warm automatically</span>
            </label>
          {/snippet}
          {#snippet help()}
            On (the default): every chat whose cache is the 1-hour kind and
            holds 50k tokens or more gets a small hidden request every 55
            minutes after its last reply, for up to {hold ? Math.round(hold.cap_ms / 3_600_000) : 8} hours{hold?.active.startsWith("sleep") ? " and never while you are usually asleep" : ""}, so your next
            message reads the context from the cache instead of paying to
            rebuild it. It stops when you send (the reply starts it again),
            close the chat's tab or delete the chat. The ♨ switch under the
            message box turns one chat off, or on while this is off; that
            choice is kept for the chat.
          {/snippet}
        </SettingRow>
        <!-- Item 1063: automatic compaction, on by default; beside keep-warm (it acts where keep-warm does not). -->
        <SettingRow fold="subscription/cache-autocompact" shown={subShown("cache-autocompact")}>
          {#snippet label()}
            <label class="dream-auto cli-auto">
              <input
                type="checkbox"
                aria-label={AUTO_COMPACT_LABEL}
                data-auto-compact-default
                checked={autoCompactDefaults.on ?? true}
                disabled={autoCompactDefaults.on === null}
                onchange={(e) => void flipAutoCompactDefault(e.currentTarget.checked)}
              />
              <span>{AUTO_COMPACT_LABEL}<small class="note small auto-compact-sub">{autoCompactSubline(autoCompactDefaults.floor, { fable: autoCompactDefaults.fable, sonnetNever: autoCompactDefaults.sonnetNever })}</small></span>
            </label>
          {/snippet}
          {#snippet help()}
            On (the default): a Claude Code chat over the floor that is not
            kept warm, not incognito, and idle is compacted just before its
            cache goes cold — Sonnet writes a ledger and the next message
            starts from it. Nothing is deleted: the chat shows a line where
            it happened, with Undo, which goes back to the full chat. A
            compaction that comes out incomplete is thrown away and the chat
            stays as it was. Each chat's panel has "Never auto-compact this
            chat".
          {/snippet}
        </SettingRow>
        <!-- Item 1063b: the away server keeps chats warm while this Mac is closed; off by default. -->
        <SettingRow fold="subscription/cache-flywarm" shown={subShown("cache-flywarm")}>
          {#snippet label()}
            <label class="dream-auto cli-auto">
              <input
                type="checkbox"
                aria-label={FLY_WARM_LABEL}
                data-fly-warm
                checked={flyWarm.status?.on ?? false}
                disabled={flyWarm.status === null}
                onchange={(e) => void flipFlyWarm(e.currentTarget.checked)}
              />
              <span>{FLY_WARM_LABEL}<small class="note small auto-compact-sub fly-warm-sub">{flyWarmSubline(flyWarm.status)}</small></span>
            </label>
          {/snippet}
          {#snippet help()}
            Off (the default). On: after each reply this Mac sends the away
            server what a keep-warm ping needs, and while the Mac is closed
            the server sends the pings instead, on the same schedule; when
            the Mac is back it takes over and the server's pings show in the
            chat's figures. Chats with claude.ai connectors, incognito and
            Codex chats stay on this Mac. Turning it off lets the server's
            chats go.
          {/snippet}
        </SettingRow>
        <!-- Item 878: when pinging stops — the rule, his sleep, the scoreboard. -->
        <SettingRow fold="subscription/cache-holdrule" shown={subShown("cache-holdrule")} stack>
          {#snippet label()}<span>When pinging stops</span>{/snippet}
          {#snippet control()}
            {#if hold === null}
              <p class="note small">Reading…</p>
            {:else}
              <div class="hold-rule" aria-label="Keep-warm hold rule">
                <p class="hold-line"><b>{ruleWords(hold)}</b></p>
                <p class="note small">
                  Your sleep:
                  <select aria-label="Sleep starts" value={hold.sleep.start} onchange={(e) => void changeSleep(Number(e.currentTarget.value), hold.sleep.end)}>
                    {#each HOURS as h (h)}<option value={h}>{hourWords(h)}</option>{/each}
                  </select>
                  to
                  <select aria-label="Sleep ends" value={hold.sleep.end} onchange={(e) => void changeSleep(hold.sleep.start, Number(e.currentTarget.value))}>
                    {#each HOURS as h (h)}<option value={h}>{hourWords(h)}</option>{/each}
                  </select>
                  — {sleepSource(hold)}{#if hold.sleep_manual}
                    <button class="ns-btn ghost small" onclick={() => void changeSleep(null, null)}>Use the learned one</button>{/if}
                </p>
                {#if boardWords(hold)}
                  <p class="note small">{boardWords(hold)}
                    <button class="ns-btn ghost small" disabled={hold.scoring} onclick={() => void rescoreHold()}>{hold.scoring ? "Scoring…" : "Re-score now"}</button>
                  </p>
                {:else}
                  <p class="note small">Not scored yet — the first score runs a few minutes after the app starts.
                    <button class="ns-btn ghost small" disabled={hold.scoring} onclick={() => void rescoreHold()}>{hold.scoring ? "Scoring…" : "Score now"}</button>
                  </p>
                {/if}
                {#if holdOvertake}
                  <p class="hold-overtake">{overtakeWords(holdOvertake, nameIn(hold))}
                    <button class="ns-btn small" onclick={() => void switchHoldRule(holdOvertake.challenger)}>Switch to it</button>
                  </p>
                {/if}
                {#if hold.board}
                  <label class="note small">Rule:
                    <select aria-label="Keep-warm hold rule" value={hold.active} onchange={(e) => void switchHoldRule(e.currentTarget.value)}>
                      {#each hold.board.table.filter((l) => l.selectable) as l (l.id)}
                        <option value={l.id}>{l.name} — ${l.window.half.toFixed(2)}</option>
                      {/each}
                    </select>
                  </label>
                {/if}
              </div>
            {/if}
          {/snippet}
          {#snippet help()}
            Each rule replayed on your own last weeks of chats (each week
            judged only from the weeks before it): what its pings cost
            against the rebuilds they saved, in list dollars. It never
            switches by itself — when another rule overtakes this one for
            two weeks running, you get a notice and a Switch button here. A
            chat you hold for 12 or 24 h, or keep warm until you're back,
            runs through your sleep.
          {/snippet}
        </SettingRow>
      </SettingsGroup>
      <!-- Item 766 part 2: "Always for this command" from a secret card —
           which Bitwarden item answers which secret for which command, each
           removable; and the session he pasted, forgettable now. -->
      <SettingsGroup fold="subscription/bitwarden" title={subTitle("bitwarden")} summary={subSummaries.bitwarden} filtering={subFiltering} matches={subMatches("bitwarden")}>
        <SettingRow fold="subscription/bitwarden-always" shown={subShown("bitwarden-always")} stack>
          <!-- Item 917: a heading that says what the list is (his "Always
               allowed" read like a switch), and an empty state that says how
               a rule gets here. -->
          {#snippet label()}<span>Secrets given without asking</span>{/snippet}
          {#snippet control()}
            {#if bwRules === null}
              <p class="note small">Reading…</p>
            {:else if bwRules.length === 0}
              <p class="note small bw-empty">
                None yet. Each rule here gives one Bitwarden secret to one command without showing its card. When a
                chat asks for a secret, the card's <b>Always for this command</b> adds the rule.
              </p>
            {:else}
              <ul class="bw-rules" aria-label="Bitwarden always rules">
                {#each bwRules as r (r.id)}
                  <li>
                    <span><b class="sub-mono">{r.name}</b> from {r.item_name} · {r.field.startsWith("field:") ? r.field.slice(6) : r.field}, for <code>{r.prefix}</code></span>
                    <button class="ns-btn ghost small" aria-label={`Remove ${r.name} for ${r.prefix}`} onclick={() => void removeBwRule(r.id)}>Remove</button>
                  </li>
                {/each}
              </ul>
            {/if}
            {#if bwDropped.length}
              <ul class="bw-rules bw-dropped" aria-label="Bitwarden rules removed">
                {#each bwDropped as d, i (i)}
                  <li>
                    <span>Removed: <b class="sub-mono">{d.name}</b> from {d.item_name}, for <code>{d.prefix}</code>: {d.why.replace(/^Not for `[^`]*`( alone)?: /, "")}</span>
                  </li>
                {/each}
              </ul>
              <button class="ns-btn ghost small" onclick={() => void clearBwDropped()}>OK</button>
            {/if}
          {/snippet}
          {#snippet help()}
            A chat that asks for one of these secrets and names a command that
            starts with these words gets the value from that Bitwarden item
            without a card, while Bitwarden is unlocked in Nightloom — and the
            value is there only while a command starting with those words
            runs. Any other command, or a locked vault, asks on the card again.
            A shell, env, sudo or an interpreter alone cannot be allowed: they
            run any command.
          {/snippet}
        </SettingRow>
        <!-- Item 826: Touch ID unlock, and the pre-arm card for a run. -->
        <SettingRow fold="subscription/bitwarden-touch" shown={subShown("bitwarden-touch")} stack>
          {#snippet label()}<span>Unlocking with Touch ID</span>{/snippet}
          {#snippet control()}
            <BitwardenTouch status={bwTouch} onchange={loadBwTouch} />
          {/snippet}
          {#snippet help()}
            One press and Touch ID (or your login password) open Bitwarden for
            Nightloom, with no Terminal and no paste. It stays open until
            Nightloom quits, the Mac sleeps or the screen locks. The master
            password is typed once here or on a secret card, and kept only
            once Bitwarden accepts it.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/bitwarden-prearm" shown={subShown("bitwarden-prearm")} stack>
          {#snippet label()}<span>Secrets for an away run</span>{/snippet}
          {#snippet control()}
            <BitwardenPreArm rules={bwRules} status={bwTouch} onchange={loadBwTouch} />
          {/snippet}
          {#snippet help()}
            Before an overnight or away run: tick the secrets it may need and
            an end time. One Touch ID fetches only those, holds them for chats
            and jobs until that time — a screen lock does not end it — and the
            vault locks again at once. Each still goes only to its rule's
            command.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/bitwarden-session" shown={subShown("bitwarden-session")}>
          {#snippet label()}<span>Bitwarden is {bwSession ? "unlocked" : "locked"} for Nightloom</span>{/snippet}
          {#snippet control()}
            <button class="ns-btn ghost small" disabled={!bwSession} onclick={() => void forgetBwSession()}>Lock now</button>
          {/snippet}
          {#snippet help()}
            {bwSession ? "" : "Locked: every secret a chat asks for shows its card first. "}The open session is
            kept in Nightloom's memory only — never on disk.
            One opened by Touch ID lasts until quit, sleep or screen lock; a key
            you pasted from bw unlock --raw is forgotten after 30 idle minutes
            or when Nightloom quits.
          {/snippet}
        </SettingRow>
      </SettingsGroup>
      <!-- Item 1246: the numbers that used to need a build. Every value is read where it is used,
           at the moment it is used, so a change here takes effect with no build and no restart. -->
      {#snippet tuneFoot(field: TuningField)}
        {#if tuning.defaults && tuning.values}
          <span class="tune-def">{tuningDefault(field, tuning.defaults)}</span>
          <button
            class="ns-btn ghost small"
            aria-label={`Reset ${field.replaceAll("_", " ")} to its default`}
            disabled={!tuningChanged(field, tuning.values, tuning.defaults)}
            onclick={() => void resetTuningField(field)}>Reset</button
          >
        {/if}
      {/snippet}
      {#snippet tuneErr(field: TuningField)}
        {#if tuning.errors[field]}<p class="note small tune-err" role="alert">{tuning.errors[field]}</p>{/if}
      {/snippet}
      <SettingsGroup fold="subscription/tuning" title={subTitle("tuning")} summary={subSummaries.tuning} filtering={subFiltering} matches={subMatches("tuning")}>
        {#if tuning.fileError}
          <p class="note small tune-err" role="alert">
            {tuning.fileError}
            <button class="ns-btn ghost small" onclick={() => void resetAllTuning()}>Reset all</button>
          </p>
        {/if}
        <SettingRow fold="subscription/tuning-opus" shown={subShown("tuning-opus")}>
          {#snippet label()}<span>Auto-compact Opus chats over</span>{/snippet}
          {#snippet control()}
            <label class="sub-num">
              <input
                type="number"
                min="1"
                max="1000"
                step="5"
                value={tuning.values ? tuningShown("opus_floor", tuning.values) : ""}
                disabled={!tuning.values}
                aria-label="Auto-compact floor for Opus and unknown models, thousands of tokens"
                onchange={(e) => void saveTuning("opus_floor", e.currentTarget, e.currentTarget.value)}
              />
              <span>k tokens</span>
              {@render tuneFoot("opus_floor")}
            </label>
          {/snippet}
          {@render tuneErr("opus_floor")}
          {#snippet help()}
            A Claude Code chat on Opus (or a model with no floor of its own) is compacted
            just before its cache goes cold only when its last reply left more context than
            this. Read at the clock's next look, and sent to the away server with the chat's
            next reply.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/tuning-fable" shown={subShown("tuning-fable")}>
          {#snippet label()}<span>Auto-compact Fable chats over</span>{/snippet}
          {#snippet control()}
            <label class="sub-num">
              <input
                type="number"
                min="1"
                max="1000"
                step="5"
                value={tuning.values ? tuningShown("fable_floor", tuning.values) : ""}
                disabled={!tuning.values}
                aria-label="Auto-compact floor for Fable, thousands of tokens"
                onchange={(e) => void saveTuning("fable_floor", e.currentTarget, e.currentTarget.value)}
              />
              <span>k tokens</span>
              {@render tuneFoot("fable_floor")}
            </label>
          {/snippet}
          {@render tuneErr("fable_floor")}
          {#snippet help()}
            Lower than Opus's because a Fable cold resume costs about twice as much.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/tuning-sonnet" shown={subShown("tuning-sonnet")}>
          {#snippet label()}
            <label class="dream-auto cli-auto">
              <input
                type="checkbox"
                aria-label="Never auto-compact Sonnet chats"
                checked={tuning.values?.sonnet_never ?? true}
                disabled={!tuning.values}
                onchange={(e) => void saveTuning("sonnet_never", e.currentTarget, String(e.currentTarget.checked))}
              />
              <span>Never auto-compact Sonnet chats</span>
            </label>
          {/snippet}
          {#snippet control()}<span class="sub-num">{@render tuneFoot("sonnet_never")}</span>{/snippet}
          {@render tuneErr("sonnet_never")}
          {#snippet help()}
            On (the default): a Sonnet chat is never compacted automatically — its expected
            saving was about $0 at every size. Off: Sonnet chats use the Opus floor.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/tuning-cap" shown={subShown("tuning-cap")}>
          {#snippet label()}<span>OpenRouter helper cap</span>{/snippet}
          {#snippet control()}
            <label class="sub-num">
              <span>$</span>
              <input
                type="number"
                min="0.10"
                max="25"
                step="0.10"
                value={tuning.values ? tuningShown("openrouter_cap_usd", tuning.values) : ""}
                disabled={!tuning.values}
                aria-label="OpenRouter helper cap, dollars of Claude Code's estimate"
                onchange={(e) => void saveTuning("openrouter_cap_usd", e.currentTarget, e.currentTarget.value)}
              />
              {@render tuneFoot("openrouter_cap_usd")}
            </label>
          {/snippet}
          {@render tuneErr("openrouter_cap_usd")}
          {#snippet help()}
            One OpenRouter helper stops at this many dollars of Claude Code's own estimate,
            which runs about 5× OpenRouter's real bill ({tuning.values ? usdWords(tuning.values.openrouter_cap_usd) : "the cap"} is about {tuning.values ? usdWords(tuning.values.openrouter_cap_usd / 5) : "a fifth of it"} of credits). Most you can set: $25.
            Read at each helper's start.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/tuning-turns" shown={subShown("tuning-turns")}>
          {#snippet label()}<span>OpenRouter helper turn limit</span>{/snippet}
          {#snippet control()}
            <label class="sub-num">
              <input
                type="number"
                min="1"
                max="200"
                step="1"
                value={tuning.values ? tuningShown("openrouter_max_turns", tuning.values) : ""}
                disabled={!tuning.values}
                aria-label="OpenRouter helper turn limit"
                onchange={(e) => void saveTuning("openrouter_max_turns", e.currentTarget, e.currentTarget.value)}
              />
              <span>turns</span>
              {@render tuneFoot("openrouter_max_turns")}
            </label>
          {/snippet}
          {@render tuneErr("openrouter_max_turns")}
          {#snippet help()}
            1 to 200. The longest measured helper run took 19 turns.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/tuning-model" shown={subShown("tuning-model")}>
          {#snippet label()}<span>OpenRouter helper model</span>{/snippet}
          {#snippet control()}
            <label class="sub-num tune-model">
              <input
                type="text"
                spellcheck="false"
                autocomplete="off"
                value={tuning.values ? tuningShown("openrouter_model", tuning.values) : ""}
                disabled={!tuning.values}
                aria-label="OpenRouter helper model id"
                onchange={(e) => void saveTuning("openrouter_model", e.currentTarget, e.currentTarget.value)}
              />
              {@render tuneFoot("openrouter_model")}
            </label>
          {/snippet}
          {@render tuneErr("openrouter_model")}
          {#snippet help()}
            The OpenRouter id the helper runs on (vendor/model, as OpenRouter lists it).
            Read at each helper's start; the chat's helper list does not name it, so a change
            never rewrites a running chat's cache.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/tuning-batch-cap" shown={subShown("tuning-batch-cap")}>
          {#snippet label()}<span>Batch cap per output file</span>{/snippet}
          {#snippet control()}
            <label class="sub-num">
              <span>$</span>
              <input
                type="number"
                min="0.10"
                max="100"
                step="0.50"
                value={tuning.values ? tuningShown("batch_cap_usd", tuning.values) : ""}
                disabled={!tuning.values}
                aria-label="Batch cap per output file, dollars"
                onchange={(e) => void saveTuning("batch_cap_usd", e.currentTarget, e.currentTarget.value)}
              />
              {@render tuneFoot("batch_cap_usd")}
            </label>
          {/snippet}
          {@render tuneErr("batch_cap_usd")}
          {#snippet help()}
            The most one batch_llm run's output file may spend on OpenRouter, earlier runs included.
            A chat or command asking for a higher ceiling is refused. Most you can set: $100.
          {/snippet}
        </SettingRow>
        <SettingRow fold="subscription/tuning-prices" shown={subShown("tuning-prices")}>
          {#snippet label()}<span>OpenRouter prices</span>{/snippet}
          {#snippet control()}
            <span class="sub-num">
              <span class="sub-val">{pricesWords(tuning.prices, Date.now())}</span>
              <button class="ns-btn ghost small" disabled={tuning.refreshing} onclick={() => void refreshPrices()}
                >{tuning.refreshing ? "Fetching…" : "Fetch now"}</button
              >
            </span>
          {/snippet}
          {#if tuning.prices?.error}<p class="note small tune-err" role="alert">{tuning.prices.error}</p>{/if}
          {#snippet help()}
            Costs of OpenRouter models come from OpenRouter's own models list, fetched at most
            once a day and kept on disk; with no network, the prices built into this version
            are used.
          {/snippet}
        </SettingRow>
      </SettingsGroup>
    </div>
  {:else if selected === USAGE_PANE || selected === COST_PANE}
    <!-- Usage & Cost (nightshift backlog 206, 2026-09-25): two tabs under
         one nav category, each its own page — his correction of 153's one
         merged page. Usage: the plan's two windows, the surfaces and the
         weekly caps. Cost: the spend table, the provider credits, the
         ledger. Refresh now sits on both and re-reads all of it (153's
         second half; the 116 banner opens Usage); each card says when it
         was read. -->
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">{selected === USAGE_PANE ? "Usage" : "Cost"}</h2>
        <span class="slug"
          >{#if selected === USAGE_PANE}{plan && plan.five_hour != null ? `5h ${plan.five_hour}% · week ${plan.seven_day ?? "?"}%` : "no plan sample"}{:else}{usage?.available && usage.week ? `${usd(usage.week.usd)} in 7 days` : "no ledger yet"}{/if}</span
        >
        <span class="spacer"></span>
        <button
          class="ns-btn small"
          disabled={usageRefreshing}
          use:tip={"Run the collector now (python3 ~/.claude/usage-ledger.py update), reread the ledger, the plan's two windows and the provider credits"}
          onclick={() => void refreshUsageNow()}
        >{usageRefreshing ? "Refreshing…" : "Refresh now"}</button>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      {#if usageRefreshNote}
        <p class="note small">{usageRefreshNote}</p>
      {/if}
      {#if selected === USAGE_PANE}
      <p class="note">
        How much of the plan is used and where the week went. The plan's two
        windows are the top bar's own reading — server-computed,
        account-wide, every surface. The surfaces and the caps are from the
        usage ledger under <code>~/.claude</code>. What it would have cost is
        the Cost tab.
      </p>

      {#if classic()}
      <section class="card">
        <div class="ch"><span class="t">Plan</span><span class="dim small">account-wide · every surface · {readStamp(planReadAt)}</span></div>
        {#if plan && plan.five_hour != null}
          <div class="usage-rows">
            <div class="usage-row">
              <span class="usage-row-label">5-hour window</span>
              <span class="usage-bar"><span class="usage-bar-fill cap" style:width="{Math.max(0, Math.min(100, plan.five_hour))}%"></span></span>
              <b class="usage-row-value">{pct(plan.five_hour)} used</b>
            </div>
            <div class="usage-row">
              <span class="usage-row-label">7-day window</span>
              <span class="usage-bar"><span class="usage-bar-fill cap" style:width="{Math.max(0, Math.min(100, plan.seven_day ?? 0))}%"></span></span>
              <b class="usage-row-value">{pct(plan.seven_day)} used</b>
            </div>
          </div>
          <div class="key-status">
            5-hour {resetsAt(plan.five_hour_resets_at)} · 7-day {resetsAt(plan.seven_day_resets_at)}.
            <br />
            From {planWhere}, {planAge}{plan.stale ? " — stale: past 20 minutes, may be behind" : ""}. Refreshed at each turn end.
          </div>
        {:else}
          <div class="key-status">
            No plan sample yet — the Claude app's usage page, the CLI's <code>/usage</code>, or a Claude Code turn's rate-limit event fills this.
          </div>
        {/if}
      </section>

      {#if !usage}
        <p class="note small">Reading the ledger…</p>
      {:else if !usage.available}
        <section class="card">
          <div class="ch"><span class="t">No ledger yet</span></div>
          <div class="key-status">{usage.reason}</div>
          <p class="note small">
            The collector is <code>{usage.collector}</code>, run every six hours by
            a LaunchAgent; nothing in Nightloom writes these files. Run
            <code>python3 {usage.collector} update --all</code> once and this
            tab fills.
          </p>
        </section>
      {:else}
        <section class="card">
          <div class="ch"><span class="t">Surfaces</span><span class="dim small">share of the weekly limit, last 7 days</span></div>
          {#if usage.surfaces}
            {@const s = usage.surfaces}
            <!-- One row per fact, with a bar: the one-line version read as
                 "stuffed" (his word, 2026-09-14). -->
            <div class="usage-rows">
              {#each [
                { label: "Claude Code", value: s.claude_code_pct },
                { label: "Chat", value: s.chat_pct },
                { label: "Cowork", value: s.cowork_pct },
                { label: "Other", value: s.other_pct },
              ] as { label, value } (label)}
                <div class="usage-row">
                  <span class="usage-row-label">{label}</span>
                  <span class="usage-bar"><span class="usage-bar-fill" style:width="{Math.max(0, Math.min(100, value ?? 0))}%"></span></span>
                  <b class="usage-row-value">{pct(value)}</b>
                </div>
              {/each}
            </div>
            <div class="usage-rows caps">
              <div class="usage-row">
                <span class="usage-row-label">Weekly cap, all models</span>
                <span class="usage-bar"><span class="usage-bar-fill cap" style:width="{Math.max(0, Math.min(100, s.weekly_all_pct ?? 0))}%"></span></span>
                <b class="usage-row-value">{pct(s.weekly_all_pct)} used</b>
              </div>
              {#if s.weekly_scoped_model}
                <div class="usage-row">
                  <span class="usage-row-label">Weekly cap, {s.weekly_scoped_model} alone</span>
                  <span class="usage-bar"><span class="usage-bar-fill cap" style:width="{Math.max(0, Math.min(100, s.weekly_scoped_pct ?? 0))}%"></span></span>
                  <b class="usage-row-value">{pct(s.weekly_scoped_pct)} used</b>
                </div>
              {/if}
            </div>
            <div class="key-status">
              Window from {s.window_started_at.replace("T", " ")} UTC · snapshot {s.as_of.replace("T", " ")} UTC.
            </div>
            <p class="note small">
              From the desktop app's own usage response, read from its cache on
              disk. Percents are of weekly rate-limit utilization — cost-weighted,
              rounded to whole numbers, and not dollars.
            </p>
          {:else}
            <div class="key-status">No surfaces snapshot yet — the collector records one when the desktop app has fetched its usage page.</div>
          {/if}
        </section>
      {/if}
      {:else}
        <!-- Filament IV (item 571; f4-settings-usage.png): the plan's two
             windows as dials beside their rows, the weekly cap of one model,
             then the week by where it went. The same readings as Classic's
             Plan and Surfaces cards; the ledger holds no per-day series, so
             the week is one bar, not seven (blocker 1778). -->
        {@const dials = planDials(plan)}
        {@const sf = usage?.available ? usage.surfaces : null}
        <section class="u4" aria-label="Plan">
          {#if dials.length}
            <div class="u4-dials">
              {#each dials as d (d.key)}
                <ContextDial size={128} stroke={6} pad={16} minor={40} major={4} share={d.share} value={d.value} unit={d.unit} label="{d.label}: {d.value} used" />
              {/each}
            </div>
          {/if}
          <div class="u4-rows">
            {#if plan && plan.five_hour != null}
              <div class="u4-row">
                <span class="u4-l">5-hour window<small>{resetsWhen(plan.five_hour_resets_at) ?? "Reset time unknown"}</small></span>
                <b>{pct(plan.five_hour)}</b>
              </div>
              <div class="u4-row">
                <span class="u4-l">This week<small>{resetsWhen(plan.seven_day_resets_at) ?? "Reset time unknown"}{#if paceLine(plan.seven_day, weekGone(plan.seven_day_resets_at))}{" · " + paceLine(plan.seven_day, weekGone(plan.seven_day_resets_at))}{/if}</small></span>
                <b>{pct(plan.seven_day)}</b>
              </div>
            {:else}
              <div class="u4-row">
                <span class="u4-l">No plan sample yet<small>The Claude app's usage page, the CLI's <code>/usage</code>, or a Claude Code turn's rate-limit event fills this.</small></span>
              </div>
            {/if}
            {#if sf?.weekly_scoped_model}
              <div class="u4-row">
                <span class="u4-l">{sf.weekly_scoped_model} cap<small>Its own weekly limit</small></span>
                <b>{pct(sf.weekly_scoped_pct)}</b>
              </div>
            {/if}
          </div>
        </section>
        {#if plan && plan.five_hour != null}
          <p class="note small">From {planWhere}, {planAge}{plan.stale ? " — stale: past 20 minutes, may be behind" : ""}; refreshed at each turn end. Account-wide, every surface · {readStamp(planReadAt)}.</p>
        {/if}
        {#if !usage}
          <p class="note small">Reading the ledger…</p>
        {:else if !usage.available}
          <section class="card">
            <div class="ch"><span class="t">No ledger yet</span></div>
            <div class="key-status">{usage.reason}</div>
            <p class="note small">
              The collector is <code>{usage.collector}</code>, run every six hours by
              a LaunchAgent; nothing in Nightloom writes these files. Run
              <code>python3 {usage.collector} update --all</code> once and this
              tab fills.
            </p>
          </section>
        {:else}
          <section class="card">
            <div class="ch"><span class="t">The last 7 days, by where it was spent</span></div>
            {#if sf}
              {@const parts = surfaceShares(sf)}
              <div class="u4-week" role="img" aria-label="Share of the weekly limit by surface: {parts.map((p) => `${p.label} ${p.pct}%`).join(', ')}">
                {#each parts as p (p.key)}
                  <span class="u4-seg {p.key}" style:width="{Math.min(100, p.pct)}%"></span>
                {/each}
              </div>
              <div class="u4-scale" aria-hidden="true"><span>0</span><span>25%</span><span>50%</span><span>75%</span><span>100%</span></div>
              <div class="u4-legend">
                {#each parts as p (p.key)}
                  <span><i class="u4-seg {p.key}"></i>{p.label} {p.pct}%</span>
                {/each}
                <span class="u4-all">All models {pct(sf.weekly_all_pct)} of the weekly cap</span>
              </div>
              <p class="note small">
                Shares of the weekly rate limit — cost-weighted, rounded to whole
                numbers, not dollars — from the desktop app's own usage response.
                Window from {sf.window_started_at.replace("T", " ")} UTC · snapshot {sf.as_of.replace("T", " ")} UTC.
              </p>
            {:else}
              <div class="key-status">No surfaces snapshot yet — the collector records one when the desktop app has fetched its usage page.</div>
            {/if}
          </section>
        {/if}
      {/if}
      <!-- Item 823: the image tool that is not built yet, counted (both looks). -->
      <ImageToolCalls />
      {:else}
      <p class="note">
        What Claude Code would have cost, and what each provider key has
        left. The spend is from the usage ledger under <code>~/.claude</code>;
        the credits are each provider's own API. How much of the plan is used
        is the Usage tab.
      </p>
      {#if !usage}
        <p class="note small">Reading the ledger…</p>
      {:else if !usage.available}
        <section class="card">
          <div class="ch"><span class="t">No ledger yet</span></div>
          <div class="key-status">{usage.reason}</div>
          <p class="note small">
            The collector is <code>{usage.collector}</code>, run every six hours by
            a LaunchAgent; nothing in Nightloom writes these files. Run
            <code>python3 {usage.collector} update --all</code> once and this
            tab fills.
          </p>
        </section>
      {:else}
        <section class="card">
          <div class="ch"><span class="t">Spend</span><span class="dim small">dedup basis · API-equivalent · {readStamp(ledgerReadAt)}</span></div>
          <p class="note small">
            What Claude Code has cost. These are the API's own usage fields —
            tokens in, out, cache written and cache read, one count per API
            message — priced by <code>usage-rates.json</code>. Turns run on a
            subscription are shown as what they <em>would</em> have cost on the
            API, not as a bill; a rate change in that file restates every figure
            here. Days are UTC, as on Anthropic's dashboard.
          </p>
          <div class="usage-table">
            <table>
              <thead>
                <tr>
                  <th class="l">model</th>
                  <th>today<br /><span class="sub">{usage.today?.to}</span></th>
                  <th>7 days<br /><span class="sub">{usage.week?.from} →</span></th>
                  <th>30 days<br /><span class="sub">{usage.month?.from} →</span></th>
                </tr>
              </thead>
              <tbody>
                {#each usageModels as m (m)}
                  <tr>
                    <td class="l"><code>{m}</code></td>
                    <td>{usdOf(usage.today, m)}</td>
                    <td>{usdOf(usage.week, m)}</td>
                    <td>{usdOf(usage.month, m)}</td>
                  </tr>
                {/each}
                <tr class="total">
                  <td class="l">total</td>
                  <td>{usd(usage.today?.usd ?? 0)}</td>
                  <td>{usd(usage.week?.usd ?? 0)}</td>
                  <td>{usd(usage.month?.usd ?? 0)}</td>
                </tr>
              </tbody>
            </table>
          </div>
          {#if usage.unpriced_models.length}
            <p class="note small">
              Counted but not priced — the rates table has no row for
              {#each usage.unpriced_models as m, i (m)}{i ? ", " : ""}<code>{m}</code>{/each}.
              Their turns are in the request counts and in none of the dollars.
            </p>
          {/if}
          <p class="note small">
            A model's <em>main</em> and <em>subagent</em> scopes are added
            together here; a fast-mode request is its own row, suffixed
            <code>#fast</code>, at its own price.
          </p>
        </section>

      {/if}
      <!-- Provider credits (nightshift backlog 149, blocker 244): what
           each key has left, where the provider's API says. -->
      <section class="card">
        <div class="ch"><span class="t">Provider credits</span><span class="dim small">{readStamp(creditsReadAt)}</span><span class="spacer"></span><button class="ns-btn ghost small" disabled={creditsBusy} onclick={() => void refreshCredits()}>{creditsBusy ? "Asking…" : "Refresh"}</button></div>
        {#if credits === null}
          <p class="note small">Asking the providers…</p>
        {:else}
          <div class="usage-table">
            <table>
              <thead><tr><th class="l">provider</th><th class="l">status</th><th>remaining</th><th>used</th><th class="l">note</th></tr></thead>
              <tbody>
                {#each credits as c (c.kind)}
                  <tr>
                    <td class="l"><code>{c.kind}</code></td>
                    <td class="l">{c.status}</td>
                    <td>{c.remaining_usd != null ? usd(c.remaining_usd) : "–"}</td>
                    <td>{c.used_usd != null ? usd(c.used_usd) : "–"}</td>
                    <td class="l">{c.detail ?? ""}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
          <p class="note small">
            OpenRouter's API reports credits bought and used; Anthropic's,
            OpenAI's, Gemini's and Groq's show a balance only in their consoles.
            The subscription engine has no balance — its windows are the Usage tab's Plan card.
          </p>
        {/if}
      </section>
      {#if usage?.available}
        <section class="card">
          <div class="ch"><span class="t">Ledger</span><span class="dim small">{readStamp(ledgerReadAt)}</span></div>
          <div class="key-status">
            <code class="path">{usage.dir}</code>
            <br />
            {usage.first_date} → {usage.last_date}{usage.updated_at
              ? `, last updated ${relativeTime(usage.updated_at)} (${exactTime(usage.updated_at)})`
              : ""}.
          </div>
          <p class="note small">
            The collector is <code>{usage.collector}</code>, run every six hours by
            a LaunchAgent (<code>com.swaraagsistla.claude-usage-ledger</code>).
            Nightloom reads its three files and writes none of them; the
            same numbers, to the cent, are <code>claude_usage</code> in a shell.
          </p>
        </section>
      {/if}
      {/if}
    </div>
  {:else if selected === "council"}
    <!-- The council's pane (nightshift backlog 149): the default roster
         and mode, and the table of recent council turns. -->
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Council</h2>
        <span class="slug">several models answer one message; this chat's model chairs</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <p class="note">
        The <em>Council</em> button beside Send (Claude Code engine) sends one
        message to several <em>seats</em> — member processes, each on its own
        model, each with its own searches, none seeing another — and then the
        chat's own model <em>chairs</em>: it reads the answers with the names
        hidden and the order shuffled and writes the reply in four sections
        (agreed · disputed, with each side's evidence · found by one member
        only · its answer, attributed). The seats' answers fold under the
        reply with the map. Every seat here runs on your subscription — usage,
        not dollars; the figures below are the CLI's API-equivalent estimate.
      </p>

      <section class="card">
        <div class="ch"><span class="t">Default roster</span><span class="dim small">what the popover starts from; a chat remembers its own</span></div>
        <div class="council-seats">
          {#each council.seats as seat, i (i)}
            <div class="council-seat-row">
              <span class="dim small">seat {i + 1}</span>
              <select value={seat.model} aria-label="default seat {i + 1} model" onchange={(e) => councilSetModel(i, e.currentTarget.value)}>
                {#each councilModels as m (m)}
                  <option value={m}>{m}</option>
                {/each}
              </select>
              <span class="dim small">subscription</span>
              <button
                class="ns-btn ghost small"
                disabled={council.seats.length <= COUNCIL_MIN_SEATS}
                use:tip={council.seats.length <= COUNCIL_MIN_SEATS ? `A council needs ${COUNCIL_MIN_SEATS} seats` : "Remove"}
                onclick={() => councilRemove(i)}>×</button
              >
            </div>
          {/each}
          <div class="council-seat-row">
            <button class="ns-btn ghost small" disabled={council.seats.length >= COUNCIL_MAX_SEATS} onclick={councilAdd}>+ seat</button>
          </div>
        </div>
        <p class="note small">
          The design's default is Opus + Fable + Opus: two copies of one model
          each take a different angle before searching. A seat on the chat's
          own model forks the chat's session and reads its cache; a seat on
          another model starts cold with the same history. Seats on an API
          key (an outside model such as GPT-6) are designed, not built.
        </p>
      </section>

      <section class="card">
        <div class="ch"><span class="t">Mode</span></div>
        <div class="council-seat-row" role="radiogroup" aria-label="Default mode">
          <button class="ns-chip" class:on={council.mode === "answer"} role="radio" aria-checked={council.mode === "answer"} onclick={() => councilSetMode("answer")}>answer</button>
          <button class="ns-chip" class:on={council.mode === "disproof"} role="radio" aria-checked={council.mode === "disproof"} onclick={() => councilSetMode("disproof")}>disproof</button>
        </div>
        <p class="note small">
          <em>answer</em>: a research dump; each seat answers its questions with
          sources. <em>disproof</em>: an idea; each seat searches for what already
          exists and what contradicts it and returns a hits table with a
          where-I-looked list — no seat and no chair scores novelty or says
          "new"; that judgement stays yours. When every seat cites at least
          half of the same sources, the next council turn on that chat assigns
          each seat an area from the chair's <em>Gaps</em> section.
        </p>
      </section>

      <section class="card">
        <div class="ch"><span class="t">Recent council turns</span><span class="spacer"></span><button class="ns-btn ghost small" onclick={() => void refreshCouncilTurns()}>Refresh</button></div>
        {#if councilTurnsError}
          <div class="error">{councilTurnsError}</div>
        {:else if councilTurns === null}
          <p class="note small">Reading the chats…</p>
        {:else if councilTurns.length === 0}
          <p class="note small">None yet in this project's chats.</p>
        {:else}
          <div class="usage-table">
            <table>
              <thead>
                <tr><th class="l">chat</th><th class="l">when</th><th class="l">seats</th><th>tokens</th><th>est. $</th><th>overlap</th></tr>
              </thead>
              <tbody>
                {#each councilTurns as t (t.session + t.at)}
                  <tr>
                    <td class="l">{t.title || t.session.slice(0, 8)}</td>
                    <td class="l">{relativeTime(t.at)}</td>
                    <td class="l">{t.seats.join(" + ")} · {t.mode}</td>
                    <td>{t.tokens.toLocaleString()}</td>
                    <td>{t.cost_usd != null ? t.cost_usd.toFixed(2) : "–"}</td>
                    <td>{Math.round(t.shared_by_all * 100)}%{t.fired ? " ↑" : ""}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
          <p class="note small">Tokens are the seats' sum (the chair's are the chat's own turn); ↑ marks a turn whose overlap set areas for the next.</p>
        {/if}
      </section>
    </div>
  {:else if selected === "home"}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Home</h2>
        <span class="slug">the pinned chat that writes your morning scan</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      {#if !home.info && !homeProject()}
        <p class="note">Home is not set up on this Mac yet.{home.problem ? ` (${home.problem})` : ""}</p>
      {:else}
        <p class="note">
          Home is pinned first in the sidebar. Each day it starts a fresh chat from this brief and its folder,
          writes the morning scan, and lists what finished since you last looked in Needs you.
        </p>
        <section class="card">
          <div class="ch">
            <span class="t">Brief</span>
            {#if home.briefDraft !== null}<span class="sub-tag">not saved</span>{/if}
          </div>
          <p class="note small">What Home should always know — what you want each morning, what to leave out. Your draft is kept until you save or discard it.</p>
          <textarea
            class="home-brief"
            rows="10"
            spellcheck="true"
            aria-label="Home's brief"
            placeholder="What should Home always keep in mind?"
            value={home.briefDraft ?? home.info?.brief ?? ""}
            oninput={(e) => {
              const v = (e.currentTarget as HTMLTextAreaElement).value;
              setBriefDraft(v === (home.info?.brief ?? "") ? null : v);
              briefDiscardArmed = false;
            }}
          ></textarea>
          <div class="kf">
            <button class="ns-btn accent" disabled={home.briefDraft === null || home.saving} onclick={() => void saveBrief()}
              >{home.saving ? "Saving…" : "Save"}</button
            >
            {#if home.briefDraft !== null}
              <button
                class="ns-btn ghost"
                onclick={() => {
                  if (!briefDiscardArmed) {
                    briefDiscardArmed = true;
                    return;
                  }
                  briefDiscardArmed = false;
                  setBriefDraft(null);
                }}
                onmouseleave={() => (briefDiscardArmed = false)}>{briefDiscardArmed ? "Discard your changes? Click again" : "Discard changes"}</button
              >
            {/if}
          </div>
        </section>
        <!-- Item 804: what Home can reach, account by account, and what it cannot and why. -->
        <section class="card" data-testid="home-reach">
          <div class="ch">
            <span class="t">What Home can reach</span>
            <span class="spacer"></span>
            <span class="reach-when">{home.checking ? "Checking…" : home.reach?.checked_at ? `Checked ${clock12(home.reach.checked_at)}` : ""}</span>
            <button class="ns-btn ghost" disabled={home.checking} onclick={() => void checkReach()}>{home.checking ? "Checking…" : "Check again"}</button>
          </div>
          <p class="note small">
            Your connectors, one row per account. Home reads them; a label, draft or calendar event it proposes changes only when you tap Allow on that one change, and it cannot send or delete anything through them.
            {reachSummary(home.reach)}
          </p>
          {#if home.reach?.error}
            <p class="note small reach-bad">{home.reach.error} The rows below are from the check before.</p>
          {/if}
          {#if home.reach === null}
            <p class="note small">Not available in this build.</p>
          {:else}
            {#each REACH_GROUPS as g (g.kind)}
              {@const rows = home.reach.accounts.filter((a) => a.kind === g.kind)}
              {#if rows.length > 0}
                <div class="reach-group">
                  <div class="reach-title">{g.title}</div>
                  {#each rows as a (a.connector)}
                    <div class="reach-row" class:off={!a.on || a.status !== "connected"}>
                      <span class="reach-dot" class:ok={a.status === "connected" && a.on} class:warn={a.status !== "connected"}></span>
                      <div class="reach-main">
                        <div class="reach-name">{reachName(a)}</div>
                        <div class="reach-note">{reachNote(a)}</div>
                      </div>
                      <span class="sub-tag">{reachStatusWords(a.status)}</span>
                      {#if a.claude_ai && a.status === "connected"}
                        <label class="reach-switch">
                          <input
                            type="checkbox"
                            checked={a.on}
                            disabled={home.switching !== null}
                            aria-label={`Let Home read ${reachName(a)}`}
                            onchange={(e) => void setReach(a.connector, e.currentTarget.checked)}
                          />
                          <span>{a.on ? "On" : "Off"}</span>
                        </label>
                      {:else}
                        <span class="reach-switch" aria-hidden="true"></span>
                      {/if}
                    </div>
                  {/each}
                </div>
              {/if}
            {/each}
            {#if home.reach.accounts.length === 0 && !home.checking}
              <p class="note small">Claude Code listed no connectors. Add them at claude.ai, under Settings, Connectors, then check again.</p>
            {/if}
            <!-- Item 808: empty since the four have their own "On this Mac" group below (an older backend still lists them). -->
            {#if home.reach.locals.length > 0 && home.sources === null}
            <div class="reach-group">
              <div class="reach-title">On this Mac, not reachable</div>
              {#each home.reach.locals as l (l.name)}
                <div class="reach-row off">
                  <span class="reach-dot"></span>
                  <div class="reach-main">
                    <div class="reach-name">{l.name}</div>
                    <div class="reach-note">{l.why}</div>
                  </div>
                  <span class="sub-tag">Not reachable</span>
                  <span class="reach-switch" aria-hidden="true"></span>
                </div>
              {/each}
            </div>
            {/if}
            <p class="note small">The next morning scan uses a change here; an open Home chat, the next time you open it. An account's address shows once a scan has read it.</p>
          {/if}
          <!-- Item 808: Messages, Contacts, Reminders and the Calendar app — each read only once he allows it here. -->
          {#if home.sources !== null}
            <div class="reach-group" data-testid="home-sources">
              <div class="reach-title">On this Mac</div>
              <p class="note small src-lead">{sourcesSummary(home.sources)} Nothing here is read until you allow it. Home only reads these, except that it adds a reminder or marks one done when you tap Allow on that one change; it never sends anything.</p>
              {#each home.sources as s (s.id)}
                {@const button = sourceButton(s)}
                <div class="reach-row" class:off={!isRead(s)} class:asked={home.sourceAsked === s.id} id={`home-source-${s.id}`}>
                  <span class="reach-dot" class:ok={isRead(s)} class:warn={s.status === "denied" || s.status === "write_only"}></span>
                  <div class="reach-main">
                    <div class="reach-name">{s.name}</div>
                    <div class="reach-note">{s.why}</div>
                    {#if home.sourceAsked === s.id && s.status !== "allowed"}
                      <div class="reach-note src-step">Your phone asked for this.</div>
                    {/if}
                    {#if s.id === "messages" && home.messagesOpened && s.status !== "allowed"}
                      <div class="reach-note src-step">{MESSAGES_STEP}</div>
                    {/if}
                  </div>
                  <span class="sub-tag">{sourceStatusWords(s.status)}</span>
                  {#if button}
                    <button
                      class="ns-btn ghost src-allow"
                      disabled={home.sourceBusy !== null}
                      onclick={() => {
                        home.sourceAsked = null;
                        void allowSource(s.id);
                      }}>{button}</button
                    >
                  {:else if s.status === "allowed"}
                    <label class="reach-switch">
                      <input
                        type="checkbox"
                        checked={s.on}
                        disabled={home.sourceBusy !== null}
                        aria-label={`Let Home read ${s.name}`}
                        onchange={(e) => void setSource(s.id, e.currentTarget.checked)}
                      />
                      <span>{s.on ? "On" : "Off"}</span>
                    </label>
                  {:else}
                    <span class="reach-switch" aria-hidden="true"></span>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}
        </section>
        <section class="card">
          <div class="ch"><span class="t">Morning scan</span></div>
          <div class="key-status">
            {home.info?.scan_words ? `Runs ${home.info.scan_words}.` : "No scan time set yet."}
          </div>
          <p class="note small">The scan is one of your jobs: change its time from the Jobs list on the phone page.</p>
          {#if home.info?.folder}
            <div class="key-status">Folder <code class="path">{home.info.folder}</code></div>
            <div class="kf"><button class="ns-btn ghost" onclick={() => void revealFolder(home.info?.folder ?? "")}>Show folder</button></div>
          {/if}
        </section>
        <!-- Item 2105: Home's jobs with Run now, as on the phone's Jobs list. -->
        <section class="card">
          <div class="ch"><span class="t">Home's jobs</span></div>
          <p class="note small">Run now runs one at once. Past Home's spend guard it asks first.</p>
          <HomeJobs />
        </section>
      {/if}
    </div>
  {:else if selected === "projects"}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Projects folder</h2>
        <span class="slug">new projects go in</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <p class="note">
        Where <em>New project…</em> makes a folder: <code>&lt;this folder&gt;/&lt;name&gt;</code>,
        with the name spelled the way the importer spells folders
        (<code>Value Generalization</code> → <code>Value-Generalization</code>).
        The form shows the path as you type and its Change… picks another
        folder for one project; this is the default for all of them.
      </p>

      <section class="card">
        <div class="ch"><span class="t">Folder</span></div>
        <div class="key-status">
          {#if !app.projectsFolder}
            No user config directory on this machine, so there is nowhere to
            record one.
          {:else}
            <code class="path">{app.projectsFolder.dir}</code>
            <br />
            {app.projectsFolder.is_default
              ? "The default — beside the last project made under a projects folder, or ~/Documents/Nightloom/projects."
              : "Set here rather than the default."}{app.projectsFolder.exists
              ? ""
              : " Not created yet; the first New project makes it."}
          {/if}
        </div>
        <!-- As the vault pane says: repointing is a setting, not a move. -->
        <p class="note small">
          Nothing is moved: the projects you already have are registered by
          their own paths and stay where they are. This only decides where
          the next one goes.
        </p>
        <div class="kf">
          <button class="ns-btn" disabled={!app.projectsFolder} onclick={() => void pickProjectsFolder()}
            >Choose folder…</button
          >
          <button
            class="ns-btn ghost"
            disabled={!app.projectsFolder || app.projectsFolder.is_default}
            onclick={() => void useProjectsFolder(null)}
          >
            Reset to default
          </button>
        </div>
      </section>
    </div>
  {:else if selected === "knowledge"}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Knowledge base</h2>
        <span class="slug">{app.knowledge?.alias ?? "@kb"}</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <p class="note">
        Your own notes, kept across every project and available in every
        conversation — including one with no project open, which the project's
        own notes can never be. The model reads, writes and searches them with
        the file tools at <code>{app.knowledge?.alias ?? "@kb"}</code>, and an
        index of the folder is in its system prompt. Notes link to each other
        with <code>[[name]]</code>.
      </p>

      <section class="card">
        <div class="ch"><span class="t">Folder</span></div>
        <div class="key-status">
          {#if !app.knowledge}
            No user config directory on this machine, so there is nowhere to
            keep one.
          {:else}
            <code class="path">{app.knowledge.dir}</code>
            <br />
            {app.knowledge.notes} note{app.knowledge.notes === 1 ? "" : "s"}{app
              .knowledge.is_default
              ? ", the default location"
              : ", set here rather than the default"}{app.knowledge.exists
              ? ""
              : " — not created yet; it appears with the first note"}.
          {/if}
        </div>
        <!-- Repointing moves nothing, and saying so is the point: someone
             aiming this at an existing Obsidian vault needs to know their
             files stay where they are. -->
        <p class="note small">
          Point this at any folder — an existing Obsidian vault works as-is.
          Nothing is moved or copied: the old folder and the new one are both
          left exactly as they are.
        </p>
        <div class="kf">
          <button class="ns-btn" disabled={!app.knowledge} onclick={() => void pickKnowledge()}
            >Choose folder…</button
          >
          <button
            class="ns-btn ghost"
            disabled={!app.knowledge || app.knowledge.is_default}
            onclick={() => void useKnowledgeDir(null)}
          >
            Reset to default
          </button>
        </div>
      </section>

      <section class="card">
        <div class="ch"><span class="t">Dreaming</span></div>
        <p class="note small">
          A dream pass consolidates the memory inbox into the vault — the
          Dream button in the Notes panel runs one by hand. Switched on here,
          one also runs at every hand-off — a turn that writes HANDOFF.md, or
          continuing in a new chat — and after a compaction, the moments a chat
          is finished as far as memory is concerned. A capture pass runs first,
          reading the chats since the last one into the inbox, on the same
          engine (the Claude Code engine bills the subscription). When there
          is nothing new, nothing runs and nothing is said.
        </p>
        <label class="dream-auto">
          <input
            type="checkbox"
            bind:checked={app.dreamPrefs.auto}
            onchange={saveDreamPrefs}
          />
          <span>Capture and dream automatically at a hand-off</span>
        </label>
        <!-- Usage headroom (nightshift item 279): an automatic pass — this
             switch's, a compaction's, the daily one — waits while the plan
             is above either limit, and runs at the next trigger under both
             or when the window resets. The buttons and Run now ignore it. -->
        <div class="usage-limits">
          <span>Wait while the plan's usage is above</span>
          <label>
            <input
              type="number"
              min="1"
              max="100"
              step="1"
              aria-label="Five-hour window limit, percent"
              value={app.dreamPrefs.limitFiveHour}
              onchange={(e) => {
                app.dreamPrefs.limitFiveHour = parseLimit(e.currentTarget.valueAsNumber, DEFAULT_USAGE_LIMITS.fiveHour);
                e.currentTarget.value = String(app.dreamPrefs.limitFiveHour);
                saveDreamPrefs();
              }}
            />
            % of the 5-hour window
          </label>
          <span>or</span>
          <label>
            <input
              type="number"
              min="1"
              max="100"
              step="1"
              aria-label="Weekly limit, percent"
              value={app.dreamPrefs.limitWeek}
              onchange={(e) => {
                app.dreamPrefs.limitWeek = parseLimit(e.currentTarget.valueAsNumber, DEFAULT_USAGE_LIMITS.week);
                e.currentTarget.value = String(app.dreamPrefs.limitWeek);
                saveDreamPrefs();
              }}
            />
            % of the week
          </label>
        </div>
        <p class="note small">
          Applies to automatic passes on the Claude Code engine (the plan); a
          pass on an API provider, or one whose usage cannot be read, runs.
          Run now and the Dream button never wait.
        </p>
        {#if app.autoPassNote}
          <p class="dim small auto-pass-note">{app.autoPassNote}</p>
        {/if}
        <!-- Item 1038 (blocker 2388, held): the thread lift, off until he turns it on. -->
        <label class="dream-auto">
          <input type="checkbox" bind:checked={app.dreamPrefs.liftThreads} onchange={() => saveDreamPrefs()} />
          <span>Lift thread conclusions into project memory</span>
        </label>
        <!-- The backfill (nightshift item 779): outside Claude Code
             sessions from before the mirror began, read a few calls at a
             time under a daily cap. The numbers come from the memory
             clock's refresh; the switch refreshes them at once. -->
        <label class="dream-auto">
          <input
            type="checkbox"
            bind:checked={app.dreamPrefs.backfill}
            onchange={() => {
              saveDreamPrefs();
              void maybeBackfill();
            }}
          />
          <span>Also read older Claude Code sessions, a few at a time</span>
        </label>
        <div class="usage-limits">
          <span>At most</span>
          <label>
            <input
              type="number"
              min="1"
              max="500"
              step="1"
              aria-label="Backfill model calls a day"
              value={app.dreamPrefs.backfillCap}
              onchange={(e) => {
                app.dreamPrefs.backfillCap = parseBackfillCap(e.currentTarget.valueAsNumber);
                e.currentTarget.value = String(app.dreamPrefs.backfillCap);
                saveDreamPrefs();
                void maybeBackfill();
              }}
            />
            model calls a day
          </label>
        </div>
        <p class="note small backfill-line">{backfillLine}</p>
        <!-- The pass reads no chat context, so it does not need the chat's
             model — a cheap one does this job well, and an automatic pass is
             exactly where cost compounds. The Claude Code engine is a real
             option here since 2026-09-16 (nightshift backlog 070): a dream
             on it is one `claude -p` turn per folder, billed to the
             subscription like a chat on that engine. -->
        <!-- The engine and the model as rows and pills (nightshift backlog
             071), in the Models card's idiom: no dropdown, no typed id. The
             sentence above the rows is the whole answer to "what will run,
             on what, billed to what"; the rows are how to change it. -->
        <p class="note small dream-summary">{dreamSummary}</p>
        <div class="dream-rows" role="radiogroup" aria-label="Which engine dreams">
          {#each dreamEngines as e (e.value)}
            {@const on = app.dreamPrefs.provider === e.value}
            <div class="mr dream-row" class:on>
              <button
                class="cb"
                class:on
                role="radio"
                aria-checked={on}
                aria-label="Dream on {e.name}"
                onclick={() => pickDreamEngine(e.value)}
              >
                {#if on}<Icon name="check" size={11} />{/if}
              </button>
              <span class="dream-name">
                <button class="dream-pick" onclick={() => pickDreamEngine(e.value)}>{e.name}</button>
                {#if e.sub}<span class="dream-sub">{e.sub}</span>{/if}
              </span>
              <span class="ns-pill" class:open={!e.warn} class:failed={e.warn}>{e.bills}</span>
            </div>
            {#if on && dreamModels.length > 0}
              <div class="dream-models">
                <span class="ns-k">Model</span>
                {#each dreamModels as m (m.value)}
                  <button
                    class="cart"
                    class:on={app.dreamPrefs.model === m.value}
                    use:tip={m.value === app.dreamPrefs.model ? "The model that dreams" : `Dream on ${m.label}`}
                    onclick={() => pickDreamModel(m.value)}
                  >
                    {#if app.dreamPrefs.model === m.value}<Icon name="check" size={11} />{/if}{m.label}
                  </button>
                {/each}
              </div>
            {/if}
          {/each}
        </div>
      </section>

      <!-- The daily pass (nightshift backlog 069): capture → dream → tidy
           once a day, on the engine the rows above choose. ~~Off until he
           says otherwise~~ — on by default since item 278 (his yes,
           2026-10-02), waiting for an idle Mac. -->
      <section class="card">
        <div class="ch"><span class="t">Every day</span></div>
        <p class="note small">
          Once a day, capture the chats since the last pass into the memory
          inbox, dream them into the vault and each project's memory, and
          archive struck-through lines older than 30 days — on the engine
          chosen above. After the hour, once the Mac has been idle for ten
          minutes (or at once if the last pass is more than a day and a half
          old); if Nightloom is closed or the Mac asleep, on the next launch or
          wake after it. What the pass proposed and changed lands in the bell.
        </p>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={app.centre.daily.on}
            onchange={(e) => setDailyPrefs({ ...app.centre.daily, on: e.currentTarget.checked })}
          />
          <span>Capture and dream every day at</span>
          <select
            class="daily-hour"
            value={String(app.centre.daily.hour)}
            onchange={(e) => setDailyPrefs({ ...app.centre.daily, hour: Number(e.currentTarget.value) })}
          >
            {#each Array.from({ length: 24 }, (_, h) => h) as h (h)}
              <option value={String(h)}>{hourLabel(h)}</option>
            {/each}
          </select>
        </label>
        <label class="dream-auto">
          <input
            type="checkbox"
            checked={app.centre.daily.notifyMac}
            onchange={(e) => setDailyPrefs({ ...app.centre.daily, notifyMac: e.currentTarget.checked })}
          />
          <span>A macOS notification when the bell gains something</span>
        </label>
        <div class="daily-row">
          <button
            class="ns-btn small"
            disabled={app.centre.dailyRunning || app.dreaming || app.capturing}
            onclick={() => void runDailyPass()}
          >
            {app.centre.dailyRunning ? "Running…" : "Run the daily pass now"}
          </button>
          <span class="dim small">
            {#if app.centre.dailyLast}last: {app.centre.dailyLast}{:else if app.centre.lastDaily}last ran {exactTime(app.centre.lastDaily)}{:else}never run{/if}
          </span>
        </div>
      </section>
    </div>
  {:else if selected === "saved-prompts"}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Saved prompts</h2>
        <span class="slug">/name</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <p class="note">
        Messages you send often, under a short name. Type <code>/name</code> in a chat's box, an aside's, the phone's
        or a job's prompt and pick it: the text goes in, and <kbd>Tab</kbd> steps through its <code>{"{blanks}"}</code>
        (<kbd>⇧Tab</kbd> back). <code>{"{clipboard}"}</code>, <code>{"{date}"}</code> and <code>{"{selection}"}</code>
        (the text you selected in the transcript) fill themselves. They are only message text — nothing here goes into
        a system prompt; those are the prompt library's.
      </p>
      {#if savedPrompts.error}
        <p class="note small sp-bad">{savedPrompts.error}</p>
      {/if}
      {#if savedPrompts.draft}
        {@const d = savedPrompts.draft}
        {@const problem = promptDraftProblem()}
        <section class="card" data-testid="saved-prompt-edit">
          <div class="ch">
            <span class="t">{d.id === null ? "New prompt" : `Edit /${savedPrompts.list.find((p) => p.id === d.id)?.name ?? d.name}`}</span>
            {#if promptDraftDirty()}<span class="sub-tag">not saved</span>{/if}
          </div>
          <label class="sp-label" for="sp-name">Name — what you type after the slash</label>
          <input data-no-swap
            id="sp-name"
            class="sp-name"
            value={d.name}
            placeholder="wrapup"
            autocapitalize="off"
            autocomplete="off"
            spellcheck="false"
            oninput={(e) => setPromptDraft({ name: (e.currentTarget as HTMLInputElement).value })}
          />
          <label class="sp-label" for="sp-body">Text — a word in braces is a blank</label>
          <textarea
            id="sp-body"
            class="home-brief"
            rows="9"
            spellcheck="true"
            value={d.body}
            placeholder={"Review {file} for {what}, as of {date}."}
            oninput={(e) => setPromptDraft({ body: (e.currentTarget as HTMLTextAreaElement).value })}
          ></textarea>
          {#if blankWords(d.body).length > 0}
            <div class="sp-blanks">
              {#each blankWords(d.body) as w (w)}
                <span class="sub-tag" class:sp-auto={(AUTO_BLANKS as readonly string[]).includes(w)}>{w}{(AUTO_BLANKS as readonly string[]).includes(w) ? " · fills itself" : ""}</span>
              {/each}
            </div>
          {/if}
          {#if problem && promptDraftDirty()}<p class="note small sp-bad">{problem}</p>{/if}
          <div class="kf">
            <button class="ns-btn accent" disabled={!!problem || !promptDraftDirty()} onclick={() => void savePromptDraft()}>Save</button>
            <button
              class="ns-btn ghost"
              onclick={() => {
                if (promptDraftDirty() && !promptDiscardArmed) {
                  promptDiscardArmed = true;
                  return;
                }
                promptDiscardArmed = false;
                discardPromptDraft();
              }}
              onmouseleave={() => (promptDiscardArmed = false)}
              >{!promptDraftDirty() ? "Close" : promptDiscardArmed ? "Discard your changes? Click again" : "Discard changes"}</button
            >
          </div>
        </section>
      {/if}
      <section class="card" data-testid="saved-prompts">
        <div class="ch">
          <span class="t">Prompts</span>
          <span class="spacer"></span>
          <button class="ns-btn ghost" disabled={!!savedPrompts.draft} use:tip={savedPrompts.draft ? "Save or discard the edit above first" : "A new saved prompt"} onclick={() => startPromptEdit(null)}>New prompt</button>
        </div>
        {#if !savedPrompts.loaded}
          <p class="note small">Reading…</p>
        {:else if livePrompts.length === 0}
          <p class="note small">None yet. New prompt makes one.</p>
        {/if}
        {#each livePrompts as p, i (p.id)}
          <div class="sp-row" data-testid="saved-prompt-row">
            <div class="sp-main">
              <div class="sp-title"><code>/{p.name}</code>
                {#each blankWords(p.body) as w (w)}<span class="sub-tag" class:sp-auto={(AUTO_BLANKS as readonly string[]).includes(w)}>{w}</span>{/each}
              </div>
              <div class="sp-preview">{p.body.length > 160 ? p.body.slice(0, 160) + "…" : p.body}</div>
              {#if p.versions.length > 0}
                <button class="sp-link" onclick={() => (promptVersionsOpen = promptVersionsOpen === p.id ? null : p.id)}
                  >{promptVersionsOpen === p.id ? "Hide" : "Show"} {p.versions.length} earlier version{p.versions.length === 1 ? "" : "s"}</button
                >
                {#if promptVersionsOpen === p.id}
                  {#each p.versions as v, vi (v.at + ":" + vi)}
                    <div class="sp-version">
                      <span class="sp-when">{exactTime(new Date(v.at).toISOString())}{v.name !== p.name ? ` · was /${v.name}` : ""}</span>
                      <span class="sp-preview">{v.body.length > 120 ? v.body.slice(0, 120) + "…" : v.body}</span>
                      <button class="ns-btn ghost small" disabled={!!savedPrompts.draft} onclick={() => void restorePromptVersion(p.id, vi)}>Restore</button>
                    </div>
                  {/each}
                {/if}
              {/if}
            </div>
            <div class="sp-acts">
              <button class="ns-btn ghost small" aria-label={`Move /${p.name} up`} disabled={i === 0} onclick={() => void movePrompt(p.id, -1)}>↑</button>
              <button class="ns-btn ghost small" aria-label={`Move /${p.name} down`} disabled={i === livePrompts.length - 1} onclick={() => void movePrompt(p.id, 1)}>↓</button>
              <button class="ns-btn ghost small" disabled={!!savedPrompts.draft} onclick={() => startPromptEdit(p.id)}>Edit</button>
              <button
                class="ns-btn ghost small"
                disabled={savedPrompts.draft?.id === p.id}
                onclick={() => {
                  if (promptDeleteArmed !== p.id) {
                    promptDeleteArmed = p.id;
                    return;
                  }
                  promptDeleteArmed = null;
                  void trashPrompt(p.id);
                }}
                onmouseleave={() => (promptDeleteArmed = null)}>{promptDeleteArmed === p.id ? "Delete? Click again" : "Delete"}</button
              >
            </div>
          </div>
        {/each}
      </section>
      {#if trashedPrompts.length > 0}
        <section class="card" data-testid="saved-prompts-trash">
          <div class="ch"><span class="t">Deleted</span></div>
          <p class="note small">Kept here until you restore them.</p>
          {#each trashedPrompts as p (p.id)}
            <div class="sp-row">
              <div class="sp-main">
                <div class="sp-title"><code>/{p.name}</code></div>
                <div class="sp-preview">{p.body.length > 120 ? p.body.slice(0, 120) + "…" : p.body}</div>
              </div>
              <div class="sp-acts">
                <button class="ns-btn ghost small" onclick={() => void untrashPrompt(p.id)}>Restore</button>
              </div>
            </div>
          {/each}
        </section>
      {/if}
    </div>
  {:else if selected === "models"}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">Model instructions</h2>
        <span class="slug">~/.nightloom/models</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <p class="note">
        A file per model, read whole into the system prompt of a chat on that
        model and no other — after your memory, before the project's
        instructions. For how you want one model in particular to talk; what
        you want of every model belongs in Memory. Named after the model id,
        so a chat on <code>claude-opus-5</code> reads
        <code>claude-opus-5.md</code>. On the subscription engine the name is
        the alias the picker sends (<code>opus</code>, <code>sonnet</code>).
        An empty file is the same as none.
      </p>

      <section class="card">
        <div class="ch"><span class="t">Files</span></div>
        {#if modelFiles.length === 0}
          <div class="key-status">No model has its own instructions yet.</div>
        {:else}
          <div class="mfiles">
            {#each modelFiles as f (f.name)}
              <button
                class="mfile"
                use:tip={`Edit ${f.name}`}
                onclick={() => openModelInstructions(modelOfInstructionFile(f.name), "settings")}
              >
                <span class="mid">{modelOfInstructionFile(f.name)}</span>
                <span class="msz">{size(f.bytes)}</span>
                <Icon name="pencil" size={12} />
              </button>
            {/each}
          </div>
        {/if}
        <div class="kf">
          <button
            class="ns-btn"
            disabled={!addModel}
            use:tip={addModel
              ? `Opens the editor on ${modelInstructionFile(addModel)}`
              : "Pick a model in the popover first"}
            onclick={() => addModel && openModelInstructions(addModel, "settings")}
          >
            {addExists ? "Edit for" : "+ Add for"} {addModel ?? "the current model"}
          </button>
        </div>
      </section>

      <!-- The Chat instructions (nightshift backlog 102, board 8b): how a
           Chat talks. One file for the kind, beside the models' folder; the
           same editor as a model's file, and a missing file opens empty. -->
      <section class="card">
        <div class="ch"><span class="t">Chat instructions</span></div>
        <p class="note small">
          How a <em>Chat</em> — the conversational kind, no folder, reads only
          — talks. Read into the system prompt of every Chat and no Claude
          Code chat's, after the model's file and before the project's. On
          the subscription engine it sits on top of the CLI's own prompt,
          which stays underneath; on the provider engine Nightloom owns the
          whole prompt. Something like: <em>Talk, don't build. Answer in prose
          first; no file edits, no commands.</em>
        </p>
        <div class="kf pick-row">
          <span class="dot" class:ok={(chatBytes ?? 0) > 0}></span>
          <span class="key-status pick-st">
            {#if chatPath === null}
              No user config directory to keep it in.
            {:else if (chatBytes ?? 0) > 0}
              <code>{chatPath}</code> · {size(chatBytes ?? 0)}
            {:else}
              No file yet — it would be <code>{chatPath}</code>.
            {/if}
          </span>
          <span class="spacer"></span>
          <button
            class="ns-btn"
            disabled={chatPath === null}
            use:tip={chatPath ? `Opens the editor on ${chatPath}` : "No config directory"}
            onclick={() => openChatInstructions("settings")}
          >
            {(chatBytes ?? 0) > 0 ? "Edit" : "Create"}
          </button>
        </div>
      </section>

      <!-- The practices layer (nightshift item 738): how he works, in every
           chat — one switch for all of them. The file is his practices
           repo's, re-worded there, so this card switches it and names it;
           it does not edit it. -->
      <section class="card">
        <div class="ch"><span class="t">Practices</span></div>
        <p class="note small">
          How you work, in every chat: write findings to files, strike an old
          claim with a date instead of deleting it, tag where a claim came
          from, hand off past ~300k. Read from your practices folder, after
          the Chat instructions and before the project's rules, on both
          engines. Left out of a Claude Code chat whose folder's
          <code>CLAUDE.md</code> already imports the full
          <code>practices.md</code>. A running chat takes a change at its next
          cold moment.
        </p>
        <div class="kf pick-row">
          <label class="dream-auto cli-auto">
            <input
              type="checkbox"
              aria-label="Give every chat the practices layer"
              checked={practices?.on ?? true}
              disabled={practices === null}
              onchange={(e) => void flipPractices(e.currentTarget.checked)}
            />
            <span>Give every chat the practices layer</span>
          </label>
        </div>
        <div class="kf pick-row">
          <span class="dot" class:ok={(practices?.bytes ?? 0) > 0}></span>
          <span class="key-status pick-st">
            {#if practices === null || practices.path === null}
              No home folder to read it from.
            {:else if (practices.bytes ?? 0) > 0}
              <code>{practices.path}</code> · {size(practices.bytes ?? 0)}
            {:else}
              No file at <code>{practices.path}</code> — the layer sends nothing.
            {/if}
          </span>
        </div>
      </section>

      <!-- Any provider and model, not only the rail's (nightshift backlog
           053): the file the preamble reads for that pair, opened when it
           exists and created — one header line naming the pair — when not.
           The same editor path as the row above. -->
      <section class="card">
        <div class="ch"><span class="t">Any model</span></div>
        <p class="note small">
          Read or start the file for a model the chat is not on. The list is
          what the picker knows for that provider — its curated ids and, with
          a key, what its API lists — and an id in neither can be typed.
        </p>
        <div class="kf">
          <select aria-label="Provider" value={pickProvider} onchange={(e) => (pickProvider = e.currentTarget.value)}>
            {#each pickProviders as p (p.kind)}
              <option value={p.kind}>{p.label}</option>
            {/each}
          </select>
          <select aria-label="Model" value={pickOther ? OTHER : pickModel} onchange={pickModelChanged}>
            {#each pickModels as m (m)}
              <option value={m}>{m}</option>
            {/each}
            <option value={OTHER}>Other — type an id…</option>
          </select>
          {#if pickOther}
            <input data-no-swap autocorrect="off" autocapitalize="off" spellcheck="false"
              type="text"
              class="pick-id"
              placeholder="model id, exactly as the provider names it"
              aria-label="Model id"
              bind:value={pickText}
            />
          {/if}
        </div>
        <div class="kf pick-row">
          <span class="dot" class:ok={!!pickFile}></span>
          <span class="key-status pick-st">
            {#if !pickId}
              Pick a model.
            {:else if pickFile}
              <code>{pickFile.name}</code> · {size(pickFile.bytes)}
            {:else}
              No file yet — it would be <code>{modelInstructionFile(pickId)}</code>.
            {/if}
          </span>
          <span class="spacer"></span>
          <button
            class="ns-btn"
            disabled={!pickId || pickBusy}
            use:tip={!pickId
              ? "Pick a model first"
              : pickFile
                ? `Opens the editor on ${pickFile.name}`
                : `Writes ${modelInstructionFile(pickId)} with a header line and opens it`}
            onclick={() => void openPicked()}
          >
            {pickBusy ? "creating…" : pickFile ? "Open" : "Create"}
          </button>
        </div>
        {#if pickError}
          <div class="error">{pickError}</div>
        {/if}
      </section>
    </div>
  {:else if searchSel}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">{searchSel.label}</h2>
        <span class="slug">{searchSel.env_key}</span>
        <span class="spacer"></span>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      <p class="note">
        A key here turns on <code>web_search</code>. Every backend with a key is
        asked in turn — Tavily, then Brave, then Exa — until one answers, and
        one whose key is rejected or whose credit has run out drops out for the
        rest of the session. A second key is a spare, not a second search: one
        query is never sent to more than one of them.
        <code>web_fetch</code> needs no key and is always available.
      </p>
      {@render keyCard(
        searchSel.key_source === "stored" ? "stored" : searchSel.key_source === "env" ? "env" : "none",
        searchSel.label,
        searchSel.env_key,
        () => void saveSearchKey(),
        () => void saveSearchKey(true),
        chainNote(searchSel),
        null,
      )}
    </div>
  {:else if provider}
    {@const state = keyState(provider)}
    {@const keyFirst = provider.key_source === null}
    <div class="pane" use:tabPlace={"settings:" + selected}>
      <div class="pane-head">
        <h2 class="pane-title">{providerLabel(provider.kind)}</h2>
        <span class="slug">{provider.kind}</span>
        <span class="spacer"></span>
        <label class="sw2" use:tip={"Off hides this provider from the popover's pills. The one in use stays listed."}>
          <input
            type="checkbox"
            class="sw"
            checked={railVisible(provider.kind)}
            onchange={() => toggleRail(provider.kind)}
          />
          Show in the model picker
        </label>
        <button class="close" use:tip={"Close"} aria-label="Close settings" onclick={close}><Icon name="x" size={14} /><span class="done4" aria-hidden="true">Done<kbd>esc</kbd></span></button>
      </div>
      {#if PROVIDER_NOTES[provider.kind]}
        <p class="note">{PROVIDER_NOTES[provider.kind]}</p>
      {/if}

      <!-- The key card leads while there is no key — it is the first thing
           to do with a provider — and once one exists it folds to a line at
           the foot (blocker 032). -->
      {#if keyFirst}
        {@render keyCard(state, providerLabel(provider.kind), null, () => void saveKey(), null, "", null)}
      {/if}

      <section class="card models">
        <div class="ch">
          <span class="t">Models</span>
          <span class="ns-pill open">{onCount} of {total} in the picker</span>
          <span class="spacer"></span>
          <span class="filter-wrap">
            <Icon name="search" size={13} />
            <input data-no-swap autocorrect="off" autocapitalize="off" spellcheck="false"
              class="filter"
              type="text"
              bind:value={filter}
              placeholder="filter…"
              aria-label="Filter models"
            />
          </span>
          <button
            class="ns-btn"
            onclick={() => void fetchModels(selected, true)}
            disabled={fetchState?.loading || !provider.available}
            use:tip={provider.available
              ? "Query the provider's API for its model list"
              : "Needs an API key"}
          >
            <Icon name="refresh" size={13} />
            {fetchState?.loading ? "fetching…" : "Refresh from API"}
          </button>
        </div>
        {#if provider.kind === "openai-chat"}
          <div class="hint">
            Fetches from the base URL set in the model popover
            {app.draft.baseUrl.trim() ? `(${app.draft.baseUrl.trim()})` : "(not set)"}.
          </div>
        {/if}
        {#if fetchState?.error}
          <div class="error">{fetchState.error}</div>
        {/if}

        <!-- Every id that is on, in the popover's order, so the selection is
             readable without scrolling the list (his 16:50 addendum). -->
        <div class="strip">
          <span class="ns-k">In the picker</span>
          {#each pickerOrder as m (m)}
            <button
              class="cart on"
              use:tip={`Click to drop ${m} from the picker`}
              onclick={() => toggleModel(provider.kind, m)}
            >
              <Icon name="check" size={11} />{m}
            </button>
          {:else}
            <span class="dim small">nothing yet — tick a row below</span>
          {/each}
          {#if pickerOrder.length > 0}
            <span class="dim small strip-note">in this order · click to drop</span>
          {/if}
        </div>
        {#if !provider.available}
          <div class="hint">
            Add a key and the live list is fetched. Until then, the curated
            {(CURATED[provider.kind] ?? []).length}.
          </div>
        {/if}

        <div class="mrows">
          {#each sections as s, i (s.name + "#" + i)}
            <div class="famh" class:bare={!s.name}>
              {#if s.name}<span class="ns-k">{s.name}</span>{/if}
              <span class="rule"></span>
              <span class="bulk">
                <button
                  class:on={sectionAllOn(provider.kind, s)}
                  onclick={() => setSection(provider.kind, s, true)}>all</button
                >
                ·
                <button onclick={() => setSection(provider.kind, s, false)}>none</button>
              </span>
            </div>
            {#each s.entries as e (e.id)}
              {@const on = modelOn(provider.kind, e.id)}
              <div class="mr" class:on>
                <button
                  class="cb"
                  class:on
                  role="checkbox"
                  aria-checked={on}
                  aria-label="{e.id} in the picker"
                  onclick={() => toggleModel(provider.kind, e.id)}
                >
                  {#if on}<Icon name="check" size={11} />{/if}
                </button>
                <span class="id" use:tip={e.id}>{e.id}</span>
                {#if e.id === provider.default_model}
                  <span class="ns-pill open dflt">default</span>
                {/if}
                {#if e.folded.length}
                  <button
                    class="rel"
                    class:open={showFolded(provider.kind, e)}
                    aria-expanded={showFolded(provider.kind, e)}
                    onclick={() => (expanded[e.id] = !expanded[e.id])}
                    use:tip={`${e.folded.length} dated release${e.folded.length > 1 ? "s" : ""} folded into this one`}
                  >
                    <Icon name={showFolded(provider.kind, e) ? "chev" : "chevr"} size={12} />
                    {e.folded.length} dated release{e.folded.length > 1 ? "s" : ""}
                  </button>
                {/if}
                <span class="cx">{formatWindow(windows[e.id])}</span>
              </div>
              {#if showFolded(provider.kind, e)}
                {#each e.folded as f (f)}
                  {@const fon = modelOn(provider.kind, f)}
                  <div class="mr snap" class:on={fon}>
                    <button
                      class="cb"
                      class:on={fon}
                      role="checkbox"
                      aria-checked={fon}
                      aria-label="{f} in the picker"
                      onclick={() => toggleModel(provider.kind, f)}
                    >
                      {#if fon}<Icon name="check" size={11} />{/if}
                    </button>
                    <span class="id" use:tip={f}>{f}</span>
                    <span class="cx">{formatWindow(windows[f])}</span>
                  </div>
                {/each}
              {/if}
            {/each}
          {:else}
            <div class="hint">
              No models listed yet — fetch from the API or add one below.
            </div>
          {/each}
        </div>

        <form
          class="add"
          onsubmit={(e) => {
            e.preventDefault();
            addCustom();
          }}
        >
          <input data-no-swap autocorrect="off" autocapitalize="off" spellcheck="false" type="text" bind:value={addDraft} placeholder="add a model id…" aria-label="Model id to add" />
          <button type="submit" class="ns-btn" disabled={!addDraft.trim()}>
            <Icon name="plus" size={13} />
            Add
          </button>
          <span class="dim small">Checked = in the popover's list. A dated release you pin stays visible.</span>
        </form>
      </section>

      {#if !keyFirst}
        {#if replacing}
          {@render keyCard(
            state,
            providerLabel(provider.kind),
            null,
            () => void saveKey(),
            () => void clearKey(),
            "",
            () => (replacing = false),
          )}
        {:else}
          <div class="keyrow">
            <Icon name="key" size={13} />
            {#if state === "stored"}
              <span class="ns-pill done"><span class="dot"></span>API key stored in the keychain</span>
            {:else}
              <span class="ns-pill live"><span class="dot"></span>API key from the environment</span>
            {/if}
            <span class="key-acts">
              <button class="ns-link" onclick={() => (replacing = true)}>
                {state === "stored" ? "Replace…" : "Store one instead…"}
              </button>
              {#if state === "stored"}
                <button class="ns-link danger" onclick={() => void clearKey()} disabled={keyBusy}>Remove</button>
              {/if}
            </span>
            {#if keyError}<span class="error inline">{keyError}</span>{/if}
          </div>
        {/if}
      {/if}
    </div>
  {/if}
</div>

<style>
  .modal {
    background: var(--sheet);
    border: 1px solid var(--line2);
    border-radius: 12px;
    /* Sized off the window rather than pinned to it: the model list is the
       one pane that is always longer than the space given to it, so a fixed
       34rem left a maximised window showing the same eight rows a small one
       did. Clamped at both ends — a proportional box alone would be unusable
       on a short window and absurd on a 4K one. */
    width: clamp(34rem, 74vw, 68rem);
    max-width: calc(100vw - 3rem);
    height: clamp(24rem, 82vh, 54rem);
    max-height: calc(100vh - 3rem);
    display: grid;
    grid-template-columns: 13.5rem 1fr;
    overflow: hidden;
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5);
  }
  .nav {
    border-right: 1px solid var(--line);
    background: rgba(0, 0, 0, 0.18);
    display: flex;
    flex-direction: column;
    padding: 16px 10px;
    gap: 2px;
    overflow-y: auto;
  }
  .nav-h {
    font-family: var(--serif);
    font-size: 20px;
    font-weight: 500;
    padding: 0 10px 6px;
    color: var(--ink);
  }
  /* Item 844: the search box at the top of the nav, and its matches. */
  .set-search {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 8px 0 10px;
    height: 32px;
    border: 1px solid var(--line2);
    border-radius: var(--r2, 8px);
    background: var(--term, var(--well));
    color: var(--dim);
    flex: none;
    margin: 0 0 6px;
  }
  .set-search:focus-within {
    border-color: var(--accent);
  }
  /* [type] so it outranks the pane's input[type="text"] box, which comes later. */
  .set-search input[type="text"] {
    all: unset;
    flex: 1;
    min-width: 0;
    font-size: 13px;
    color: var(--ink);
  }
  .set-search input[type="text"]::placeholder {
    color: var(--dim);
  }
  .hits {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .nav-item.hit {
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
  }
  .nav-item.hit.at {
    background: var(--well);
  }
  .hit-t {
    color: var(--ink);
    line-height: 1.3;
  }
  .hit-w {
    font-size: 11px;
    color: var(--dim);
    line-height: 1.3;
  }
  .hit-s {
    font-size: 11px;
    color: var(--dim);
    opacity: 0.85;
    line-height: 1.35;
  }
  .hits-none {
    margin: 4px 10px;
    font-size: 12px;
    color: var(--dim);
  }
  /* The setting a search opened: lit, then faded (2.6 s; removed by openHit). */
  :global(.search-hit) {
    outline: 2px solid var(--accent);
    outline-offset: 3px;
    border-radius: var(--r2, 8px);
    animation: search-hit 2.6s ease-out;
  }
  @keyframes -global-search-hit {
    0%,
    55% {
      outline-color: var(--accent);
      box-shadow: 0 0 0 6px color-mix(in srgb, var(--accent) 22%, transparent);
    }
    100% {
      outline-color: transparent;
      box-shadow: 0 0 0 6px transparent;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    :global(.search-hit) {
      animation: none;
    }
  }
  .nav-title {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px 10px 4px;
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .nav-item {
    display: flex;
    align-items: center;
    gap: 8px;
    background: transparent;
    border: none;
    color: var(--ink);
    font: inherit;
    font-size: 13px;
    text-align: left;
    padding: 7px 10px;
    border-radius: 8px;
    cursor: pointer;
  }
  .nav-item:hover {
    background: var(--well);
  }
  .nav-item.active {
    background: var(--well);
    box-shadow: 0 0 0 1px var(--line2);
  }
  .nav-item.muted .nav-label {
    color: var(--dim);
  }
  .nav-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .st {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--dim);
    flex: none;
  }
  /* A row whose title must show in full (backlog 206's tabs): the title
     keeps its width and the figure beside it gives way, ending in an
     ellipsis. The plain rule above let a long figure squeeze "Usage ·
     Cost" to "U." (walk 2026-09-25 part 3). */
  .nav-label.keep {
    flex-shrink: 0;
  }
  .st.fit {
    flex: 0 1 auto;
    min-width: 0;
  }
  .st-t {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .eye {
    display: inline-flex;
    color: var(--dim);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--dim);
    flex-shrink: 0;
    opacity: 0.5;
  }
  .dot.ok {
    background: var(--done);
    opacity: 1;
  }
  .dot.env {
    background: var(--live);
    opacity: 1;
  }
  .nav-spacer {
    flex: 1;
  }
  .nav-foot {
    font-size: 11px;
    color: var(--dim);
    padding: 0 10px;
  }

  .pane {
    padding: 20px 24px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-height: 0;
  }
  .pane-head {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: none;
  }
  .pane-title {
    margin: 0;
    font-family: var(--serif);
    font-size: 26px;
    font-weight: 500;
    letter-spacing: -0.01em;
  }
  .slug {
    font-family: var(--mono);
    font-size: 12px;
    color: var(--dim);
  }
  .spacer {
    flex: 1;
  }
  .close {
    width: 28px;
    height: 28px;
    border-radius: 6px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    cursor: pointer;
    flex: none;
  }
  .close:hover {
    color: var(--ink);
    border-color: var(--dim);
  }
  .sw2 {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--ink2);
    cursor: pointer;
    white-space: nowrap;
  }
  .sw {
    appearance: none;
    -webkit-appearance: none;
    margin: 0;
    width: 26px;
    height: 15px;
    flex-shrink: 0;
    border-radius: 999px;
    background: var(--line2);
    position: relative;
    cursor: pointer;
    transition: background 0.15s ease;
  }
  .sw::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 11px;
    height: 11px;
    border-radius: 50%;
    background: var(--dim);
    transition:
      transform 0.15s ease,
      background 0.15s ease;
  }
  .sw:checked {
    background: var(--accent);
  }
  .sw:checked::after {
    transform: translateX(11px);
    background: var(--accent);
    box-shadow: inset 0 0 0 2px var(--paper);
  }

  .note {
    color: var(--dim);
    font-size: 13px;
    margin: 0;
    line-height: 1.45;
  }
  .note.small {
    font-size: 12px;
  }
  .note code {
    font-family: var(--mono);
    font-size: 0.92em;
  }
  .dim {
    color: var(--dim);
  }
  .small {
    font-size: 12px;
  }

  /* Cards: the key card, the models card, the knowledge cards. */
  .card {
    background: var(--paper);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    flex: none;
  }
  .card .ch {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .card .ch .t {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    font-weight: 500;
    letter-spacing: 0.02em;
  }
  .kstate {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .kf,
  .add {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }
  .kf input[type="password"] {
    flex: 1;
    min-width: 12rem;
  }
  .key-status {
    font-size: 13px;
  }
  /* Wraps rather than ellipsizes: a folder you cannot read the end of is one
     you cannot check you picked correctly. */
  .path {
    font-family: var(--mono);
    font-size: 12.5px;
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  /* The usage pane's spend table: models down, windows across, mono
     figures right-aligned so the decimal points line up. */
  .council-seats {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .council-seat-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .council-seat-row select {
    font: inherit;
    font-size: 12px;
    background: var(--bg);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 2px 6px;
  }
  .council-seat-row .ns-chip.on {
    color: var(--accent-ink);
    border-color: var(--accent);
  }
  .usage-table {
    overflow-x: auto;
  }
  .usage-table table {
    border-collapse: collapse;
    width: 100%;
    font-size: 12.5px;
  }
  .usage-table th,
  .usage-table td {
    padding: 5px 8px;
    text-align: right;
    font-family: var(--mono);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    border-bottom: 1px solid var(--line);
  }
  .usage-table th {
    font-weight: 500;
    color: var(--dim);
    font-size: 11px;
    vertical-align: bottom;
  }
  .usage-table th .sub {
    font-weight: 400;
    font-size: 10px;
  }
  .usage-table .l {
    text-align: left;
  }
  .usage-table td.l code {
    font-family: var(--mono);
    font-size: 12px;
  }
  .usage-table tr.total td {
    border-bottom: none;
    font-weight: 600;
    color: var(--ink);
  }
  .usage-rows {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
    margin-bottom: 10px;
  }
  .usage-rows.caps {
    padding-top: 10px;
    border-top: 1px solid var(--line2);
  }
  .usage-row {
    display: grid;
    grid-template-columns: 190px 1fr 72px;
    align-items: center;
    gap: 12px;
  }
  .usage-row-label {
    color: var(--ink2);
  }
  .usage-bar {
    height: 6px;
    border-radius: 3px;
    background: var(--well);
    overflow: hidden;
  }
  .usage-bar-fill {
    display: block;
    height: 100%;
    background: var(--accent);
    border-radius: 3px;
  }
  .usage-bar-fill.cap {
    background: var(--ink2);
  }
  .usage-row-value {
    font-family: var(--mono);
    font-weight: 600;
    text-align: right;
  }
  /* The model-instruction files, one row each: id, size, pencil. */
  .mfiles {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line);
    border-radius: 8px;
    overflow: hidden;
  }
  .mfile {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    border: none;
    border-top: 1px solid var(--line);
    background: transparent;
    color: var(--ink2);
    font: inherit;
    text-align: left;
    cursor: pointer;
    width: 100%;
  }
  .mfile:first-child {
    border-top: none;
  }
  .mfile:hover {
    color: var(--accent);
  }
  .mfile .mid {
    flex: 1;
    font-family: var(--mono);
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mfile .msz {
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--dim);
  }
  /* The any-model picker's second row: dot · file or "no file yet" · Open/Create. */
  .pick-row {
    flex-wrap: nowrap;
  }
  .pick-st {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .pick-st code {
    font-family: var(--mono);
    font-size: 0.92em;
  }
  .kf input.pick-id {
    flex: 1 1 100%;
  }
  .dream-auto {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    font-size: 13px;
    color: var(--ink);
    cursor: pointer;
  }
  .cli-auto {
    margin-top: 8px;
  }
  /* Item 1063: the auto-compact switch's sub-line, under its label. */
  .auto-compact-sub {
    display: block;
    margin-top: 2px;
    color: var(--dim);
  }
  /* Item 1063b: two short lines. */
  .fly-warm-sub {
    white-space: pre-line;
  }
  .usage-limits {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 8px;
    margin-top: 8px;
    font-size: 13px;
    color: var(--ink);
  }
  .usage-limits label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .usage-limits input {
    width: 3.6em;
    font: inherit;
    font-size: 12.5px;
    background: var(--well);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 2px 6px;
  }
  .auto-pass-note {
    margin: 4px 0 0;
  }
  .cli-out summary {
    font-size: 12px;
    color: var(--dim);
    cursor: pointer;
  }
  .cli-out pre {
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 11px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 200px;
    overflow: auto;
    background: var(--well);
    border-radius: 6px;
    padding: 6px 8px;
    margin: 4px 0 0;
  }
  .daily-hour {
    margin-left: 6px;
    font: inherit;
    font-size: 12.5px;
    background: var(--well);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 2px 6px;
  }
  .daily-row {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 8px;
    flex-wrap: wrap;
  }
  /* The hand-off card (nightshift backlog 086 pass 2): the Context page's
     threshold row and the composer's field face for the message. */
  .remote-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    margin-top: 6px;
  }
  .away-projects {
    max-height: 320px;
    overflow-y: auto;
  }
  .away-all {
    border-radius: 6px;
    transition: background-color 120ms;
  }
  .away-all:hover {
    background: var(--well2);
  }
  .away-all:active {
    background: var(--line);
  }
  :global(:where(:root:not([data-layout="classic"]))) .away-all > input[type="checkbox"]:indeterminate {
    background: var(--accent);
    border-color: var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .away-all > input[type="checkbox"]:indeterminate::after {
    left: 11px;
    top: 7px;
    width: 10px;
    height: 4px;
    border-radius: 2px;
    margin-left: -5px;
    background: var(--on-accent);
  }
  .away-filter {
    width: 100%;
    margin: 4px 0 6px;
    box-sizing: border-box;
  }
  /* Item 1060: Advanced's cards spaced as the page's own; the address wide enough to read. */
  .remote-adv {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding-top: 10px;
  }
  .handoff-row input.away-url {
    flex: 1 1 16rem;
    min-width: 12rem;
  }
  /* Item 1060: the status card's one sentence per path, a dot before each. */
  .path-line {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin: 6px 0 0;
    font-size: 13px;
    line-height: 1.45;
  }
  .path-line > .dot {
    flex: none;
    transform: translateY(-1px);
  }
  .remote-mono {
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 11px;
    word-break: break-all;
  }
  .remote-qr {
    width: 200px;
    height: 200px;
    background: #fff;
    padding: 8px;
    border-radius: 6px;
    box-sizing: content-box;
    margin: 6px 0;
  }
  .remote-qr :global(svg) {
    width: 100%;
    height: 100%;
    display: block;
  }
  .model-list {
    list-style: none;
    margin: 0 0 6px;
    padding: 0;
  }
  .model-row {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    padding: 2px 0;
  }
  .model-add {
    flex: 1;
    font-family: var(--mono);
    font-size: 12px;
    background: var(--paper);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 3px 6px;
  }
  .handoff-row {
    display: flex;
    align-items: baseline;
    gap: 6px;
    flex-wrap: wrap;
    font-size: 13px;
    color: var(--ink);
  }
  .handoff-row input {
    width: 4rem;
    font-family: var(--mono);
    font-size: 12px;
    background: var(--paper);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 3px 6px;
  }
  .handoff-msg {
    width: 100%;
    background: var(--paper);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 7px 10px;
    font-size: 13px;
    font-family: inherit;
    line-height: 1.45;
    resize: vertical;
  }
  .handoff-msg:focus {
    outline: none;
    border-color: var(--accent);
  }
  /* Item 760: the note that his September copy was replaced. */
  .handoff-replaced {
    margin: 6px 0 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--ink2);
  }
  /* The dream row as rows and pills (nightshift backlog 071): the Models
     card's `.mr` / `.cb` / `.cart` shapes, a name in the sans with one dim
     line under it, the billing pill at the right. */
  .dream-summary {
    color: var(--ink);
  }
  .dream-rows {
    display: flex;
    flex-direction: column;
  }
  .dream-row .cb {
    border-radius: 999px;
  }
  .dream-name {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
  }
  .dream-pick {
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    color: var(--ink2);
    text-align: left;
    cursor: pointer;
  }
  .dream-row.on .dream-pick {
    color: var(--ink);
  }
  .dream-sub {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dream-models {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding: 4px 10px 8px 37px;
  }
  .dream-models .cart.on:hover {
    /* Picking, not dropping: the strip's red "click to drop" hover is
       wrong here — the pill that is on stays on. */
    color: var(--accent-ink);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  }
  select,
  input[type="password"],
  input[type="text"] {
    background: var(--paper);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 7px 10px;
    font-size: 13px;
    font-family: var(--mono);
    min-width: 0;
  }
  select {
    font-family: var(--sans);
  }
  .kf input[type="text"] {
    flex: 1;
  }
  input:focus,
  select:focus {
    outline: none;
    border-color: var(--accent);
  }
  input:disabled {
    opacity: 0.55;
  }

  /* The models card takes what the pane has left, and its rows scroll under
     the header, the strip and above the add-row. */
  .card.models {
    flex: 1 1 auto;
    min-height: 14rem;
    gap: 10px;
    overflow: hidden;
  }
  .filter-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
    flex: 0 1 200px;
    min-width: 110px;
  }
  .filter-wrap :global(.ns-ico) {
    position: absolute;
    left: 9px;
    color: var(--dim);
    pointer-events: none;
  }
  .filter {
    width: 100%;
    padding: 5px 9px 5px 28px !important;
    font-size: 12.5px !important;
    font-family: var(--sans) !important;
  }
  .strip {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding: 8px 10px;
    border: 1px dashed var(--line2);
    border-radius: 8px;
    flex: none;
  }
  .strip .ns-k {
    margin-right: 4px;
  }
  .strip-note {
    margin-left: auto;
  }
  .cart {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 10px;
    border: 1px solid var(--line2);
    border-radius: 999px;
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--dim);
    background: var(--sheet);
    cursor: pointer;
  }
  .cart.on {
    background: var(--accent-soft);
    color: var(--accent-ink);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  }
  .cart.on:hover {
    color: var(--failed);
    border-color: var(--failed);
  }

  .mrows {
    display: flex;
    flex-direction: column;
    overflow-y: auto;
    flex: 1 1 auto;
    min-height: 6rem;
    scrollbar-width: thin;
  }
  .famh {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 10px 4px;
  }
  .famh:first-child {
    padding-top: 2px;
  }
  .famh .rule {
    flex: 1;
    height: 1px;
    background: var(--line);
  }
  .famh.bare .rule {
    background: transparent;
  }
  .bulk {
    font-size: 11px;
    color: var(--dim);
    display: inline-flex;
    gap: 4px;
    align-items: center;
  }
  .bulk button {
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    color: var(--dim);
    cursor: pointer;
  }
  .bulk button:hover,
  .bulk button.on {
    color: var(--accent);
  }
  .mr {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 7px 10px;
    border-radius: 6px;
    font-size: 13px;
    flex: none;
  }
  .mr:nth-child(even) {
    background: color-mix(in srgb, var(--sheet) 55%, transparent);
  }
  .cb {
    width: 15px;
    height: 15px;
    padding: 0;
    border: 1.5px solid var(--line2);
    border-radius: 4px;
    background: var(--paper);
    color: var(--paper);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    cursor: pointer;
  }
  .cb.on {
    background: var(--accent);
    border-color: var(--accent);
  }
  .cb :global(.ns-ico) {
    stroke-width: 2.2;
  }
  .cb:focus-visible {
    outline: 1px solid var(--accent);
    outline-offset: 1px;
  }
  .mr .id {
    font-family: var(--mono);
    font-size: 12px;
    color: var(--ink2);
    flex: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mr.on .id {
    color: var(--ink);
  }
  .dflt {
    font-size: 10px;
    padding: 0 6px;
  }
  .rel {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    font-size: 11px;
    color: var(--dim);
    cursor: pointer;
    white-space: nowrap;
  }
  .rel:hover,
  .rel.open {
    color: var(--accent);
  }
  .cx {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
    width: 44px;
    text-align: right;
    flex: none;
  }
  .mr.snap {
    margin-left: 16px;
    padding-left: 34px;
    border-left: 2px solid var(--line);
    border-radius: 0;
  }
  .mr.snap .id {
    font-size: 11.5px;
  }
  .add {
    padding-top: 10px;
    border-top: 1px solid var(--line);
    flex: none;
  }
  .add input {
    flex: 0 1 320px;
  }

  /* The demoted key row, once a key exists (blocker 032). */
  .keyrow {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--paper);
    font-size: 12.5px;
    color: var(--ink2);
    flex: none;
    flex-wrap: wrap;
  }
  /* Item 1122: was `.lk`, which app.css's AskLock rule (absolute, no
     pointer events) also matched — the links drew over the pill and could
     not be clicked. Wraps as a unit under the pill when the pane is narrow. */
  .keyrow .key-acts {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
    margin-left: auto;
  }
  .ns-link.danger {
    color: var(--failed);
  }
  .ns-link:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .hint {
    color: var(--dim);
    font-size: 12px;
    line-height: 1.4;
  }
  .error {
    color: var(--error);
    background: var(--failed-soft);
    border: 1px solid rgba(246, 109, 124, 0.3);
    border-radius: 8px;
    padding: 6px 10px;
    font-size: 12px;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .error.inline {
    flex-basis: 100%;
  }

  /* The palette swatches. Each button carries its own `data-palette`, so
     the token blocks in app.css colour the preview the way they would colour
     the app — the swatch is the palette, not a picture of it. */
  .swatches {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.7rem;
  }
  .swatch {
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    padding: 0.5rem;
    background: transparent;
    border: 1px solid var(--border);
    border-radius: 10px;
    cursor: pointer;
    text-align: left;
    color: var(--text);
    font: inherit;
  }
  .swatch:hover {
    border-color: var(--dim);
  }
  .swatch.on {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .swatch-paper {
    display: block;
    height: 84px;
    border-radius: 6px;
    background: var(--paper);
    border: 1px solid var(--line);
    padding: 12px;
  }
  .swatch-sheet {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 100%;
    border-radius: 5px;
    background: var(--sheet);
    border: 1px solid var(--line2);
    padding: 0 14px;
  }
  .swatch-title {
    font-family: var(--serif);
    font-size: 26px;
    color: var(--ink);
  }
  .swatch-accent {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--accent);
  }
  .swatch-name {
    font-size: 0.8rem;
    color: var(--dim);
  }
  .swatch-name b {
    color: var(--text);
    font-weight: 600;
    margin-right: 0.3rem;
  }
  /* The transcript-type rows: label, then a segmented control in the
     NightshiftHeader's shape; the face buttons wear their own face. */
  .type-rows {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .type-row {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .type-label {
    width: 44px;
    font-size: 12.5px;
    color: var(--dim);
  }
  .seg {
    display: inline-flex;
    border: 1px solid var(--line2);
    border-radius: 8px;
    padding: 2px;
    background: var(--well);
  }
  .seg button {
    padding: 5px 14px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--ink2);
    font-size: 13.5px;
    font-weight: 500;
    font-family: var(--sans);
    cursor: pointer;
  }
  .seg button:hover {
    color: var(--ink);
  }
  .seg button.on {
    background: var(--accent);
    color: var(--paper);
  }
  /* Appearance → Animations (backlog 395): one card per look, each with a
     sample stage — a thinking block over a stand-in composer, the streak's
     launch point — and a Preview. Two columns, like the palette swatches. */
  .anims {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.7rem;
  }
  .anim {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 0.55rem;
    padding: 0.6rem;
    border: 1px solid var(--border);
    border-radius: 10px;
  }
  /* Backlog 412: the whole card picks, not only its name and blurb — the
     pick's ::after stretches over the stage and the foot; Preview sits above it. */
  /* Item 411: each Stop shape ~~drawn small~~ in its own choice — since item 716
     part 4 the composer's real Stop (src/composerControls.css draws it; the
     stop-swatch drawing and its rules are gone), at its real size. */
  .stop-pv {
    display: inline-flex;
    align-items: center;
    margin-right: 8px;
  }
  /* Item 576 (his "labels are kinda screwed up here", 2026-11-10): the
     swatch sat on the text's baseline nudged by `vertical-align: -3px`,
     so each name rode ~5 px above its icon — under Filament IV and Classic
     alike (measured: label centre 4.88 px / 5.06 px above the icon's). A
     bug, so fixed under both: the choice is a flex row centring both. */
  .seg button.stop-choice {
    display: inline-flex;
    align-items: center;
    /* Item 716 part 4: the real Stop is 32 px high (Classic ~31), past Jarvis's 30-px choice;
       the choice grows round it, a 4-px margin on three sides. */
    height: auto;
    padding: 4px 13px 4px 4px;
  }
  .anim-pick::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
  }
  .anim-foot .ns-btn {
    position: relative;
    z-index: 1;
  }
  .anim:hover {
    border-color: var(--dim);
  }
  /* Item 719: the card itself picks (settings/wholeCard.ts), so all of it says so. */
  .anim {
    cursor: pointer;
  }
  .anim.on {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  /* The pick grows, so the two stages and Previews line up whatever the blurbs' lengths. */
  .anim-pick {
    flex: 1;
    display: flex;
    flex-direction: column;
    justify-content: flex-start;
    gap: 0.25rem;
    padding: 0;
    background: transparent;
    border: none;
    text-align: left;
    color: var(--text);
    font: inherit;
    cursor: pointer;
  }
  .anim-name {
    font-size: 0.85rem;
  }
  .anim-name b {
    font-weight: 600;
    margin-right: 0.3rem;
  }
  .anim-blurb {
    font-size: 12px;
    line-height: 1.4;
    color: var(--dim);
  }
  .anim-stage {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 34px;
    padding: 12px 12px 10px;
    border-radius: 6px;
    background: var(--sheet);
    border: 1px solid var(--line);
  }
  /* Item 716 part 5: ~~.anim-block / .anim-label / .anim-text, the stand-in block~~ — the stage
     holds the real reply's thinking block now (ThinkingArrivalSample), clipped to it. */
  .arr-host {
    min-height: 0;
  }
  .anim-composer {
    height: 22px;
    border-radius: 7px;
    border: 1px solid var(--line2);
    background: var(--well);
  }
  .anim-foot {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .anim-on {
    font-size: 11.5px;
    color: var(--accent);
  }
  .anims.three {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  /* The rewind and delete samples: a small thread (one reply, his message,
     the reply under it) in a scroll box over a stand-in composer — the
     shape messageMotion.ts lays its copy over. */
  .msg-stage {
    gap: 10px;
  }
  /* Item 610: the Thinking motion inside the Thinking block card — a
     sub-heading under the arrival choices, then three stages, each the real
     reply running its motion (StepMotionPreview), clipped to the stage. */
  .motion-sub {
    flex-direction: column;
    gap: 8px;
    margin-top: 10px;
  }
  .sub-h {
    font: 500 10px var(--mono);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--dim);
  }
  /* A trace row needs ~240 px to read ("01 ■ Thinking" and its thread), so
     at a narrow pane (150 % zoom) the three fall to two columns, then one. */
  .anims.three.motion-picks {
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
  }
  .motion-stage {
    gap: 0;
    height: 104px;
    padding: 8px 10px;
    overflow: hidden;
    justify-content: flex-start;
  }
  .mini-view {
    height: 112px;
    overflow: hidden;
    background: var(--sheet);
  }
  .mini-inner {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .mini-reply {
    font-size: 11.5px;
    color: var(--ink2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mini-turn {
    display: flex;
    justify-content: flex-end;
  }
  .mini-bubble {
    max-width: 85%;
    padding: 6px 10px;
    border-radius: 12px;
    font-size: 11.5px;
    line-height: 1.35;
    color: var(--ink);
    background: color-mix(in srgb, var(--sheet) 88%, var(--ink));
  }
  .mini-bubble.gone {
    color: var(--dim);
    font-style: italic;
    background: transparent;
    border: 1px dashed var(--line2);
  }
  .mini-rewound {
    align-self: center;
    font-size: 11px;
    color: var(--dim);
  }
  .mini-box {
    display: flex;
    align-items: center;
    padding: 0 8px;
    font-size: 11.5px;
    color: var(--ink);
  }
  .mini-typed {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* Item 878: the keep-warm hold rule. */
  .hold-rule {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 13px;
  }
  .hold-rule p {
    margin: 0;
  }
  .hold-rule select {
    font: inherit;
  }
  .hold-overtake {
    color: var(--accent, inherit);
    font-weight: 600;
  }
  /* Item 766 part 2: the Bitwarden always rules. */
  .bw-rules {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .bw-rules li {
    display: flex;
    align-items: center;
    gap: 8px;
    justify-content: space-between;
    font-size: 13px;
  }
  .bw-rules code {
    font-family: var(--mono);
    font-size: 12px;
  }
  /* Backlog 291: the default subagent rules box. */
  .rules-default {
    width: 100%;
    box-sizing: border-box;
    resize: vertical;
    background: var(--paper);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 6px 8px;
    font-size: 12.5px;
    line-height: 1.4;
    font-family: inherit;
  }

  /* Settings → Subscription, grouped (nightshift backlog 546): the filter,
     the number fields beside their labels, the edited/built-in tags. */
  .sub-pane {
    gap: 10px;
  }
  .sub-filter {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    height: 34px;
    border: 1px solid var(--line2);
    border-radius: var(--r2, 8px);
    background: var(--term);
    color: var(--dim);
    flex: none;
    margin: 2px 0 6px;
  }
  .sub-filter:focus-within {
    border-color: var(--accent);
  }
  .sub-filter input {
    all: unset;
    flex: 1;
    min-width: 0;
    font-size: 13px;
    color: var(--ink);
  }
  .sub-filter input::placeholder {
    color: var(--dim);
  }
  .sub-count {
    font-family: var(--mono);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .sub-clear {
    all: unset;
    display: inline-flex;
    cursor: pointer;
    padding: 4px;
    border-radius: 4px;
  }
  .sub-clear:hover {
    color: var(--ink);
    background: var(--well);
  }
  .sub-num {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    font-size: 12.5px;
    color: var(--ink2);
  }
  .sub-num input {
    width: 4.2rem;
    font-family: var(--mono);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    background: var(--term);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 4px 6px;
    text-align: right;
  }
  .sub-num input:focus {
    outline: none;
    border-color: var(--accent);
  }
  /* Item 1246: Settings → Tuning. */
  .sub-num input:disabled {
    opacity: 0.55;
  }
  .tune-model input {
    width: 13rem;
    text-align: left;
  }
  .tune-def {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
  }
  .tune-err {
    color: var(--error);
    margin: 0;
  }
  .sub-tag {
    font-family: var(--mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
    border: 1px solid var(--line2);
    border-radius: 4px;
    padding: 1px 5px;
  }
  .sub-val {
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--ink2);
  }
  .sub-mono {
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    margin-left: 4px;
  }
  .sub-actions {
    display: flex;
    justify-content: flex-end;
  }

  /* Item 618b: the Composer row previews — a small box with an Attach, a
     model picker, a lit Council and two switches, wearing the real rules
     (src/composerRow.css keys on the preview's own data-composer-row).
     Only the bases those rules build on are drawn here (in Composer they
     are Composer's own), at :where specificity so the real rules win; spans,
     not buttons, inside the pick button. Kept above stage 7's section: the
     card is f4-only, so Classic never draws these. */
  .crow-pv {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: auto;
    padding: 12px 10px 4px;
    border-radius: var(--r2);
    /* A strip of the dot ground behind, so the glass has something to show. */
    background: radial-gradient(circle, color-mix(in srgb, var(--ink) 12%, transparent) 1px, transparent 1.4px) 0 0 / 10px 10px, var(--paper);
    /* Item 716: ~~pointer-events: none~~ — the pointer reaches the controls, so their hover runs;
       a click still lands on the card's pick (it bubbles to the button). */
  }
  .crow-pv .card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 9px 10px 8px;
    background: var(--raised);
    border: 1px solid var(--line2);
    border-radius: var(--r2);
    box-shadow: 0 6px 16px rgba(0, 0, 0, 0.3);
  }
  :global(:where(.crow-pv) .pv-text) {
    font-size: 12px;
    color: var(--dim);
  }
  :global(:where(.crow-pv) .row) {
    display: flex;
    align-items: center;
    gap: 6px;
    /* Item 716: as the composer's row does when narrow, what does not fit drops to a second line. */
    flex-wrap: wrap;
  }
  /* Item 716: the controls are drawn at their real size, so each choice takes the pane's width
     (two to a row, the row ran ~66 px past a 333-px card — measured in the wave D harness). */
  /* Item 716: the Reply text demo's stage holds just the sample reply. */
  .anim-stage.rl-stage {
    gap: 0;
    padding: 0;
    background: none;
    border: 0;
  }
  .pick2.crow-picks {
    grid-template-columns: minmax(0, 1fr);
  }
  :global(:where(.crow-pv) .pv-gap) {
    flex: 1;
  }
  :global(:where(.crow-pv) .bottom-row) {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  /* Item 716: Attach, the picker, Council, Send and the switches are the composer's own now
     (src/composerControls.css); ~~their stand-ins here (pick-btn, pick-dot, pv-send, the
     switch)~~ are gone. Send's ▾ keeps ScheduleMenu's split-half base, which lives in that
     component (its .sched-caret rule, verbatim). */
  .crow-pv .sched-caret {
    padding: 6px 7px;
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
    border-left: 1px solid rgba(0, 0, 0, 0.18);
    margin-left: -1px;
  }
  /* Item 808: the Mac's own stores, in the reach card. */
  .src-lead {
    margin: 0 0 4px;
  }
  .src-step {
    color: var(--accent);
  }
  .src-allow {
    flex: none;
  }
  .reach-row.asked {
    background: color-mix(in srgb, var(--accent) 9%, transparent);
    border-radius: 6px;
  }
  /* Item 804: what Home can reach. */
  .reach-when {
    font-size: 12px;
    color: var(--dim);
  }
  .reach-bad {
    color: var(--accent);
  }
  .reach-group {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .reach-title {
    font-family: var(--mono);
    font-size: 10.5px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
    padding-bottom: 2px;
  }
  .reach-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 0;
    border-top: 1px solid var(--line);
    min-width: 0;
  }
  .reach-row.off .reach-name {
    color: var(--dim);
  }
  .reach-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--line2);
  }
  .reach-dot.ok {
    background: var(--done);
  }
  .reach-dot.warn {
    background: var(--accent);
  }
  .reach-main {
    flex: 1 1 auto;
    min-width: 0;
  }
  .reach-name {
    font-size: 13.5px;
    overflow-wrap: anywhere;
  }
  .reach-note {
    font-size: 12px;
    color: var(--dim);
    overflow-wrap: anywhere;
  }
  .reach-row .sub-tag {
    flex: none;
    white-space: nowrap;
  }
  .reach-switch {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--dim);
    min-width: 3.2rem;
  }
  @media (max-width: 560px) {
    .reach-row {
      flex-wrap: wrap;
    }
    .reach-main {
      flex-basis: calc(100% - 20px);
    }
  }
  /* Item 763: Home's brief editor. */
  /* Item 800: the saved-prompts pane. */
  .sp-label {
    display: block;
    font-size: 12px;
    color: var(--dim);
    margin: 8px 0 2px;
  }
  .sp-name {
    font-family: var(--mono);
    font-size: 13px;
    padding: 5px 8px;
    width: 16em;
    box-sizing: border-box;
  }
  .sp-blanks {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-bottom: 6px;
  }
  .sp-auto {
    color: var(--accent);
    border-color: var(--accent);
  }
  .sp-bad {
    color: var(--red, #c0392b);
  }
  .sp-row {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    padding: 8px 0;
    border-top: 1px solid var(--line2);
  }
  .sp-row:first-of-type {
    border-top: 0;
  }
  .sp-main {
    flex: 1;
    min-width: 0;
  }
  .sp-title {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    align-items: center;
  }
  .sp-preview {
    font-size: 12.5px;
    color: var(--dim);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    margin-top: 2px;
    max-height: 4.5em;
    overflow: hidden;
  }
  .sp-acts {
    display: flex;
    gap: 4px;
    flex-shrink: 0;
  }
  .sp-link {
    background: none;
    border: 0;
    padding: 0;
    margin-top: 4px;
    color: var(--accent);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .sp-version {
    display: grid;
    grid-template-columns: auto 1fr auto;
    gap: 8px;
    align-items: start;
    margin-top: 4px;
    padding-left: 8px;
    border-left: 2px solid var(--line2);
  }
  .sp-when {
    font-size: 11.5px;
    color: var(--dim);
    white-space: nowrap;
  }
  .home-brief {
    width: 100%;
    box-sizing: border-box;
    margin: 6px 0 8px;
    padding: 8px 10px;
    font: inherit;
    font-size: 13.5px;
    line-height: 1.5;
    resize: vertical;
  }

  /* ---- Filament IV, stage 7 (item 571; 521 report §2 and §5,
     f4-settings-*.png). Every rule below is behind the layout gate
     (`:where()`, zero specificity), so Classic draws exactly as before;
     the two base rules hide what only Filament IV shows. Ruled mono
     capitals for group and section titles, the selected row's accent bar,
     light page titles, sections without boxes, choices as cards, the
     Usage dials. ---- */
  .f4-only,
  .done4 {
    display: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .f4-only {
    display: flex;
  }
  :global(:where(:root:not([data-layout="classic"]))) .modal {
    background: var(--raised);
    border-color: var(--line2);
    border-radius: 10px;
    grid-template-columns: 15rem 1fr;
  }
  :global(:where(:root:not([data-layout="classic"]))) .nav {
    background: color-mix(in srgb, var(--sheet) 55%, var(--raised));
    padding: 22px 12px 14px;
    gap: 1px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .nav-h {
    font-family: var(--sans);
    font-weight: 300;
    font-size: 24px;
    letter-spacing: 0;
    padding: 0 10px 12px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .nav-title {
    justify-content: flex-start;
    gap: 8px;
    padding: 16px 10px 6px;
    font: 500 10px var(--mono);
    letter-spacing: 0.14em;
    color: var(--ink2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .nav-title::after {
    content: "";
    order: 1;
    flex: 1;
    height: 1px;
    background: var(--line2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .nav-title :global(.kbd) {
    order: 2;
    letter-spacing: 0;
    font-family: var(--mono);
  }
  :global(:where(:root:not([data-layout="classic"]))) .nav-item {
    position: relative;
    font-size: 14px;
    padding: 7px 10px 7px 12px;
    border-radius: var(--r1);
    color: var(--ink2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .nav-item:hover {
    background: color-mix(in srgb, var(--well) 60%, transparent);
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .nav-item.active {
    background: var(--well);
    box-shadow: none;
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .nav-item.active::before {
    content: "";
    position: absolute;
    left: 0;
    top: 6px;
    bottom: 6px;
    width: 3px;
    border-radius: 2px;
    background: var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .st {
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
  }
  :global(:where(:root:not([data-layout="classic"]))) .dot {
    opacity: 0.45;
  }
  :global(:where(:root:not([data-layout="classic"]))) .dot.ok,
  :global(:where(:root:not([data-layout="classic"]))) .dot.env {
    opacity: 1;
  }
  :global(:where(:root:not([data-layout="classic"]))) .nav-foot {
    padding: 8px 10px 0;
    font-family: var(--mono);
    font-size: 10.5px;
  }

  :global(:where(:root:not([data-layout="classic"]))) .pane {
    padding: 26px 34px 30px;
    gap: 16px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .pane-head {
    align-items: center;
  }
  :global(:where(:root:not([data-layout="classic"]))) .pane-title {
    font-family: var(--sans);
    font-weight: 300;
    font-size: 30px;
    line-height: 1.15;
    letter-spacing: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .slug {
    align-self: center;
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }
  :global(:where(:root:not([data-layout="classic"]))) .close {
    width: auto;
    height: 28px;
    padding: 0 10px;
    gap: 8px;
    border: 1px solid var(--line2);
    border-radius: var(--r1);
    background: var(--well);
    color: var(--ink);
    font: 500 13px var(--sans);
  }
  :global(:where(:root:not([data-layout="classic"]))) .close:hover {
    background: var(--well2);
    border-color: var(--line2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .close > :global(svg) {
    display: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .done4 {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .done4 kbd {
    font: 400 11px var(--mono);
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]))) .note {
    color: var(--ink2);
    font-size: 13.5px;
    line-height: 1.5;
  }
  :global(:where(:root:not([data-layout="classic"]))) .note.small {
    color: var(--dim);
    font-size: 12.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .pane-head + .note {
    font-size: 14.5px;
    margin-top: -4px;
  }

  /* Sections: no box; the title is a ruled mono capital (`.ns-cap`'s grammar). */
  :global(:where(:root:not([data-layout="classic"]))) .card {
    background: none;
    border: none;
    border-radius: 0;
    padding: 0;
    margin-top: 8px;
    gap: 12px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .card .ch .t {
    flex: 1 1 auto;
    gap: 8px;
    font: 500 10.5px var(--mono);
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--ink2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .card .ch .t::after {
    content: "";
    flex: 1;
    height: 1px;
    min-width: 24px;
    background: var(--line2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .key-status {
    color: var(--ink);
    font-size: 13.5px;
    line-height: 1.5;
  }

  /* Controls: wells with a line2 edge, r1 corners; the on choice amber. */
  :global(:where(:root:not([data-layout="classic"]))) input[type="text"],
  :global(:where(:root:not([data-layout="classic"]))) .kf input[type="password"],
  :global(:where(:root:not([data-layout="classic"]))) select,
  :global(:where(:root:not([data-layout="classic"]))) textarea {
    background: var(--term);
    border: 1px solid var(--line2);
    border-radius: var(--r1);
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .sub-filter input,
  :global(:where(:root:not([data-layout="classic"]))) .set-search input {
    background: none;
    border: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) select {
    background: var(--well);
    height: 30px;
    padding: 0 8px;
    font-size: 13px;
  }
  :global(:where(:root:not([data-layout="classic"]))) input:focus,
  :global(:where(:root:not([data-layout="classic"]))) select:focus,
  :global(:where(:root:not([data-layout="classic"]))) textarea:focus {
    border-color: var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .seg {
    gap: 4px;
    padding: 0;
    border: none;
    background: none;
    border-radius: 0;
    flex-wrap: wrap;
  }
  :global(:where(:root:not([data-layout="classic"]))) .seg button {
    height: 30px;
    padding: 0 13px;
    border: 1px solid var(--line2);
    border-radius: var(--r1);
    background: var(--well);
    color: var(--ink2);
    font-size: 13px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .seg button:hover {
    background: var(--well2);
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .seg button.on {
    background: var(--accent-soft);
    border-color: var(--accent);
    color: var(--ink);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .type-rows {
    gap: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .type-row {
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
  }
  :global(:where(:root:not([data-layout="classic"]))) .type-row:last-child {
    border-bottom: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .type-label {
    color: var(--ink);
    font-size: 14px;
  }
  /* A plain checkbox row reads as a switch, as in the mockup's Details rows:
     the same input (keyboard, label click, disabled) drawn as a track and knob. */
  :global(:where(:root:not([data-layout="classic"]))) .dream-auto {
    justify-content: space-between;
    flex-direction: row-reverse;
    gap: 16px;
    padding: 9px 0;
    border-bottom: 1px solid var(--line);
    font-size: 14px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .dream-auto > span {
    flex: 1;
    min-width: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .dream-auto > input[type="checkbox"] {
    appearance: none;
    -webkit-appearance: none;
    flex: none;
    margin: 0;
    width: 34px;
    height: 20px;
    border-radius: 10px;
    background: var(--well2);
    border: 1px solid var(--line2);
    position: relative;
    cursor: pointer;
    transition: background-color 120ms;
  }
  :global(:where(:root:not([data-layout="classic"]))) .dream-auto > input[type="checkbox"]::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: var(--dim);
    transition: left 120ms, background-color 120ms;
  }
  :global(:where(:root:not([data-layout="classic"]))) .dream-auto > input[type="checkbox"]:checked {
    background: var(--accent);
    border-color: var(--accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .dream-auto > input[type="checkbox"]:checked::after {
    left: 17px;
    background: var(--on-accent);
  }
  :global(:where(:root:not([data-layout="classic"]))) .dream-auto > input[type="checkbox"]:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .dream-auto > input[type="checkbox"]:disabled {
    opacity: 0.45;
    cursor: default;
  }
  :global(:where(:root:not([data-layout="classic"]))) .sw:checked::after {
    background: var(--on-accent);
    box-shadow: none;
  }

  /* Tables and lists: one bordered box (r2), a header row, ruled rows. */
  :global(:where(:root:not([data-layout="classic"]))) .usage-table {
    border: 1px solid var(--line2);
    border-radius: var(--r2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .usage-table th,
  :global(:where(:root:not([data-layout="classic"]))) .usage-table td {
    padding: 9px 12px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .usage-table th {
    background: color-mix(in srgb, var(--well) 50%, transparent);
    color: var(--ink2);
    font-family: var(--sans);
    font-size: 12.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .usage-table tbody tr:last-child td {
    border-bottom: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .usage-bar {
    background: var(--well);
  }
  :global(:where(:root:not([data-layout="classic"]))) .mrows,
  :global(:where(:root:not([data-layout="classic"]))) .mfiles {
    border: 1px solid var(--line2);
    border-radius: var(--r2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .mr {
    border-radius: 0;
    padding: 9px 12px;
    font-size: 13.5px;
    border-bottom: 1px solid var(--line);
  }
  :global(:where(:root:not([data-layout="classic"]))) .mr:nth-child(even) {
    background: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .cb {
    width: 16px;
    height: 16px;
    border-radius: 4px;
    background: var(--term);
  }

  /* Palette swatches (the four classic palettes, A = Filament IV). */
  :global(:where(:root:not([data-layout="classic"]))) .swatch {
    border-color: var(--line2);
    border-radius: var(--r2);
    background: var(--raised);
  }
  :global(:where(:root:not([data-layout="classic"]))) .swatch.on {
    box-shadow: inset 0 0 0 1px var(--accent);
  }

  /* Appearance: the accent and light choices as cards (f4-settings-appearance.png). */
  .pick3,
  .pick2 {
    display: grid;
    gap: 12px;
  }
  .pick3 {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .pick2 {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .pick {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 14px 16px 16px;
    border: 1px solid var(--line2);
    border-radius: var(--r2);
    background: transparent;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .pick:hover {
    background: color-mix(in srgb, var(--well) 40%, transparent);
  }
  .pick.on {
    border-color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .pick:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .pick-h {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 15px;
    font-weight: 500;
  }
  .radio {
    flex: none;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    border: 1.5px solid var(--dim);
    box-sizing: border-box;
  }
  .pick.on .radio {
    border: 4px solid var(--accent);
    background: var(--on-accent);
  }
  .pick-n {
    font-size: 13.5px;
    line-height: 1.45;
    color: var(--ink2);
  }
  .pick-sw {
    display: grid;
    grid-template-columns: 3fr 1fr 1fr;
    gap: 6px;
    margin-top: auto;
    padding-top: 4px;
  }
  .pick-sw i {
    height: 30px;
    border-radius: 3px;
  }
  .pick-sw i.sig {
    background: var(--signal);
  }
  .pick-sw i.ctl {
    background: var(--well);
  }
  .u4-l {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 15px;
    color: var(--ink);
  }
  .u4-l small {
    font-size: 13px;
    line-height: 1.45;
    color: var(--ink2);
  }

  /* Usage (f4-settings-usage.png): the two windows as dials, their rows beside. */
  .u4 {
    display: flex;
    align-items: center;
    gap: 28px;
    flex-wrap: wrap;
    flex: none;
  }
  .u4-dials {
    display: flex;
    gap: 18px;
    flex: none;
  }
  .u4-dials :global(.dial .n) {
    font-size: 30px;
    font-weight: 400;
  }
  .u4-dials :global(.dial .u) {
    font-size: 11.5px;
  }
  .u4-rows {
    flex: 1 1 16rem;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .u4-row {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 11px 0;
    border-bottom: 1px solid var(--line);
  }
  .u4-row:last-child {
    border-bottom: none;
  }
  .u4-row > b {
    flex: none;
    font: 600 16px var(--sans);
    font-variant-numeric: tabular-nums;
    color: var(--ink);
  }
  .u4-week {
    display: flex;
    height: 28px;
    border-radius: 3px;
    background: var(--well);
    overflow: hidden;
  }
  .u4-seg {
    display: block;
    height: 100%;
  }
  .u4-seg.claude_code {
    background: var(--accent);
  }
  .u4-seg.chat {
    background: var(--signal);
  }
  .u4-seg.cowork {
    background: var(--done);
  }
  .u4-seg.other {
    background: var(--dim);
  }
  .u4-scale {
    display: flex;
    justify-content: space-between;
    margin-top: -6px;
    font: 400 10.5px var(--mono);
    color: var(--dim);
  }
  .u4-legend {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 18px;
    font-size: 13.5px;
    color: var(--ink);
  }
  .u4-legend > span {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }
  .u4-legend i.u4-seg {
    width: 10px;
    height: 10px;
    border-radius: 2px;
  }
  .u4-legend .u4-all {
    color: var(--ink2);
    margin-left: auto;
  }
  @media (prefers-reduced-motion: reduce) {
    :global(:where(:root:not([data-layout="classic"]))) .dream-auto > input[type="checkbox"],
    :global(:where(:root:not([data-layout="classic"]))) .dream-auto > input[type="checkbox"]::after {
      transition: none;
    }
  }
  /* ==== Item 629/630 (agent C, wave 5): Appearance's own choices. ==== */
  /* Accent under B/C/D: the choices rest, the note says why. */
  :global(:where(:root:not([data-layout="classic"]))) .pick3.rests .pick {
    opacity: 0.45;
    cursor: default;
  }
  /* Motion colour: a dot of the colour each option is, on this palette. */
  :global(:where(:root:not([data-layout="classic"]))) .ink-dot {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin-right: 7px;
    border-radius: 50%;
    vertical-align: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ink-dot.live {
    background: var(--signal);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ink-dot.accent {
    background: var(--accent);
  }
  /* ==== end item 629/630 ==== */
</style>
