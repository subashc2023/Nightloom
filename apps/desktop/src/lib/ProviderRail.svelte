<script lang="ts">
  import SavedLoginsPanel from "./SavedLoginsPanel.svelte";
  import Dropdown from "./Dropdown.svelte";
  import { isHome } from "./home";
  import { engineCard, codexModelLabel, geminiEngineCard } from "./pickerGroups";
  import { gemini, geminiModelLabel, refreshGemini } from "./geminiState.svelte";
  import { codex, refreshCodex } from "./codexState.svelte";
  import { chatHasMessages, openAccounts, pickModelOn } from "./crossSwitch.svelte";
  import { offReason } from "./engineCaps";
  import { tip } from "./tip";
  import { tick } from "svelte";
  import { MODEL_OTHER } from "./railEvents";
  import {
    app,
    bornKind,
    chatAgentSession,
    chatKind,
    currentModelId,
    declaredKind,
    KIND_LINES,
    kindLabel,
    kindSwitchCost,
    kindWorkspace,
    scheduleApply,
    loadContextLimits,
    openModelInstructions,
    pickerModels,
    providerPills,
    switchChatKind,
    chatFolders,
    setChatFolders,
    setProjectFolders,
    useEngine,
    usable,
    usePrompt,
    subagentRules,
    setOpenChatRules,
    useDefaultRules,
  } from "./state.svelte";
  import { hasOwnRules, limitsSummary, rulesFor } from "./subagentRules";
  import * as api from "./api";
  import { PLAYWRIGHT_CHANGED } from "./playwright";
  import { openBrowserTab, phase as browserPhase } from "./claudeBrowser.svelte";
  import { launch } from "./launch.svelte";
  import { fmtTokens } from "./tokens";
  import { connectorLabel, connectorNames, setConnectorAllowed } from "./connectors";
  import {
    MODEL_KEYS,
    SUBAGENT_MODELS,
    SUBAGENT_MODEL_LABELS,
    HELPER_MODEL_TABLE,
    switchOf,
    formatWindow,
    modelsFor,
    providerLabel,
    sanitizeThinking,
    thinkingSupport,
  } from "./catalog";
  import { effortDefaultLabel, effortModel } from "./effortDefaults";
  import { modelList } from "./modelList.svelte";
  import Hint from "./Hint.svelte";
  import Icon from "./Icon.svelte";
  import Kbd from "./Kbd.svelte";
  import { cli } from "./cliUpdate.svelte";
  import { modelSeen } from "./modelSeen.svelte";
  import { aliasView, currentCliVersion, displayName, familyRows, newestModels, otherOnRows } from "./modelSeen";
  import { isMac } from "./platform";
  import { viewGet, viewSet } from "./viewState";
  import { layout } from "./layout.svelte";
  import { tildePath } from "./newChatPage";
  import type { Aside } from "./state.svelte";
  import { scheduleAsideSave } from "./asides.svelte";
  import { chatLabel } from "./chatLabel";

  /**
   * The Model pane of the popover, redesigned 2026-09-13 (nightshift
   * surface-redesign-2026-09-13, canvas rows 3 and 6; blocker 031). The
   * knobs are the ones the rail always had — every handler below predates
   * the redesign — laid out so the two questions Swaraag asked answer
   * themselves: the engine is two cards that each say who is billed, and
   * every switch carries a `?` with the sentence that used to be its
   * tooltip. Provider is a row of pills, Model a radio list with each id's
   * ⌘⇧ key and context window, Thinking a segmented control.
   */

  const agentMode = $derived(app.draft.engine === "claude-code");
  /** Item 1120: the third engine — a ChatGPT plan through the Codex CLI.
   *  `apiMode` is the Provider engine alone (it was "not the agent's"). */
  const codexMode = $derived(app.draft.engine === "codex");
  const apiMode = $derived(app.draft.engine === "provider");
  /** Item 1125: the fourth engine — a Google AI Pro plan through the Antigravity CLI. */
  const geminiMode = $derived(app.draft.engine === "gemini");
  $effect(() => {
    void refreshCodex();
    void refreshGemini();
  });
  const geminiCard = $derived(
    geminiEngineCard({ status: gemini.status, engine: app.draft.engine, hasMessages: chatHasMessages(), inHome: isHome(app.project) }),
  );
  /** What a Gemini chat does not have in this build, each with its line. */
  const geminiOff = $derived(
    (["rewindFiles", "fork", "compact", "handOff", "subagents", "council", "keepWarm", "cacheChip"] as const)
      .map((k) => offReason("gemini", k))
      .filter((line): line is string => !!line),
  );
  const codexCard = $derived(
    engineCard({ status: codex.status, models: codex.models, engine: app.draft.engine, hasMessages: chatHasMessages(), inHome: isHome(app.project) }),
  );
  /** What a ChatGPT chat does not have in this build, each with its line. */
  const codexOff = $derived(
    // Item 1121's finish: only what is still off — wave 1 turned rewind, fork, edit, asides, compaction
    // and attachments on, and their `null` reasons keyed this list's rows twice (`each_key_duplicate`,
    // thrown the moment ChatGPT was picked, left the rail at "connecting…").
    (["rewind", "fork", "editResend", "asides", "compact", "handOff", "subagents", "attachments", "council"] as const)
      .map((k) => offReason("codex", k))
      .filter((line): line is string => !!line),
  );

  // Item 612 (his "this entire thing can be condensed"): the Filament tab
  // is the condensed one — one-line engine and kind, no status line or
  // billing card, the subagent knobs folded, the extra folders folded, the
  // binary in Settings, and two labelled groups that answer "which of these
  // does Nightloom manage, which are mine". Classic keeps today's rail.
  const compact = $derived(layout.value !== "classic");

  /*
   * Item 657 (his "the aside * subscription button doesn't do anything",
   * then "which on the normal chat is like the list of settings"): the same
   * card over an aside tab, from its "Aside · subscription" chip. What the
   * aside keeps on its own thread (backlog 283: `aside.model`,
   * `aside.effort`, sent with each question by `asideWire`) is picked here
   * and changes the aside only; the first pill, "the chat's", puts it back.
   * Everything else — engine, kind, approval, tools, folders, prompt,
   * subagents, fallback — is the chat's session's, which every aside forks
   * from: drawn with the chat's values, under a `fieldset disabled` and a
   * line saying whose they are. Null: the chat's card, as before.
   */
  let { aside = null, asideChat = null }: { aside?: Aside | null; asideChat?: string | null } = $props();
  /** Whether the chat-owned rows read the aside's own chat: `app.draft` is
   *  the open chat's, so for another chat's aside they are not drawn. */
  const asideChatOpen = $derived(!aside || asideChat === app.activeSessionId);
  const asideChatName = $derived.by(() => {
    if (!asideChat) return "the chat";
    const s = app.sessions.find((x) => x.id === asideChat);
    return chatLabel(s, asideChat.slice(0, 8));
  });
  function pickAside(field: "model" | "effort", v: string | null): void {
    const a = aside;
    if (!a) return;
    if (v === null) delete a[field];
    else a[field] = v;
    scheduleAsideSave();
  }
  /** Short names for the subagent-model segment; the long ones are its tips. */
  const SUB_SHORT: Record<string, string> = { choose: "Main picks", same: "Chat's model", sonnet: "Sonnet" };
  // The subagents fold (item 612), kept like the exact limits (item 495).
  let subOpen = $state(viewGet("rail.subagents", false));
  $effect(() => viewSet("rail.subagents", subOpen, false));
  /** The subagents fold's closed line: what is in force, in a few words. */
  const subSummary = $derived(
    [
      app.draft.approval && app.draft.agentAsk ? (app.draft.agentSubagentsAuto ? "run on auto" : "writes refused") : null,
      SUB_SHORT[app.draft.agentLimits.model] ?? app.draft.agentLimits.model,
      app.draft.agentForkMode ? "fork" : "start fresh",
    ]
      .filter(Boolean)
      .join(" · "),
  );
  // The extra folders fold (item 612); opens by itself while a refused
  // folder waits for a grant.
  let foldersOpen = $state(viewGet("rail.folders", false));
  $effect(() => viewSet("rail.folders", foldersOpen, false));

  // His subagent rules in words (nightshift backlog 291): the open chat's
  // text, or the Settings default while it has none of its own.
  const rulesText = $derived(rulesFor(subagentRules.store, app.activeSessionId));
  const rulesOwn = $derived(hasOwnRules(subagentRules.store, app.activeSessionId));
  /** *Use the default* asks first when it would drop typed text (§7). */
  let droppingRules = $state(false);
  // The exact limits fold open by themselves only when he opens them.
  // Item 495: kept past a chat switch and a relaunch.
  let exactOpen = $state(viewGet("rail.exact", false));
  $effect(() => viewSet("rail.exact", exactOpen, false));
  const agent = $derived(app.connection?.agent ?? null);
  // The open chat's own CLI session, off its log (backlog 159's label fix,
  // 2026-09-25): `agent.resume` is the chat that was open at connect time.
  // A chat not yet opened (a new chat) continues nothing.
  const chatResume = $derived(app.activeSessionId ? chatAgentSession(app.events) : null);

  /**
   * The last turn's plan window, phrased. This is the only figure in an
   * agent turn that is about what the turn actually spent — the dollar total
   * beside it is the CLI's estimate of what the same turn *would* have cost
   * on the API, which is worth showing precisely because it is the number
   * not being charged.
   */
  const plan = $derived.by(() => {
    const p = app.agentTurn?.plan;
    if (!p) return null;
    const window = p.rateLimitType ?? "plan";
    const status = p.status ?? "unknown";
    return `${window} window ${status}${p.isUsingOverage ? ", on overage" : ""}`;
  });

  // The current selection stays listed even if settings later hide it. The
  // same list `switchProvider` counts, so pill n and ⌘⇧n agree.
  const providers = $derived(providerPills());
  // The same list `switchModelAt` counts, so row n's cap is ⌘⇧n.
  const models = $derived(pickerModels());
  // ~~`app.busy || app.connecting`~~ — item 222 (2026-09-25): a connect no
  // longer greys the rail. A change made during one is kept and connected
  // when it settles (`scheduleApply`); a turn still locks it (backlog 214).
  const locked = $derived(app.busy);

  // Playwright, Claude's own browser (nightshift backlog 367): per chat, not
  // the rail's — on is the card's "Allow for this chat", off asks again on
  // the next call. Read from the chat's ask folder whenever the open chat
  // changes, and after the card's "Allow for this chat".
  let playwright = $state<{ installed: boolean; on: boolean } | null>(null);
  let playwrightTick = $state(0);
  $effect(() => {
    void playwrightTick;
    const chat = app.activeSessionId;
    // Item 1323b: ChatGPT and Gemini chats have the same browser and switch.
    if (!(agentMode || codexMode || geminiMode) || !chat) {
      playwright = null;
      return;
    }
    api
      .playwrightForChat(chat)
      .then((p) => {
        if (app.activeSessionId === chat) playwright = p;
      })
      .catch(() => (playwright = null));
  });
  $effect(() => {
    const bump = () => (playwrightTick += 1);
    window.addEventListener(PLAYWRIGHT_CHANGED, bump);
    return () => window.removeEventListener(PLAYWRIGHT_CHANGED, bump);
  });
  function togglePlaywright(on: boolean) {
    const chat = app.activeSessionId;
    if (!chat) return;
    void api.playwrightForChat(chat, on).then((p) => (playwright = p));
  }
  // What still waits for a connect to settle: the engine, the kind and the
  // folders, whose actions return early while one runs and so would drop
  // the click (item 222's report).
  const switching = $derived(app.busy || app.connecting);
  const thinking = $derived(thinkingSupport(app.draft.provider, app.draft.model));

  const apply = () => scheduleApply();

  // His claude.ai connectors (backlog 235): the ones the last init event
  // named, plus any still unticked, each with its own tick when the switch
  // is on.
  const connectors = $derived(connectorNames(app.agentInit, app.draft.agentClaudeAiBlocked));
  function toggleConnector(name: string, allowed: boolean) {
    app.draft.agentClaudeAiBlocked = setConnectorAllowed(app.draft.agentClaudeAiBlocked, name, allowed);
    apply();
  }

  function onProviderChange() {
    const sel = app.providers.find((p) => p.kind === app.draft.provider);
    const list = modelsFor(app.draft.provider, app.prefs, sel?.default_model ?? null);
    app.draft.model =
      sel?.default_model && list.includes(sel.default_model)
        ? sel.default_model
        : (list[0] ?? "");
    sanitizeThinking(app.draft);
    if (app.draft.model) apply();
  }

  function onModelChange() {
    sanitizeThinking(app.draft);
    apply();
  }

  function pickProvider(kind: string) {
    if (kind === app.draft.provider) return;
    app.draft.provider = kind;
    onProviderChange();
  }
  function pickModel(m: string) {
    if (m === app.draft.model) return;
    app.draft.model = m;
    onModelChange();
  }
  function pickThinking(v: string) {
    if (v === app.draft.thinkingMode) return;
    app.draft.thinkingMode = v;
    apply();
  }

  /** The approval segment on the Claude Code engine (backlogs 084, 085):
   *  four positions over three draft fields. Auto is the default, the two
   *  asking positions sit together, Off last. */
  type ApprovalPosition = "auto" | "ask" | "plan" | "off";
  const APPROVAL: { value: ApprovalPosition; label: string; title: string }[] = [
    { value: "auto", label: "Auto", title: "Claude Code's classifier decides each call (`auto`); the model's questions still ask you" },
    { value: "ask", label: "Ask", title: "Pauses on each write, command, question or plan; the transcript asks" },
    { value: "plan", label: "Plan", title: "Reads only, until you approve the plan on its card (`plan`)" },
    { value: "off", label: "Off", title: "Every call runs unasked (`bypassPermissions`)" },
  ];
  /** The line under the segment, one per position (the design's board 3b,
   *  2026-09-16 — "the line under the control changes with it"). Off's is
   *  the warning, drawn in the markup. */
  const APPROVAL_LINE: Record<ApprovalPosition, string> = {
    auto: "The CLI's classifier decides each call; what it can't approve is denied, not asked. The model's own questions still show their card.",
    ask: "Calls that change files, run commands or leave this machine wait for you — the card at the foot of the turn.",
    plan: "Reads only, then a plan for you to approve before anything is edited.",
    off: "Every call runs unasked, including bash.",
  };
  const approvalPosition = $derived<ApprovalPosition>(
    !app.draft.approval ? "off"
    : app.draft.agentPlan ? "plan"
    : app.draft.agentAsk ? "ask"
    : "auto",
  );
  function pickApproval(v: ApprovalPosition) {
    if (v === approvalPosition) return;
    app.draft.approval = v !== "off";
    app.draft.agentAsk = v === "ask" || v === "plan";
    app.draft.agentPlan = v === "plan";
    apply();
  }

  // The radio list past six rows gets a filter; the list itself is what
  // Settings switched on, in the picker's order.
  let modelFilter = $state("");
  const shownModels = $derived.by(() => {
    const q = modelFilter.trim().toLowerCase();
    return q ? models.filter((m) => m.toLowerCase().includes(q)) : models;
  });
  // Context windows for the rows, from the backend's table; blank when unknown.
  $effect(() => {
    if (!agentMode) void loadContextLimits(app.draft.provider, models);
  });
  const windows = $derived(app.contextLimits[app.draft.provider] ?? {});

  const mod = isMac ? "⌘" : "Ctrl+";
  const shift = isMac ? "⇧" : "Shift+";
  /**
   * The ⌘⇧ cap for a row: its number in the picker (2026-09-14, his second
   * look — "anthropic shouldn't be special": every provider's models are
   * numbered the same way; the letters are Claude Code's). Numbered in the
   * unfiltered list, so typing in the filter does not renumber the rows.
   */
  function keyFor(id: string): string | null {
    const i = models.indexOf(id);
    return i >= 0 && i < 9 ? `${mod}${shift}${i + 1}` : null;
  }
  /**
   * The Claude Code model as pills (review round 1, 2026-09-13): the CLI's
   * aliases, each with its ⌘⇧ key, and *other…* for a full id typed into
   * the field the pills replaced. The field stays for anything the pills
   * do not name, so nothing the old box accepted is refused.
   */
  // Item 272: the list Settings edits (`model-list.json`), not a constant.
  const AGENT_PILLS = $derived(modelList.models);
  // Item 511 (nightshift): each pill's number, learned from turns, as the
  // composer's menu shows it; known only once a turn on this CLI ran on it.
  const cliNow = $derived(currentCliVersion(cli.status?.installed, app.connection?.agent?.version));
  const pillSeen = (a: string) => aliasView(modelSeen.byAlias, a, cliNow);
  const pillNumber = (a: string) => {
    const id = pillSeen(a).current?.id;
    return id ? displayName(id).split(" ").slice(1).join(" ") : "";
  };
  let agentOther = $state(false);
  // Item 513: the composer's *other…* asks for the Id field, shown and focused.
  let agentIdEl = $state<HTMLInputElement | null>(null);
  $effect(() => {
    const show = () => {
      agentOther = true;
      void tick().then(() => agentIdEl?.focus());
    };
    window.addEventListener(MODEL_OTHER, show);
    return () => window.removeEventListener(MODEL_OTHER, show);
  });
  /*
   * Item 518: ~~one pill per alias (`fable 5.1`)~~ — one per family, as the
   * composer's menu (`familyRows`): `Fable 5.2`, picking the full id; the
   * alias's own pill only while the chat is on an alias older than the
   * newest. The list's entries only — the menu's extra newest rows for a
   * family the list leaves out are not pills here, as before.
   */
  const newestIds = $derived(newestModels(app.modelLists["anthropic"]));
  const railRows = $derived(
    familyRows(AGENT_PILLS, newestIds, modelSeen.byAlias, cliNow, app.draft.agentModel).filter((r) => r.kind !== "newest"),
  );
  /** Item 657: the same pills, on for the aside's own pick (none: "the chat's"). */
  const asideRailRows = $derived(
    aside ? familyRows(AGENT_PILLS, newestIds, modelSeen.byAlias, cliNow, aside.model ?? "").filter((r) => r.kind !== "newest") : [],
  );
  /** The family pills whose alias resolves to an older model, said under them. */
  const laggingNotes = $derived(railRows.filter((r) => r.kind === "family" && r.capAlias === null && !railRows.some((x) => x.key === `lagging:${r.key.slice(7)}`)));
  // ~~`AGENT_PILLS.includes(cur)`~~ — a pill is on (518: a full id can be).
  const agentIsAlias = $derived(!otherOnRows(app.draft.agentModel, railRows));
  const showAgentField = $derived(agentOther || (!agentIsAlias && app.draft.agentModel.trim() !== ""));
  function pickAgentModel(alias: string) {
    agentOther = false;
    if (alias === app.draft.agentModel) return;
    app.draft.agentModel = alias;
    apply();
  }
  /** The CLI's effort levels (backlog 076), as `claude --help` lists them,
   *  after *default* — the empty value, which sends no `--effort` at all
   *  (review F15, 2026-09-16), as the fallback pills have `none`. */
  const EFFORTS = ["", "low", "medium", "high", "xhigh", "max"];
  /**
   * What *default* resolves to for the chosen model — the value the
   * segment's first position names (`default · high`), his ask of review
   * round 1 (2026-09-16): "there should be something signaling what the
   * default on that specific model is". Read from backlog 100's table
   * (`effortDefaults.ts`, the documented default per model and engine):
   * a level, `none` for a model with no effort control (Haiku 4.5), `?`
   * when the table has not heard of the model — the empty alias, a
   * foreign id. A `?` is never drawn as a value. An alias reads the row of the
   * model the CLI last ran it as on this CLI version (`modelSeen`, item 666),
   * and the table's newest-first rule only before the first turn on it.
   */
  const effortDefaultText = $derived(
    effortDefaultLabel("claude-code", effortModel(app.draft.agentModel, modelSeen.byAlias, cliNow)),
  );
  /** The line under the Effort segment, one per state (board 3b revised). */
  const effortLine = $derived.by(() => {
    const picked = app.draft.agentEffort;
    const model = app.draft.agentModel.trim() || "the model";
    const d = effortDefaultText;
    if (d === "none") return `${model} has no effort control; the flag is accepted but the docs say it does nothing`;
    if (!picked) {
      return d === "?"
        ? "the CLI has not said what this model's default is; leaving it is still the model's own"
        : `the model's own — ${model} · ${d} on Claude Code`;
    }
    return d === "?" ? "set for this chat" : `set for this chat · the default would be ${d}`;
  });
  function pickEffort(e: string) {
    if (e === app.draft.agentEffort) return;
    app.draft.agentEffort = e;
    apply();
  }
  function pickFallback(alias: string) {
    if (alias === app.draft.agentFallback) return;
    app.draft.agentFallback = alias;
    apply();
  }
  function agentKey(alias: string): string | null {
    const k = MODEL_KEYS.find((m) => m.alias === alias);
    return k ? `${mod}${shift}${k.key}` : null;
  }
  // Back from the library: land on the dropdown that now names the prompt.
  // Back from a model's instruction file: land on the model list, whose
  // pencil opened it.
  let promptSect = $state<HTMLElement | null>(null);
  let modelSect = $state<HTMLElement | null>(null);
  $effect(() => {
    if (app.railScrollTo === "prompt" && promptSect) {
      promptSect.scrollIntoView({ block: "center" });
      app.railScrollTo = null;
    } else if (app.railScrollTo === "model" && modelSect) {
      modelSect.scrollIntoView({ block: "center" });
      app.railScrollTo = null;
    }
  });
  /**
   * The model whose instruction file the pencil opens (nightshift backlog
   * 044): the selected id, or on the Claude Code engine the selected alias
   * — null on that engine's *default*, which names nothing to file under.
   */
  const instructModel = $derived(currentModelId());
  /** Settings takes the popover's place rather than stacking on it. */
  function openSettings() {
    app.showRail = false;
    app.showSettings = true;
  }
  /** The library opens in the popover's place and hands back to it on close. */
  function openPrompts() {
    app.showRail = false;
    app.promptsFrom = "rail";
    app.showPrompts = true;
  }
  /** `effort: low` → `low`, `budget…` → `budget`: the segment is short. */
  function seg(label: string): string {
    return label.replace(/^effort:\s*/, "").replace(/…$/, "");
  }
  /** Short names for the pills; the full label is the tooltip. */
  const PILL: Record<string, string> = {
    "openai-chat": "Local",
    gemini: "Gemini",
  };

  /**
   * The chat is running a system prompt that is not in the library — either
   * typed before the library existed, or one whose saved entry was deleted.
   * It gets its own dropdown entry rather than reading as "None", which
   * would claim there is no system prompt while one is on every request.
   */
  const custom = $derived(
    app.draft.system.trim() !== "" &&
      !app.prompts.some((p) => p.id === app.draft.promptId),
  );

  /**
   * The open chat's kind (nightshift backlog 102): Claude Code · Chat on
   * the subscription engine, Build · Chat on the provider engine. Read
   * from the log, or the pending kind before the first message. ~~Fixed
   * at creation (blocker 143's default), so the rail states it and does
   * not switch it~~ — switchable since backlog 144 (2026-09-17; blocker
   * 143 answered): the Kind row is the same two-row picker the New chat ▾
   * menu has, and picking the other kind takes effect on the next turn.
   * `declared` is what the request is built for, which a switch leaves
   * alone (the cached prefix with it): a Chat switched from Claude Code
   * keeps its folder and its tool list and simply has the writers refused
   * — so the folder row below reads the *declaration*, not the kind.
   */
  const kind = $derived(chatKind(app.events));
  const declared = $derived(declaredKind(app.events));
  const isChat = $derived(declared === "chat");
  /** What Nightloom does by itself on the Claude Code engine (item 612):
   *  the answer to "which ones are automatically managed", each line true
   *  of this chat now. */
  const MANAGED = $derived([
    {
      name: "Billing",
      line: agent && !agent.subscription ? "an API key in the environment is billed" : "your Claude plan; the API key is withheld",
      tip: "Nightloom starts the CLI without ANTHROPIC_API_KEY, so a turn bills your subscription, never the API. If a key is set in the environment it says so in amber above.",
    },
    {
      name: "Session",
      line: chatResume ? `continues ${chatResume.slice(0, 8)}` : "a new chat starts one",
      tip: "Each chat keeps its own Claude Code session and resumes it on every turn, so the CLI's history and cache carry over.",
    },
    {
      name: "Folder",
      line: isChat ? "a neutral, empty one for a Chat" : app.project ? "the project's" : "the one you typed",
      tip: "The working directory follows the project (or the kind): you never set it per turn.",
    },
    {
      name: "Built-in layers",
      line: app.layerPrefs.autoAtCold ? "a changed file joins at the next cold moment" : "a changed file waits for your Update",
      tip: "Your memory, the project's instructions and the notes index are sent with every turn. A file you change reaches a running chat when its cache has gone cold, so no warm cache is rewritten for it (Settings → Subscription → Updates). Each layer is on the Context page.",
    },
    {
      name: "Subagent limits",
      line: "enforced, whatever the model decides",
      tip: "The per-turn, per-day and budget limits under Subagents are enforced by Nightloom's hook at each spawn; the model cannot talk past them.",
    },
  ]);
  const engineName = $derived(app.connection?.engine ?? app.draft.engine);
  const KIND_ROWS: { kind: "build" | "chat" }[] = [{ kind: "build" }, { kind: "chat" }];

  /** The pending switch, waiting on its one-line confirm: the kind picked
   *  and, for a switch to Claude Code on a chat born as a Chat, the folder
   *  it will run in (the project's, or a pick). */
  let pendingKind = $state<"build" | "chat" | null>(null);
  let pendingFolder = $state<string | null>(null);

  /** What the confirm line says the switch costs and changes — the four
   *  downsides measured for backlog 144, each named only where it applies. */
  const switchLine = $derived.by(() => {
    if (!pendingKind) return "";
    if (pendingKind === "chat") {
      return `From the next turn the shell, file edits, subagents and plans are refused; reads, search and the web stay. The folder stays${
        app.project?.root ? ` (${app.project.root})` : ""
      } and the cache is kept — the tools stay declared, the model is told at the top of your next message.`;
    }
    const cost = kindSwitchCost(app.events, "build");
    const folder = pendingFolder ?? app.project?.root ?? null;
    const parts = ["From the next turn every tool is on, under the approval setting below."];
    if (declared === "chat") {
      parts.push(
        folder
          ? `Runs in ${folder}${
              engineName === "claude-code"
                ? " — the CLI's memory and CLAUDE.md now come from there"
                : ""
            }.`
          : "Pick a folder first — this project has none.",
      );
      parts.push(
        cost && cost > 0
          ? `Switching re-warms the cache: ~${fmtTokens(cost)} tokens written once, since the tools were never declared on this chat.`
          : "The tools are declared from here on.",
      );
    } else {
      parts.push("The cache is kept — the tools were declared all along.");
    }
    return parts.join(" ");
  });

  function askSwitch(to: "build" | "chat") {
    if (to === kind) {
      pendingKind = null;
      return;
    }
    pendingKind = to;
    pendingFolder = to === "build" ? kindWorkspace(app.events) : null;
  }

  /**
   * The extra folders (nightshift backlog 143): what the connection was
   * granted — the project's and the chat's own, each with its source and,
   * on the API engine, the `@alias` the tools spell it by. Two ways in:
   * *Add for this chat…* records a `folders` event on the log, *Add for
   * the project…* writes the registry; either reconnects so the grant
   * holds from the next turn. × takes one back the same way it came.
   */
  const folders = $derived(app.connection?.folders ?? []);
  async function addFolder(scope: "chat" | "project") {
    const picked = await api.pickFolder(
      scope === "chat" ? "A folder this chat may see" : "A folder every chat in this project may see",
      app.project?.root ?? undefined,
    );
    if (!picked) return;
    if (scope === "chat") {
      await setChatFolders([...chatFolders(app.events), picked]);
    } else {
      await setProjectFolders([...(app.project?.extra_folders ?? []), picked]);
    }
  }
  async function removeFolder(path: string, source: string) {
    if (source === "project") {
      await setProjectFolders((app.project?.extra_folders ?? []).filter((f) => f !== path));
    } else {
      await setChatFolders(chatFolders(app.events).filter((f) => f !== path));
    }
  }
  /**
   * The post-turn entrance (backlog 143, pass 2): a read the CLI refused
   * outside every tree — the hook never pauses a `Read`, the prompt host
   * denies it and the turn's result names it — is listed here with the
   * same two grants, so the next turn can read there. Granting reconnects,
   * which clears the list; dismissing just clears it.
   */
  const refused = $derived((app.connection?.refused ?? []).filter((r) => !folders.some((f) => f.path === r)));
  async function grantRefused(path: string, scope: "chat" | "project") {
    if (scope === "chat") {
      await setChatFolders([...chatFolders(app.events), path]);
    } else {
      await setProjectFolders([...(app.project?.extra_folders ?? []), path]);
    }
    if (app.connection) app.connection.refused = (app.connection.refused ?? []).filter((r) => r !== path);
  }
  function dismissRefused(path: string) {
    if (app.connection) app.connection.refused = (app.connection.refused ?? []).filter((r) => r !== path);
  }

  async function pickSwitchFolder() {
    const picked = await api.pickFolder("Folder for this Claude Code chat", app.project?.root ?? undefined);
    if (picked) pendingFolder = picked;
  }

  async function confirmSwitch() {
    const to = pendingKind;
    if (!to) return;
    if (to === "build" && declared === "chat" && !pendingFolder && !app.project?.root) return;
    const folder = to === "build" && declared === "chat" ? (pendingFolder ?? undefined) : undefined;
    pendingKind = null;
    pendingFolder = null;
    await switchChatKind(to, folder);
  }

  // The long-form explanations live on the control they explain — as the
  // `?` beside each one now, where they used to be tooltips.
  const workspaceTitle = $derived(
    isChat
      ? "A Chat has no folder: it runs in a neutral, empty directory (~/.nightloom/chat), whatever the project's folder is. Switch the kind above, or start a Claude Code chat, for the folder."
      : kind === "chat"
        ? `Switched to a Chat from Claude Code: the folder stays and the writers are refused (${app.project?.root ?? app.connection?.workspace ?? "the folder"}).`
        : app.project
        ? `Set by the project ${app.project.name}. A project is its folder — leave the project to point the tools elsewhere.`
        : app.connection
          ? `${app.connection.workspace}\n\nThe file tools refuse paths outside this folder. bash is not confined.`
          : "The folder the file tools are rooted at. Defaults to where the app was launched.",
  );

  const hasReach = $derived(
    !agentMode &&
      !!app.connection &&
      (app.connection.mcp.length > 0 || app.draft.web || app.draft.tools),
  );
</script>

<!-- The pencil beside the selected model (nightshift backlog 044): opens
     the editor on `~/.nightloom/models/<id>.md`, the file read into the
     preamble of a chat on this model and no other. Under the list rather
     than inside a row, because the rows are buttons and a button cannot
     hold one. The popover closes and comes back on Save, the same round
     trip as the system-prompt pencil. On the Claude Code engine the file
     is named after the alias, and *default* names nothing. -->
{#snippet enginePlaywrightRow(who: string)}
  <!-- Item 1323b: a ChatGPT or Gemini chat's Playwright switch — the same per-chat switch a Claude chat has. -->
  <label class="swq" data-engine-playwright>
    <span class="t">Playwright for this chat</span>
    <Hint
      text={`Nightloom's own browser — a separate, invisible WebKit with no logins, not your Chrome. ${who} gets it too: when the model reaches for it, a card asks you: Allow once (until that reply ends), Always for this chat, or Deny.${who === "ChatGPT" ? " In Auto, ChatGPT cannot show a card, so there it runs only while this is on, and is refused otherwise." : ""} An aside gets a throwaway browser of its own and never asks. On here is Always for this chat; turn it off and the next call asks again. Off and greyed when Playwright is not installed.`}
    />
    <input
      type="checkbox"
      class="sw"
      checked={playwright?.on ?? false}
      onchange={(e) => togglePlaywright((e.currentTarget as HTMLInputElement).checked)}
      disabled={!playwright?.installed || !app.activeSessionId}
      aria-label="Playwright for this chat"
    />
  </label>
{/snippet}

{#snippet instructionsRow()}
  <div class="row mi">
    <span class="lbl">Instructions</span>
    {#if instructModel}
      <span class="mi-id" use:tip={instructModel}>{instructModel}</span>
      <button
        class="icon"
        use:tip={`Instructions for ${instructModel} only — ~/.nightloom/models/`}
        aria-label={`Instructions for ${instructModel}`}
        disabled={locked}
        onclick={() => openModelInstructions(instructModel!, "rail")}><Icon name="pencil" size={13} /></button
      >
    {:else}
      <span class="mi-id dim">pick a model to give it its own</span>
    {/if}
    <Hint
      text="A file this model alone reads, on top of your memory and under the project's instructions — for how you want this one to talk. Settings lists every model that has one."
    />
  </div>
{/snippet}

{#snippet subagentBlock()}
  {#if app.draft.approval && app.draft.agentAsk}
    <!-- Subagents under Ask and Plan (nightshift backlog 152): a
         subagent cannot pause for the card — the CLI drops a pause from
         that depth (measured 2026-09-16) — so its calls either run or
         are refused in words. On, they run; the parent's own calls
         still pause. Per chat: written into the chat's ask rules
         before each turn. -->
    <label class="swq sub">
      <span class="t">Subagents run on auto</span>
      <Hint
        text="A subagent the model spawns (its Agent tool) cannot pause for the card, so under Ask and Plan its calls either run unasked or are refused. On: they run, and the panel under the top bar's agents chip shows what each one did. Off: a subagent's write, command or fetch is refused with a sentence the parent repeats to you; the parent can make the call itself and be asked. The parent's own calls pause either way."
      />
      <input
        type="checkbox"
        class="sw"
        bind:checked={app.draft.agentSubagentsAuto}
        onchange={apply}
        disabled={locked}
      />
    </label>
  {/if}
  <!-- Subagent rules in words (nightshift backlog 291, 2026-10-03; his
       words: "if I could just tell the model in words what my rules
       are on sub-agents, the same way I do to you"). Per chat; a chat
       with none reads the default from Settings. Saved as he types;
       a pause reconnects, and the chat's subagent rules layer (293)
       states them with the limits below. Never disabled: typing
       needs no connection. -->
  {#if compact}
    <!-- Item 612: the rules box left the tab ("subagent rules section can
         be removed"); the words still apply, from Settings or this chat. -->
    <p class="note rules-ptr">
      {rulesOwn ? "This chat has its own rules in words." : "Rules in words: Settings → Subscription → Subagents."}
      {#if rulesOwn && !droppingRules}<button class="ns-btn ghost small" onclick={() => (rulesText.trim() ? (droppingRules = true) : useDefaultRules())}>Use the default</button>{/if}
    </p>
    {#if droppingRules}
      <p class="note rules-ptr">
        Drop this chat's rules and use the default?
        <button
          class="ns-btn ghost small"
          onclick={() => {
            droppingRules = false;
            useDefaultRules();
          }}>Drop them</button
        >
        <button class="ns-btn ghost small" onclick={() => (droppingRules = false)}>Cancel</button>
      </p>
    {/if}
  {:else}
  <div class="rules">
    <div class="swq">
      <span class="t">Subagent rules</span>
      <Hint
        text="Your rules for subagents in this chat, in plain words, the way you would tell Claude Code: when to launch one, how many, which model, when to ask you first. They go into this chat's Subagent rules layer (the Context page) with the exact limits below, which Nightloom enforces whatever the words say. A change reaches a cold chat at once; on a warm chat the next message carries it as a note at its end, and the layer is rewritten at the next cold moment. A chat with no rules of its own uses the default in Settings → Subscription."
      />
    </div>
    <textarea
      class="rules-box"
      rows="4"
      placeholder="e.g. At most two subagents at once. Only for broad searches or long research; do bounded tasks yourself. Ask me before a third."
      aria-label="Subagent rules for this chat"
      value={rulesText}
      oninput={(e) => {
        droppingRules = false;
        setOpenChatRules((e.currentTarget as HTMLTextAreaElement).value);
      }}
    ></textarea>
    <div class="rules-foot">
      {#if droppingRules}
        <span class="note">Drop this chat's rules and use the default?</span>
        <button
          class="ns-btn ghost small"
          onclick={() => {
            droppingRules = false;
            useDefaultRules();
          }}>Drop them</button
        >
        <button class="ns-btn ghost small" onclick={() => (droppingRules = false)}>Cancel</button>
      {:else if rulesOwn}
        <span class="note">This chat's own rules.</span>
        <button
          class="ns-btn ghost small"
          onclick={() => (rulesText.trim() ? (droppingRules = true) : useDefaultRules())}>Use the default</button
        >
      {:else}
        <span class="note">{rulesText.trim() ? "The default from Settings; typing here gives this chat its own." : "No rules yet; the limits below apply."}</span>
      {/if}
    </div>
  </div>
  {/if}
  <!-- Backlog 291: the eight numbers fold under "Exact limits", their
       line saying what is in force. Folding is display only: the
       numbers and switches are kept and enforced as before. -->
  <details class="exact" bind:open={exactOpen}>
    <summary>
      <span class="t">Exact limits</span>
      <span class="exact-sum">{limitsSummary(app.draft.agentLimits)}</span>
    </summary>
    <!-- The subagent limits (nightshift backlog 165): the family behind
         the first cap of 6. Two are the CLI's own (at once, depth) and
         go out as its environment; the rest are Nightloom's hook, read
         from the chat's directory at each spawn. Kept on the connection;
         a reconnect applies them. -->
    <div class="row limits">
      <span class="lbl">Subagent limits</span>
      <Hint
        text="Per turn: how many subagents one reply may spawn (Nightloom's hook; the seventh is refused in words). At once and depth: Claude Code's own concurrency and nesting caps, passed to it. Per day: a running count for this chat across turns. Slow at / to: past this share of the 5-hour window, the per-turn cap drops to this number. Stop at: past this share every spawn — and, mid-flight, every tool call — is refused with the reset time. Budget: the share of the 5-hour window one message may spend, counting the main thread, every subagent and every council seat; past it every further tool call is refused with 'stop and report', and the chip in the top bar shows the spend as it runs. The window is the freshest of the gauge and the turn's own readings. Each may start: how many subagents one subagent may start of its own; past it the spawn is refused with a note to do the work itself or ask the main agent, and every one let through is reported to the main agent, which answers for it against the task's size. Subagents use: the chat's own model, or Sonnet for read-heavy scans. The small switch beside each limit turns it off: that limit does not apply at all, and its number is kept for when you switch it back on (slow at and to share one switch). At once and depth off: no limit either — Claude Code has no off value, so Nightloom passes it a million."
      />
    </div>
    <div class="limits-grid">
      {#each [["per_turn", "per turn"], ["concurrent", "at once"], ["depth", "depth"], ["per_day", "per day"], ["slow_at", "slow at %"], ["slow_to", "to"], ["stop_at", "stop at %"], ["budget_pct", "budget %"], ["nested", "each may start"]] as [k, label] (k)}
        <!-- Backlog 253: a small switch per limit; off, the limit does not
             apply at all (the number is kept for switching it back on).
             The slow pair shares the switch on "slow at". A div, not a
             label, so a click on the name does not flip the switch. -->
        {@const sw = switchOf(k)}
        {@const isOff = sw !== null && app.draft.agentLimits.off[sw]}
        <div class="limit" class:off={isOff}>
          <span class="limit-k">
            {label}
            {#if sw && k !== "slow_to"}
              <input
                type="checkbox"
                class="sw mini"
                checked={!isOff}
                onchange={(e) => {
                  app.draft.agentLimits.off[sw] = !(e.currentTarget as HTMLInputElement).checked;
                  apply();
                }}
                disabled={locked}
                aria-label={`${label} limit on`}
                use:tip={isOff ? `Off — no ${label} limit applies. Switch on to use the number` : `On — switch off and no ${label} limit applies at all`}
              />
            {/if}
          </span>
          <input
            type="number"
            min="0"
            max={k === "slow_at" || k === "stop_at" || k === "budget_pct" ? 100 : undefined}
            step="1"
            aria-label={`subagents ${label}`}
            bind:value={app.draft.agentLimits[k as "per_turn" | "concurrent" | "depth" | "per_day" | "slow_at" | "slow_to" | "stop_at" | "budget_pct" | "nested"]}
            onchange={apply}
            disabled={locked || isOff}
          />
        </div>
      {/each}
    </div>
  </details>
  <!-- The subagents' model (backlog 165, pass 2; ~~blocker 280, his
       answer: the chat's own~~ nightshift 257, blocker 584: the main
       agent chooses by his rule, or always the chat's model, or
       Sonnet). Applied by the hook as the spawn's `model` input, so it
       holds for every subagent of the chat. -->
  {#if compact}
    <!-- Item 612: three segments, not the Mac's own select. -->
    <div class="row limits-model">
      <span class="lbl">Subagents use</span>
      <div class="segs" role="radiogroup" aria-label="subagents use">
        {#each SUBAGENT_MODELS as m (m)}
          <button
            class:on={m === app.draft.agentLimits.model}
            role="radio"
            aria-checked={m === app.draft.agentLimits.model}
            disabled={locked}
            use:tip={SUBAGENT_MODEL_LABELS[m]}
            onclick={() => {
              app.draft.agentLimits.model = m;
              apply();
            }}>{SUB_SHORT[m] ?? m}</button
          >
        {/each}
      </div>
    </div>
  {:else}
  <label class="row limits-model">
    <span class="lbl">Subagents use</span>
    <Dropdown class="limits-model-select" bind:value={app.draft.agentLimits.model} onchange={apply} disabled={locked} label="subagents use" options={SUBAGENT_MODELS.map((m) => ({ value: m, label: SUBAGENT_MODEL_LABELS[m] }))} />
  </label>
  {/if}
  <!-- Nightshift 1024: the rule "Main picks" gives, one line per kind. -->
  {#if app.draft.agentLimits.model === "choose"}
    <ul class="helper-table" aria-label="which model each kind of helper runs on">
      {#each HELPER_MODEL_TABLE as row (row.kind)}
        <li><span class="k">{row.kind}</span><span class="m">{row.model}</span></li>
      {/each}
    </ul>
  {/if}
  <!-- Fork mode (nightshift backlog 104, pass 3; blocker 288, his
       answer: "per-chat switch, on"). On, the turn carries
       CLAUDE_CODE_FORK_SUBAGENT=1 and the `checkpoint` roster entry;
       the model picks a helper by task. Per chat, on the connection. -->
  <label class="swq sub">
    <span class="t">Helpers fork from this chat</span>
    <Hint
      text="On: the model picks a helper by task. A short side task forks from the end of the chat (subagent_type fork — the whole conversation at cache-read cost, its steps kept out of this chat). Long research forks from the chat's checkpoint — the message that ends the general context, set at the first exchange and moved by 'fork from here' on any message — so the helper starts with the instructions and the opening exchange and none of the later turns. Either way the report lands as the Agent call's result. Off: every helper starts fresh from its task text and the brief. Flipping this on a running chat re-writes its cached prefix once."
    />
    <input
      type="checkbox"
      class="sw"
      bind:checked={app.draft.agentForkMode}
      onchange={apply}
      disabled={locked}
      aria-label="Helpers fork from this chat"
    />
  </label>
  {#if !compact && !(app.draft.approval && app.draft.agentAsk)}
    <!-- Said rather than implied: the switch above is the familiar one
         and the gate behind it is not. Nightloom's approval prompt gates
         calls its own engine is about to run, and this engine runs its
         own — headless, with nobody to ask. With Ask on, it does ask,
         through the CLI's own pause (backlog 084), so the sentence is
         withheld then. -->
    <p class="note sub-note">
      Claude Code decides these itself. Nightloom's approval prompt does not
      run on this engine, and neither do rewind, compaction, the Context tab
      or attachments.
    </p>
  {/if}
{/snippet}

<div class="rail" class:aside-scope={!!aside}>
  {#if aside}
    <!-- Item 657: whose rows are whose, said once at the top. -->
    <p class="aside-head" data-aside-head>
      <b>This aside</b> — its model and effort are its own. The rest is {asideChatName}'s, which every aside of it
      shares: {asideChatOpen ? "shown here, changed in the chat" : "open the chat to see it"}.
    </p>
  {/if}
  {#if asideChatOpen}
  <fieldset class="chat-own" disabled={!!aside}>
  <!-- The engine as two cards, each saying who pays and who runs the loop:
       the answer to "what's the difference between Provider and Claude
       Code", on the control itself. -->
  <!-- Item 577: a ruled "Engine" title over the two rows, shown only
       under Filament IV (hidden by the ungated rule, shown by the gated). -->
  <!-- Item 612: the descriptions under each engine moved into this `?`,
       with the billing card's sentence and the resumed session. -->
  <div class="sect-h eng-h">
    <span class="ns-k">Engine</span><span class="sub">who pays, who runs the loop</span>
    {#if compact}
      <Hint
        text={`Provider: your own API key, billed per token; Nightloom runs the loop — tools, approval gate, context editing. Subscription: the signed-in claude CLI, billed to your Claude plan; its own loop, tools, permissions and history, as a Claude Code or a Chat kind.${
          agentMode && agent
            ? agent.subscription
              ? " Now: billed to your subscription — Nightloom withholds ANTHROPIC_API_KEY from the CLI."
              : " Now: an API key in the environment will be used, and the API billed."
            : ""
        }${agentMode && chatResume ? ` This chat continues Claude Code session ${chatResume.slice(0, 8)}.` : ""}`}
      />
    {/if}
  </div>
  <div class="eng" role="radiogroup" aria-label="Engine">
    <button
      class="ecard"
      class:on={apiMode}
      role="radio"
      aria-checked={apiMode}
      disabled={switching || ((codexMode || geminiMode) && chatHasMessages())}
      onclick={() => void useEngine("provider")}
    >
      <span class="radio"></span>
      <span class="ebody">
        <span class="et">
          Provider
          <span class="ns-pill grey"><Icon name="key" size={11} />your API key</span>
        </span>
        <span class="ed">Your own key, billed per token. Nightloom runs the loop: tools, approval gate, context editing.</span>
      </span>
    </button>
    <button
      class="ecard"
      class:on={agentMode}
      role="radio"
      aria-checked={agentMode}
      disabled={switching}
      onclick={() => void pickModelOn("claude-code", app.draft.agentModel)}
    >
      <span class="radio"></span>
      <span class="ebody">
        <span class="et">
          Subscription
          <span class="ns-pill grey"><Icon name="term" size={11} />your Claude plan</span>
        </span>
        <span class="ed">The signed-in <code>claude</code> CLI, billed to your plan. Its own loop, tools, permissions and history — a Claude Code or a Chat kind, below.</span>
      </span>
    </button>
    <!-- Item 1120: a second subscription. Greyed, with why, while Codex is not installed or
         signed out, in Home, and in a chat that already has messages (there the model button
         moves it, by a linked chat with a brief). -->
    <span class="ecard-wrap" use:tip={codexCard.disabled ?? "Your ChatGPT plan, through OpenAI's Codex CLI"}>
      <button
        class="ecard"
        class:on={codexMode}
        role="radio"
        aria-checked={codexMode}
        data-engine="codex"
        disabled={switching || !!codexCard.disabled}
        onclick={() => void pickModelOn("codex", app.draft.codexModel)}
      >
        <span class="radio"></span>
        <span class="ebody">
          <span class="et">
            ChatGPT
            <span class="ns-pill grey"><Icon name="term" size={11} />your ChatGPT plan</span>
          </span>
          <span class="ed">{codexCard.disabled ?? codexCard.line}</span>
        </span>
      </button>
    </span>
    <!-- Item 1125: a third subscription — Gemini through Google's Antigravity CLI. Greyed, with why, while
         the CLI is not installed, in Home, and in a chat with messages (the model button moves it). -->
    <span class="ecard-wrap" use:tip={geminiCard.disabled ?? "Your Google AI Pro plan, through Google's Antigravity CLI"}>
      <button
        class="ecard"
        class:on={geminiMode}
        role="radio"
        aria-checked={geminiMode}
        data-engine="gemini"
        disabled={switching || !!geminiCard.disabled}
        onclick={() => void pickModelOn("gemini", app.draft.geminiModel)}
      >
        <span class="radio"></span>
        <span class="ebody">
          <span class="et">
            Gemini
            <span class="ns-pill grey"><Icon name="term" size={11} />your Google AI Pro plan</span>
          </span>
          <span class="ed">{geminiCard.disabled ?? geminiCard.line}</span>
        </span>
      </button>
    </span>
  </div>

  <!-- The kind (nightshift backlog 102, boards 8a/8b; switchable since
       backlog 144): the same two rows the sidebar's New chat ▾ menu has,
       the dot on the kind the chat is now. Picking the other one shows the
       confirm line and takes effect on the next turn. -->
  <div class="row kind-row">
    <span class="lbl">Kind</span>
    <span class="kind-name">{kindLabel(kind, engineName)}{#if kind !== bornKind(app.events)} <span class="kind-tag">switched</span>{/if}</span>
    <Hint
      text="Claude Code — the project folder, all tools, approval as set below, plan mode within reach. Chat — read-only tools plus Nightloom's own (search chats, notes), the web, its own Chat instructions layer, no working directory. Presets over the same dials: change any of them for this chat and the kind stays. Switchable here for this chat, from the next turn: to a Chat, the tools stay declared and the writers are refused, so the cache is kept; to Claude Code on a chat born as a Chat, the tools are declared once, which re-warms the cache."
    />
  </div>
  <div class="kind-pick" role="radiogroup" aria-label="Kind">
    {#each KIND_ROWS as k (k.kind)}
      <button
        class="kind-opt"
        class:on={k.kind === kind}
        role="radio"
        aria-checked={k.kind === kind}
        disabled={switching}
        onclick={() => askSwitch(k.kind)}
      >
        <span class="kind-glyph" aria-hidden="true">{k.kind === kind ? "●" : "○"}</span>
        <span class="kind-text">
          <span class="kind-opt-name">{kindLabel(k.kind, engineName)}</span>
          <span class="kind-line">{KIND_LINES[k.kind]}</span>
        </span>
      </button>
    {/each}
  </div>
  {#if pendingKind}
    <div class="kind-confirm" role="group" aria-label="Confirm the kind switch">
      <p class="kind-confirm-line">
        <strong>Switch to {kindLabel(pendingKind, engineName)}?</strong>
        {switchLine}
      </p>
      <div class="kind-confirm-btns">
        {#if pendingKind === "build" && declared === "chat"}
          <button class="ns-btn" onclick={() => void pickSwitchFolder()}>Pick a folder…</button>
        {/if}
        <button
          class="ns-btn accent"
          disabled={pendingKind === "build" && declared === "chat" && !pendingFolder && !app.project?.root}
          onclick={() => void confirmSwitch()}
        >
          Switch
        </button>
        <button class="ns-btn" onclick={() => (pendingKind = null)}>Keep {kindLabel(kind, engineName)}</button>
      </div>
    </div>
  {:else if kind !== declared}
    <p class="kind-line kind-note">A Chat over a Claude Code chat: the folder and the tool list stay, the writers are refused when called.</p>
  {/if}

  <!-- Item 612: under Filament the line shows only while it says something
       (applying, connecting, not connected); "claude-code · model" went —
       the top bar's chip and the Model pills already say it. -->
  <div class="status" class:quiet={compact && !!app.connection && !app.applyPending && !app.connecting} use:tip={app.connection?.workspace ?? ""}>
    {#if app.applyPending}
      <span class="dot pending"></span><span class="dim">applying…</span>
    {:else if app.connecting || (!app.connection && !launch.connectSettled)}
      <!-- Until the launch connect has ended, too (item 220). -->
      <span class="dot pending"></span><span class="dim">connecting…</span>
    {:else if app.connection}
      <span class="dot ok"></span>
      <span class="conn">{app.connection.provider}</span>
      <span class="sep">·</span>
      <span class="conn model">{app.connection.model}</span>
    {:else}
      <span class="dot off"></span><span class="dim">not connected</span>
    {/if}
  </div>
  </fieldset>
  {/if}

  {#if aside}
    <!-- Item 657: the aside's own model, the chat's pills with "the chat's"
         first. An aside always runs on Claude Code, whatever the open chat's engine. -->
    <section class="sect" data-aside-own="model">
      <div class="sect-h">
        <span class="ns-k">Model</span>
        <span class="sub">this aside's · the chat's unless picked</span>
      </div>
      <div class="pv" role="radiogroup" aria-label="This aside's model">
        <button
          class="p"
          class:on={aside?.model == null}
          role="radio"
          aria-checked={aside?.model == null}
          use:tip={`The chat's model (${app.draft.agentModel.trim() || "default"}) — reads the chat's prompt cache`}
          onclick={() => pickAside("model", null)}
        >
          the chat's
        </button>
        {#each asideRailRows as r (r.key)}
          <button
            class="p"
            class:on={aside?.model != null && r.on}
            role="radio"
            aria-checked={aside?.model != null && r.on}
            use:tip={`${r.title} — its own model: no cache from the chat, so its first answer reads the whole context fresh`}
            onclick={() => pickAside("model", r.pick)}
          >
            {r.name}{#if r.version}&nbsp;<span class="num">{r.version}</span>{/if}
          </button>
        {/each}
      </div>
    </section>
  {:else if agentMode}
    {#if agent && !(compact && agent.subscription)}
      <!-- Item 612: under Filament only the warning stays (an API key
           will be billed); the subscription sentence is in Engine's `?`. -->
      <div class="ncard" class:warn={!agent.subscription}>
        {#if agent.subscription}
          Billed to your Claude subscription — <code>ANTHROPIC_API_KEY</code> is
          withheld from the CLI.
        {:else}
          An API key in the environment will be used, and the API billed.
        {/if}
        {#if chatResume}
          Continuing Claude Code session <code>{chatResume.slice(0, 8)}</code>.
        {/if}
      </div>
    {/if}

    <section class="sect" bind:this={modelSect}>
      <div class="sect-h">
        <span class="ns-k">Model</span>
        <span class="sub">one pill per family, its newest</span>
      </div>
      <div class="pv" role="radiogroup" aria-label="Model">
        <button
          class="p"
          class:on={app.draft.agentModel.trim() === "" && !agentOther}
          role="radio"
          aria-checked={app.draft.agentModel.trim() === "" && !agentOther}
          disabled={locked}
          use:tip={`Whatever the CLI defaults to — ${pillSeen("").title}`}
          onclick={() => pickAgentModel("")}
        >
          default
        </button>
        {#each railRows as r (r.key)}
          {@const cap = r.capAlias ? agentKey(r.capAlias) : null}
          <button
            class="p"
            class:on={r.on && !agentOther}
            role="radio"
            aria-checked={r.on && !agentOther}
            disabled={locked}
            use:tip={cap ? `${r.title} — ${cap}` : r.title}
            onclick={() => pickAgentModel(r.pick)}
          >
            {r.name}{#if r.version}&nbsp;<span class="num">{r.version}</span>{/if}
            {#if cap}<Kbd keys={cap} />{/if}
          </button>
        {/each}
        <button
          class="p"
          class:on={showAgentField}
          role="radio"
          aria-checked={showAgentField}
          disabled={locked}
          use:tip={"A full model id, typed"}
          onclick={() => (agentOther = true)}
        >
          other…
        </button>
      </div>
      {#each laggingNotes as r (r.key)}
        {@const k = agentKey(r.key.slice(7))}
        <p class="note">{r.name} {r.version} — the {r.note}{k ? `, which ${k} picks` : ""}</p>
      {/each}
      {#if showAgentField}
        <div class="row">
          <span class="lbl">Id</span>
          <input data-no-swap autocorrect="off" autocapitalize="off" spellcheck="false"
            type="text"
            bind:this={agentIdEl}
            bind:value={app.draft.agentModel}
            onchange={apply}
            placeholder="claude-opus-5"
            disabled={locked}
          />
          <Hint
            text="A full model id the CLI accepts. The snapshot it picked is shown in the status line once a turn has run. ⌘⇧S / O / F / H (Command + Shift + the letter) set an alias from anywhere."
          />
        </div>
      {/if}
      {#if app.agentTurn?.model}
        <p class="note">last turn ran <code>{app.agentTurn.model}</code></p>
      {/if}
      {@render instructionsRow()}
    </section>
  {:else if geminiMode}
    <!-- Item 1125: a Gemini chat's rail — its model (the model button's list), and what stays off. -->
    <section class="sect" data-gemini-rail>
      <div class="sect-h"><span class="ns-k">Gemini</span></div>
      <p class="note">Model: <code>{geminiModelLabel(gemini.models, app.draft.geminiModel)}</code>, picked from the model button in the box. Billed to your Google AI Pro plan.</p>
      <div class="ncard">
        Not in a Gemini chat:
        <ul class="off-list">
          {#each geminiOff as line (line)}<li>{line}</li>{/each}
        </ul>
      </div>
      {@render enginePlaywrightRow("Gemini")}
      <button class="ns-btn ghost small" onclick={openAccounts}>Open Settings → Accounts</button>
    </section>
  {:else if codexMode}
    <!-- Item 1120: a ChatGPT chat's rail — its model (the model button's list), and what this
         build leaves off, each line the hint its greyed control shows. -->
    <section class="sect" data-codex-rail>
      <div class="sect-h"><span class="ns-k">ChatGPT</span></div>
      <p class="note">Model: <code>{codexModelLabel(codex.models, app.draft.codexModel)}</code>, picked from the model button in the box. Billed to your ChatGPT plan.</p>
      <div class="ncard">
        Not in a ChatGPT chat yet:
        <ul class="off-list">
          {#each codexOff as line (line)}<li>{line}</li>{/each}
        </ul>
      </div>
      {@render enginePlaywrightRow("ChatGPT")}
      <button class="ns-btn ghost small" onclick={openAccounts}>Open Settings → Accounts</button>
    </section>
  {:else}
    <section class="sect">
      <div class="sect-h"><span class="ns-k">Provider</span></div>
      <div class="pv" role="radiogroup" aria-label="Provider">
        {#each providers as p, i (p.kind)}
          <button
            class="p"
            class:on={p.kind === app.draft.provider}
            class:dis={!usable(p)}
            role="radio"
            aria-checked={p.kind === app.draft.provider}
            disabled={locked || !usable(p)}
            use:tip={usable(p)
              ? `${providerLabel(p.kind)}${i < 9 ? ` — ${mod}${i + 1}` : ""}`
              : `${providerLabel(p.kind)} — no key; add one in Settings`}
            onclick={() => pickProvider(p.kind)}
          >
            <span class="d" class:no={!usable(p)}></span>
            {PILL[p.kind] ?? providerLabel(p.kind)}
            {#if i < 9}<Kbd keys={String(i + 1)} dim={!usable(p)} />{/if}
          </button>
        {/each}
      </div>
      <div class="more bare"><span>{mod}number switches anywhere</span></div>
    </section>

    <section class="sect" bind:this={modelSect}>
      <div class="sect-h">
        <span class="ns-k">Model</span>
        <span class="sub">{models.length} in the picker · Settings picks which</span>
      </div>
      {#if models.length > 0}
        <div class="ml" role="radiogroup" aria-label="Model">
          {#if models.length > 6}
            <input data-no-swap autocorrect="off" autocapitalize="off" spellcheck="false"
              class="mfilter"
              type="text"
              bind:value={modelFilter}
              placeholder="filter…"
              disabled={locked}
            />
          {/if}
          {#each shownModels as m (m)}
            {@const cap = keyFor(m)}
            <button
              class="r"
              class:on={m === app.draft.model}
              role="radio"
              aria-checked={m === app.draft.model}
              disabled={locked}
              use:tip={m}
              onclick={() => pickModel(m)}
            >
              <span class="rad"></span>
              <span class="id">{m}</span>
              {#if cap}<Kbd keys={cap} />{/if}
              <span class="cx">{formatWindow(windows[m])}</span>
            </button>
          {:else}
            <div class="more">nothing matches</div>
          {/each}
          <div class="more">
            <span>{mod}{shift}number switches anywhere</span>
          </div>
        </div>
      {:else}
        <div class="row">
          <span class="lbl">Model</span>
          <input data-no-swap autocorrect="off" autocapitalize="off" spellcheck="false"
            type="text"
            bind:value={app.draft.model}
            onchange={onModelChange}
            placeholder="model id"
            disabled={locked}
          />
          <Hint text="Nothing is switched on for this provider yet. Type a model id, or turn ids on in Settings." />
        </div>
      {/if}

      {@render instructionsRow()}

      {#if app.draft.provider === "openai-chat"}
        <div class="row">
          <span class="lbl">Base URL</span>
          <input data-no-swap autocorrect="off" autocapitalize="off" spellcheck="false"
            type="text"
            bind:value={app.draft.baseUrl}
            onchange={apply}
            placeholder="localhost:11434/v1"
            disabled={locked}
          />
          <Hint text="The server speaking the OpenAI chat/completions format — a local runtime (Ollama, LM Studio, llama.cpp, vLLM) or a custom host." />
        </div>
      {/if}
    </section>

    <section class="sect">
      <div class="sect-h">
        <span class="ns-k">Thinking</span>
        <Hint text={thinking.note} side="right" />
      </div>
      <div class="segs" role="radiogroup" aria-label="Thinking">
        {#each thinking.choices as c (c.value)}
          <button
            class:on={c.value === app.draft.thinkingMode}
            role="radio"
            aria-checked={c.value === app.draft.thinkingMode}
            disabled={locked}
            use:tip={c.label}
            onclick={() => pickThinking(c.value)}
          >
            {seg(c.label)}
          </button>
        {/each}
      </div>
      {#if app.draft.thinkingMode === "budget"}
        <div class="row">
          <span class="lbl">Budget</span>
          <input
            type="number"
            bind:value={app.draft.budget}
            onchange={apply}
            min="1"
            step="1024"
            disabled={locked}
          />
          <Hint text="Thinking tokens per turn, below the model's max output tokens." />
        </div>
      {/if}
    </section>
  {/if}

  {#if aside}
    <!-- Item 657: the aside's own effort, the chat's segment with "the chat's" first. -->
    <section class="sect" data-aside-own="effort">
      <div class="sect-h">
        <span class="ns-k">Effort</span>
        <span class="sub">this aside's · --effort</span>
      </div>
      <div class="segs eff" role="radiogroup" aria-label="This aside's effort">
        <button
          class:on={aside?.effort == null}
          role="radio"
          aria-checked={aside?.effort == null}
          use:tip={`The chat's effort (${app.draft.agentEffort || "default"})`}
          onclick={() => pickAside("effort", null)}
        >
          the chat's
        </button>
        {#each EFFORTS as e (e)}
          <button
            class:on={aside?.effort === e}
            class:d={!e}
            role="radio"
            aria-checked={aside?.effort === e}
            use:tip={e ? `--effort ${e}` : "no --effort flag; the model's own default"}
            onclick={() => pickAside("effort", e)}
          >
            {e || "default"}
          </button>
        {/each}
      </div>
    </section>
  {/if}

  {#if asideChatOpen}
  <fieldset class="chat-own" disabled={!!aside}>
  {#if aside}<p class="chat-mark">{asideChatName}'s — shared by its asides, changed in the chat</p>{/if}
  <section class="sect">
    <div class="sect-h"><span class="ns-k">Behaviour</span>{#if compact}<span class="sub">yours · stay as you set them</span>{/if}</div>
    <label class="swq">
      <span class="t">Tools</span>
      <Hint
        text={agentMode
          ? "Claude Code's own tools — Read, Edit, Bash and the rest. Off runs it with none."
          : "read_file, edit_file, bash, grep and the rest — rooted at the workspace folder below."}
      />
      <input type="checkbox" class="sw" bind:checked={app.draft.tools} onchange={apply} disabled={locked} />
    </label>

    {#if app.draft.tools && !agentMode}
      <label class="swq sub">
        <span class="t">Ask before writing</span>
        <Hint
          text="Calls that change files or run commands wait for you in the transcript. Reads and task-list writes never ask."
        />
        <input
          type="checkbox"
          class="sw"
          bind:checked={app.draft.approval}
          onchange={apply}
          disabled={locked}
        />
      </label>
      {#if !app.draft.approval}
        <p class="warn sub-note">Every call runs unasked, including <code>bash</code>.</p>
      {/if}
    {/if}
    {#if app.draft.tools && agentMode}
      <!-- Approval on the Claude Code engine (nightshift backlogs 084 and
           085, the design's Rail board): one four-way segment in the
           thinking-segments idiom, Auto · Ask · Plan · Off, over the same
           three draft fields the two switches it replaces were bound to —
           `approval` (off = the Off position, `bypassPermissions`),
           `agentAsk` (the defer hook, backlog 084) and `agentPlan`
           (`plan` mode under the same hook, backlog 085). -->
      <div class="approval" class:sub-note={!compact}>
        <div class="swq">
          <span class="t">Approval</span>
          <Hint
            text="Auto: Claude Code's own classifier decides each call, and one it cannot approve is refused rather than left waiting. Ask: it pauses on each write, command, question or plan and the transcript asks you. Plan: it only reads until you approve its plan on the card, then goes on as Ask or Auto, your pick there. Off: `bypassPermissions`, every call runs unasked. Reads in the workspace never ask."
          />
        </div>
        <div class="segs" role="radiogroup" aria-label="Approval">
          {#each APPROVAL as c (c.value)}
            <button
              class:on={c.value === approvalPosition}
              class:off={c.value === "off" && approvalPosition === "off"}
              role="radio"
              aria-checked={c.value === approvalPosition}
              disabled={locked}
              use:tip={c.title}
              onclick={() => pickApproval(c.value)}
            >
              {c.label}
            </button>
          {/each}
        </div>
        {#if !app.draft.approval}
          <p class="warn">Every call runs unasked, including <code>bash</code>.</p>
        {:else if !compact}
          <!-- Item 612: under Filament the line is the segment's tips and its `?`. -->
          <p class="note">{APPROVAL_LINE[approvalPosition]}</p>
        {/if}
      </div>
      {#if compact}
        <!-- Item 612: every subagent knob under one fold, its line saying
             what is in force. -->
        <details class="exact subs" bind:open={subOpen}>
          <summary>
            <span class="t">Subagents</span>
            <span class="exact-sum">{subSummary}</span>
          </summary>
          {@render subagentBlock()}
        </details>
      {:else}
        {@render subagentBlock()}
      {/if}
    {/if}
    {#if agentMode}
      <!-- Effort and the fallback model (nightshift backlog 076; the
           design's Rail board puts them here, under Approval, each a
           labelled control with its `?`): the six-way segment whose first
           position names what *default* resolves to when that is known
           (review round 1, board 3b revised), and the alias pills with
           `none` first. Both go to the CLI as flags (`--effort`,
           `--fallback-model`) and are saved with the rest of the rail. -->
      <div class="ctl">
        <div class="swq">
          <span class="t">Effort</span>
          <Hint
            text="Claude Code's --effort: how hard the model thinks per turn. default sends no flag and leaves it to the model — high on Fable 5.1, Opus 5 and Sonnet 5, the same as the API's; a level saved in ~/.claude/settings.json (effortLevel, or /effort from a terminal) wins over it. xhigh and max spend more thinking tokens and time, low fewer. A level the model does not support falls back to one it does."
          />
        </div>
        <div class="segs eff" role="radiogroup" aria-label="Effort">
          {#each EFFORTS as e (e)}
            <button
              class:on={e === app.draft.agentEffort}
              class:d={!e}
              role="radio"
              aria-checked={e === app.draft.agentEffort}
              disabled={locked}
              use:tip={e
                ? `--effort ${e}`
                : effortDefaultText === "?"
                  ? "no --effort flag; the model's own default, which the docs do not name for this model"
                  : `no --effort flag; the model's own default, ${effortDefaultText}`}
              onclick={() => pickEffort(e)}
            >
              {#if e}
                {e}
              {:else}
                default
                <span class="dv" class:unk={effortDefaultText === "?"}>· {effortDefaultText}</span>
              {/if}
            </button>
          {/each}
        </div>
        {#if !compact}<p class="note">{effortLine}</p>{/if}
      </div>
      <div class="ctl">
        <div class="swq">
          <span class="t">Fallback model</span>
          <Hint
            text="Claude Code's --fallback-model: the alias it retries a turn with when the model above is overloaded or unavailable. none sends no fallback. Kept on the chat like the model; the Last turn section says which one ran."
          />
        </div>
        <div class="pv" role="radiogroup" aria-label="Fallback model">
          <button
            class="p"
            class:on={app.draft.agentFallback.trim() === ""}
            role="radio"
            aria-checked={app.draft.agentFallback.trim() === ""}
            disabled={locked}
            use:tip={"No fallback"}
            onclick={() => pickFallback("")}
          >
            none
          </button>
          {#each AGENT_PILLS as a (a)}
            <button
              class="p"
              class:on={app.draft.agentFallback.trim() === a}
              role="radio"
              aria-checked={app.draft.agentFallback.trim() === a}
              disabled={locked}
              use:tip={`--fallback-model ${a} — ${pillSeen(a).title}`}
              onclick={() => pickFallback(a)}
            >
              <!-- Item 518: the alias it sends, and the model it is now. -->
              {a}{#if pillNumber(a)}&nbsp;<span class="num">{pillNumber(a)}</span>{/if}
            </button>
          {/each}
        </div>
      </div>
    {/if}

    {#if app.draft.tools}
      {#if apiMode}
        <label class="swq sub">
          <span class="t">Web access</span>
          <Hint text="web_fetch reads a URL, web_search finds one. Both leave this machine, and both ask first." />
          <input type="checkbox" class="sw" bind:checked={app.draft.web} onchange={apply} disabled={locked} />
        </label>

        <label class="swq sub">
          <span class="t">Self-compaction</span>
          <Hint text="Offers compact_context, so the model can ask for its own history to be summarised at the end of a turn. Off means only you compact, from the button above the transcript." />
          <input
            type="checkbox"
            class="sw"
            bind:checked={app.draft.selfCompact}
            onchange={apply}
            disabled={locked}
          />
        </label>

        <!-- On screen rather than implied by the tools switch, because it is a
             change in *reach*: tools alone has always meant "may write inside
             this folder", and the knowledge base is a second directory outside
             it. -->
        <label class="swq sub">
          <span class="t">Knowledge base</span>
          <Hint text="Gives the model your knowledge base as @kb — an index of it in the system prompt, and read, write and search over it with the file tools. Off keeps the model inside the workspace." />
          <input
            type="checkbox"
            class="sw"
            bind:checked={app.draft.knowledge}
            onchange={apply}
            disabled={locked}
          />
        </label>
        {#if app.draft.knowledge && app.connection?.knowledge}
          <p class="note sub-note">
            Reads and writes <code>{app.connection.knowledge.dir}</code>, outside
            the workspace.
          </p>
        {/if}
      {/if}
    {/if}

    {#if agentMode}
      {#if compact}
        <!-- Item 612, his "are they automatically managed? which ones
             aren't": a ruled title over the switches that are his alone. -->
        <div class="sect-h grp-h">
          <span class="ns-k">Extras</span><span class="sub">yours · stay as you set them</span>
          <Hint
            text="None of these is ever switched by Nightloom: each stays as you set it, for every chat, until you change it (Playwright is the exception — it is per chat). Safe mode, claude.ai connectors and Browser start off; Preamble starts on. Each has its own ? for what it does."
          />
        </div>
      {/if}
      <label class="swq">
        <span class="t">Safe mode</span>
        <Hint text="Run without your Claude Code setup: no user CLAUDE.md, hooks, skills, allowlist or other MCP servers. Nightloom's own tools (search_chats, read_chat, remember, fetch_page) stay. The project folder's CLAUDE.md still loads. Not --bare, which would put the turn back on an API key." />
        <input
          type="checkbox"
          class="sw"
          bind:checked={app.draft.agentSafeMode}
          onchange={apply}
          disabled={locked}
        />
      </label>
      <!-- His claude.ai connectors (nightshift backlog 235; blocker 490, his
           words: "in theory it would be nice to be able to allow them to see
           drive and docs etc., if I enable it, but by default no"). Off, the
           CLI is started with ENABLE_CLAUDEAI_MCP_SERVERS=false and loads
           none; on, each one the init event listed has a tick. -->
      <label class="swq">
        <span class="t">claude.ai connectors</span>
        <Hint text="Off (the default): chats here cannot see the connectors on your claude.ai account — Google Drive, Claude Docs, Gmail and the rest — so a turn can never write to them. Dreams, captures and note edits never see them either. On: they load as tools in this chat, less any you untick below. Safe mode keeps them off whatever this says. Flipping it on a running chat re-writes its cached prefix once." />
        <input
          type="checkbox"
          class="sw"
          bind:checked={app.draft.agentClaudeAi}
          onchange={apply}
          disabled={locked}
          aria-label="claude.ai connectors"
        />
      </label>
      {#if app.draft.agentClaudeAi}
        {#if connectors.length === 0}
          <p class="note sub-note">Send a turn and the connectors it loaded are listed here, each to switch off on its own.</p>
        {:else}
          {#each connectors as name (name)}
            <label class="swq sub">
              <span class="t">{connectorLabel(name)}</span>
              <input
                type="checkbox"
                class="sw"
                checked={!app.draft.agentClaudeAiBlocked.includes(name)}
                onchange={(e) => toggleConnector(name, (e.currentTarget as HTMLInputElement).checked)}
                disabled={locked}
                aria-label={`claude.ai connector ${connectorLabel(name)}`}
              />
            </label>
          {/each}
        {/if}
      {/if}
      <!-- Claude in Chrome (nightshift backlog 353; blocker 1412): the CLI
           drives his real, logged-in Chrome through the extension. On by
           default since item 1238 (each call asks first in every
           position); on sends --chrome, off --no-chrome. -->
      <label class="swq">
        <span class="t">Browser</span>
        <Hint text="On (the default): Claude Code drives your own Chrome through the Claude in Chrome extension — your tabs, logged in as you. Chrome must be running with the extension. Every browser call shows an approval card first, in every position (Ask, Plan, Auto and Off), unless you allowed that tool for this chat; a subagent's, and an aside's you did not open, are refused. Home's jobs run without it; a Chat refuses it. Off: this chat has no browser. It belongs to the rail, not the chat. Flipping it re-writes a chat's cached prefix once." />
        <input
          type="checkbox"
          class="sw"
          bind:checked={app.draft.agentChrome}
          onchange={apply}
          disabled={locked}
          aria-label="Browser (Claude in Chrome)"
        />
      </label>
      <!-- Playwright, Claude's own browser (nightshift backlog 367): this
           chat's, unlike the switches above. -->
      <label class="swq">
        <span class="t">Playwright for this chat</span>
        <Hint text="Claude's own browser — a separate, invisible WebKit with no logins, not your Chrome. Every Claude Code chat has it; the first time the model reaches for it in a reply, a card asks you: Allow once (until that reply ends), Allow for this chat, or Deny. A subagent cannot show a card, so its calls run unasked while Subagents run on auto is on, unless you denied this reply. On here is Allow for this chat; turn it off and the next call asks again. The model is never told whether it is on. Off and greyed when Playwright is not installed." />
        <input
          type="checkbox"
          class="sw"
          checked={playwright?.on ?? false}
          onchange={(e) => togglePlaywright((e.currentTarget as HTMLInputElement).checked)}
          disabled={!playwright?.installed || !app.activeSessionId}
          aria-label="Playwright for this chat"
        />
      </label>
      {#if app.activeSessionId && browserPhase(app.activeSessionId) !== "none"}
        <!-- Claude's browser (item 508): the same tab the chip above the
             composer opens, reachable here beside the Playwright switch. -->
        {@const cbChat = app.activeSessionId}
        <div class="swq">
          <span class="t">Claude's browser</span>
          <button class="ns-btn ghost small" onclick={() => void openBrowserTab(cbChat)}
            >{browserPhase(cbChat) === "live" ? "Show live" : "Show"}</button
          >
        </div>
      {/if}
      {#if app.activeSessionId}
        <!-- Item 1204: the saved logins this chat could ask for, its always-allowed sites, its history. -->
        <SavedLoginsPanel session={app.activeSessionId} />
      {/if}
    {/if}

    <!-- Shown on both engines (2026-09-14): the preamble crosses to Claude
         Code now, appended ahead of the system prompt below, so the switch
         that gates it has to be reachable there too. Identity and
         environment stay behind on that engine — the CLI has its own. -->
    <label class="swq">
      <span class="t">Preamble</span>
      <Hint
        text={agentMode
          ? "Your AGENTS.md, the project's, the notes index and the knowledge base index, appended to Claude Code's own system prompt. Off sends only the system prompt below."
          : "Identity, environment, AGENTS.md instructions and the notes index."}
      />
      <input
        type="checkbox"
        class="sw"
        bind:checked={app.draft.preamble}
        onchange={apply}
        disabled={locked}
      />
    </label>

    {#if apiMode}
      <label class="swq">
        <span class="t">Per-turn status</span>
        <Hint text="Clock, context gauge and task list, appended to each turn." />
        <input
          type="checkbox"
          class="sw"
          bind:checked={app.draft.sidecar}
          onchange={apply}
          disabled={locked}
        />
      </label>
    {/if}
  </section>

  {#if app.draft.tools}
    <section class="sect">
      <div class="sect-h">
        <span class="ns-k">Workspace</span>
        {#if isChat}<span class="sub">none on a Chat</span>{:else if app.project}<span class="sub">set by the project</span>{/if}
      </div>
      {#if compact && (isChat || app.project)}
        <!-- Item 612 ("there's a folder option but it's locked, so like wtf"):
             a folder he cannot change is a line, not a locked field. -->
        <div class="row ws-row">
          <span class="lbl">Folder</span>
          {#if isChat}
            <span class="ws-path dim" use:tip={workspaceTitle}>none — a Chat has no folder</span>
          {:else}
            <span class="ws-path" use:tip={workspaceTitle}>{tildePath(app.project?.root ?? app.connection?.workspace ?? "")}</span>
          {/if}
          <Hint text={workspaceTitle} />
        </div>
      {:else}
        <div class="row">
          <span class="lbl">Folder</span>
          <span class="fld-wrap">
            {#if isChat}
              <!-- A Chat has no folder (backlog 102): the neutral directory,
                   stated rather than offered as a field. -->
              <span class="path locked dim-path" use:tip={workspaceTitle}>no folder — a Chat runs in a neutral, empty directory</span>
            {:else}
              {#if app.project}<span class="lock"><Icon name="lock" size={12} /></span>{/if}
              <input data-no-swap autocorrect="off" autocapitalize="off" spellcheck="false"
                class="path"
                class:tail={!!app.project}
                class:locked={!!app.project}
                type="text"
                value={app.project
                  ? (app.project.root ?? app.connection?.workspace ?? "")
                  : app.draft.workspace}
                oninput={(e) => {
                  if (!app.project) app.draft.workspace = e.currentTarget.value;
                }}
                onchange={apply}
                placeholder="launch folder"
                use:tip={workspaceTitle}
                disabled={locked || !!app.project}
                readonly={!!app.project}
              />
            {/if}
          </span>
          <Hint text={workspaceTitle} />
        </div>
      {/if}

      <!-- Extra folders (nightshift backlog 143): the folders this chat may
           see beyond the project's home — granted per chat or per project,
           on both engines. -->
      {#if compact}
        <!-- Item 612 ("what's the point of the 'folders' section"): folded,
             its line saying when it is worth opening; open by itself while
             a refused folder waits for a grant. -->
        <details
          class="exact subs folders"
          open={foldersOpen || refused.length > 0}
          ontoggle={(e) => (foldersOpen = (e.currentTarget as HTMLDetailsElement).open)}
        >
          <summary>
            <span class="t">More folders</span>
            <span class="exact-sum">{folders.length > 0 ? `${folders.length} added` : isChat ? "none on a Chat" : "only for files outside the project"}</span>
          </summary>
          {@render foldersRow()}
        </details>
      {:else}
        {@render foldersRow()}
      {/if}
      {#snippet foldersRow()}
      <div class="row fold-row">
        <span class="lbl">Folders</span>
        <div class="fold-list">
          {#each folders as f (f.path)}
            <div class="fold-item" use:tip={f.alias ? `${f.alias}/… reaches ${f.path}` : f.path}>
              {#if f.alias}<code class="fold-alias">{f.alias}</code>{/if}
              <span class="fold-path">{f.path}</span>
              <span class="fold-src">{f.source === "project" ? "project" : "this chat"}</span>
              <button
                class="fold-x"
                use:tip={f.source === "project" ? "Stop granting this folder to the project's chats" : "Stop granting this folder to this chat"}
                aria-label="Remove {f.path}"
                disabled={switching}
                onclick={() => void removeFolder(f.path, f.source)}
              >×</button>
            </div>
          {:else}
            <span class="dim fold-none">{isChat ? "none — a Chat sees no folder" : "none beyond the folder above"}</span>
          {/each}
          {#each refused as r (r)}
            <!-- A folder the model was refused a read in last turn (backlog
                 143, pass 2): offered for the grant after the fact. -->
            <div class="fold-item fold-refused" use:tip={"The model tried to read here last turn and was refused: it is outside every folder this chat can see. Grant it and ask again."}>
              <span class="fold-path">{r}</span>
              <span class="fold-src">refused</span>
              <button class="fold-x" use:tip={"Forget this"} aria-label="Dismiss {r}" onclick={() => dismissRefused(r)}>×</button>
            </div>
            <div class="fold-add">
              <button class="ns-btn" disabled={switching} onclick={() => void grantRefused(r, "chat")}>Allow for this chat</button>
              {#if app.project}<button class="ns-btn" disabled={switching} onclick={() => void grantRefused(r, "project")}>…for the project</button>{/if}
            </div>
          {/each}
          {#if !isChat}
            <div class="fold-add">
              <button class="ns-btn" disabled={switching} onclick={() => void addFolder("chat")}>Add a folder for this chat…</button>
              {#if app.project}<button class="ns-btn" disabled={switching} onclick={() => void addFolder("project")}>…for the project</button>{/if}
            </div>
          {/if}
        </div>
        <Hint
          text="A project is not one folder: its content may live in others. A folder added here is readable and editable by the model without an approval per read — on Claude Code as an extra working directory (--add-dir), on the provider engine as a named tree the file tools reach by its @alias. Per chat: recorded on the chat's log, kept on reload, inherited by a fork. Per project: every chat in the project, from its next turn. Notes and AGENTS.md stay in the folder above."
        />
      </div>
      {/snippet}

      {#if hasReach}
        <div class="row reach-row">
          <span class="lbl">Reach</span>
          <div class="chips">
            {#if app.connection && app.connection.mcp.length > 0}
              {#each app.connection.mcp as server (server.name)}
                <span
                  class="chip"
                  class:failed={server.error !== null}
                  use:tip={server.error ??
                    `${server.tools} tool${server.tools === 1 ? "" : "s"} — MCP tools always ask before running.`}
                >
                  {server.name}
                  <b>{server.error ? "✕" : server.tools}</b>
                </span>
              {/each}
            {/if}
            {#if app.connection && app.draft.web}
              <span
                class="chip"
                use:tip={"Read a URL. It cannot run JavaScript, so a page built in the browser comes back empty."}
              >
                web_fetch
              </span>
              {#if app.connection.search}
                <!-- The whole chain, arrowed. A query goes to one of them, but
                     which one depends on whether the ones before it answered,
                     so all of them can see a query and all of them are named. -->
                <span
                  class="chip"
                  use:tip={`Queries are sent to ${app.connection.search}, in that order — the next one only if the one before it cannot answer.`}
                >
                  web_search <b>{app.connection.search}</b>
                </span>
              {:else}
                <span class="none">no search key — add one in Settings</span>
              {/if}
            {/if}
            {#if app.connection && app.draft.tools}
              {#if app.connection.reviewers.length > 0}
                {#each app.connection.reviewers as reviewer (reviewer.name)}
                  <span
                    class="chip"
                    use:tip={`${reviewer.model} — a second opinion on a document. It reads the file and this workspace, never this conversation.`}
                  >
                    review <b>{reviewer.name}</b>
                  </span>
                {/each}
              {:else}
                <span class="none">review: needs a second provider's key</span>
              {/if}
            {/if}
          </div>
        </div>
      {/if}
    </section>
  {/if}

  <section class="sect" bind:this={promptSect}>
    <div class="sect-h">
      <span class="ns-k">System prompt</span>
      {#if compact}
        <!-- Item 612 ("it's saying none? but clearly there is a system
             prompt"): this picks his saved extra, not the whole prompt. -->
        <span class="sub">your extra</span>
        <Hint
          text={agentMode
            ? "The prompt a turn starts with has layers: Claude Code's own system prompt, then Nightloom's — your memory, the project's instructions, the notes index (the Preamble switch), each on the Context page. This picks one of your saved prompts to add after them. None adds nothing; the built-in layers are always there. The pencil edits your saved prompts."
            : "The prompt a turn starts with has layers: Nightloom's preamble — identity, environment, AGENTS.md, the notes index (the Preamble switch) — then this: one of your saved prompts. None adds nothing; the preamble is still sent. The pencil edits your saved prompts."}
        />
      {:else if agentMode}<span class="sub">appended to Claude Code's own</span>{/if}
    </div>
    <div class="row">
      <Dropdown
        class="prompt-select"
        label="System prompt"
        value={app.draft.promptId ?? (custom ? "__custom" : "")}
        onchange={(v) => {
          if (v === "__custom") return; // already showing it
          void usePrompt(v || null);
        }}
        disabled={locked}
        tip={app.draft.system ||
          (agentMode
            ? "Appended to Claude Code's own system prompt."
            : "No system prompt beyond the preamble.")}
        options={[
          { value: "", label: compact ? "None — the built-in layers only" : "None" },
          ...(custom ? [{ value: "__custom", label: "Custom (unsaved)" }] : []),
          ...app.prompts.map((p) => ({ value: p.id, label: p.name })),
        ]}
      />
      <button
        class="icon"
        use:tip={"Saved system prompts"}
        aria-label="Saved system prompts"
        onclick={openPrompts}><Icon name="pencil" size={13} /></button
      >
    </div>
  </section>

  {#if agentMode && !compact}
    <!-- Item 612: under Filament the binary lives in Settings → Subscription
         → Updates, beside the CLI's version. -->
    <!-- The binary at the foot, not the head (review round 1, 2026-09-13):
         it is set once and read never, and the pane used to open on it. -->
    <section class="sect">
      <div class="sect-h"><span class="ns-k">CLI</span></div>
      <div class="row">
        <span class="lbl">Binary</span>
        <input data-no-swap autocorrect="off" autocapitalize="off" spellcheck="false"
          type="text"
          bind:value={app.draft.agentBinary}
          onchange={apply}
          placeholder="claude"
          disabled={locked}
          use:tip={agent?.version ? `${agent.binary} — ${agent.version}` : ""}
        />
        <Hint
          text="The Claude Code CLI to run. Left empty, `claude` is looked for on PATH and then in the usual install locations (~/.local/bin, /opt/homebrew/bin, /usr/local/bin). Give an absolute path if it lives somewhere else."
        />
      </div>
      {#if agent?.version}
        <p class="note indent">found: <code>{agent.binary}</code> — {agent.version}</p>
      {/if}
    </section>
  {/if}

  {#if compact && agentMode}
    <!-- Item 612, his "are they automatically managed? which ones aren't":
         what Nightloom does by itself on this engine, each with its tip.
         Everything above this section is his and stays as set. -->
    <section class="sect managed">
      <div class="sect-h">
        <span class="ns-k">Nightloom handles</span><span class="sub">by itself</span>
        <Hint text="These happen on every turn without a switch. Everything above this section is yours: Nightloom never changes it on its own." />
      </div>
      <ul class="managed-list">
        {#each MANAGED as m (m.name)}
          <li use:tip={m.tip}><span class="mg-name">{m.name}</span><span class="mg-line">{m.line}</span></li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if agentMode && app.agentTurn}
    <section class="sect">
      <div class="sect-h"><span class="ns-k">Last turn</span></div>
      {#if plan}
        <p class="note">plan: {plan}</p>
      {/if}
      {#if agent}
        <!-- The design's Rail board (2026-09-16): what the turn ran with —
             the effort as sent, the fallback as sent, the permission mode
             the CLI reported. Whether the fallback was *used* is not in
             the stream (backlog 076 measured `modelUsage` naming the
             primary alone), so the line names it rather than claiming. -->
        <p class="note">
          effort {agent.effort ?? "default"} · {agent.fallback_model
            ? `fallback ${agent.fallback_model}`
            : "no fallback"}
          {#if agent.permission_mode}
            · <code>{agent.permission_mode}</code>
          {/if}
        </p>
      {/if}
      {#if app.agentTurn.cost_usd != null}
        <p
          class="note"
          use:tip={"What the same turn would have cost on the API. Under a subscription it is not charged — which is the only reading of this number that is true."}
        >
          ≈ ${app.agentTurn.cost_usd.toFixed(4)} on the API — <span class="ok">not charged</span>
        </p>
      {/if}
    </section>
  {/if}

  </fieldset>
  {/if}

  {#if app.connectError}
    <div class="error">{app.connectError}</div>
  {/if}

  <div class="spacer"></div>
  <button class="manage" onclick={openSettings}>
    <Icon name="gear" size={13} />
    Providers, keys &amp; models…
    <Kbd keys="{mod}," />
  </button>
</div>

<style>
  /* Item 657: the chat-owned rows' wrapper adds no box — the rail lays its
     sections out as before — and only disables them, for an aside's card. */
  .chat-own {
    display: contents;
  }
  .aside-head {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--ink2);
  }
  .aside-head b {
    color: var(--ink);
    font-weight: 500;
  }
  .chat-mark {
    margin: 4px 0 -4px;
    font: 500 10px var(--mono);
    letter-spacing: 0.06em;
    color: var(--dim);
  }
  .aside-scope .chat-own > :not(.chat-mark) {
    opacity: 0.55;
  }
  /* Chrome (panel background, left border) belongs to RightRail now;
     this is one pane inside its tab strip. */
  .rail {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 10px 12px 12px;
    overflow-y: auto;
    min-height: 0;
    flex: 1;
    scrollbar-width: thin;
  }

  /* The engine cards. */
  .eng {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .ecard {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    padding: 9px 10px;
    border: 1px solid var(--line2);
    border-radius: 8px;
    background: var(--paper);
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .ecard.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .ecard:disabled {
    cursor: default;
    opacity: 0.6;
  }
  .ecard:focus-visible {
    outline: 1px solid var(--accent);
    outline-offset: 1px;
  }
  .radio {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 1.5px solid var(--line2);
    flex: none;
    margin-top: 2px;
    position: relative;
  }
  .ecard.on .radio {
    border-color: var(--accent);
  }
  .ecard.on .radio::after {
    content: "";
    position: absolute;
    inset: 2.5px;
    border-radius: 50%;
    background: var(--accent);
  }
  .ebody {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }
  .et {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    font-weight: 500;
  }
  .et .ns-pill {
    margin-left: auto;
    font-size: 10px;
    padding: 0 6px;
  }
  .ed {
    font-size: 11.5px;
    line-height: 1.35;
    color: var(--dim);
  }
  .ecard.on .ed {
    color: var(--ink2);
  }

  .status {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    font-family: var(--mono);
    color: var(--dim);
    min-height: 1.2rem;
    overflow: hidden;
  }
  .conn {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex-shrink: 0;
    color: var(--ink2);
  }
  .conn.model {
    color: var(--dim);
    flex-shrink: 1;
  }
  .sep {
    opacity: 0.5;
  }
  .dim {
    color: var(--dim);
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .dot.ok {
    background: var(--done);
  }
  .dot.off {
    background: var(--dim);
  }
  .dot.pending {
    background: var(--accent);
    animation: pulse 1s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
    }
  }

  /* The blue fact card of the agent engine; red when the key is the API's. */
  .ecard-wrap {
    display: contents;
  }
  .off-list {
    margin: 6px 0 0;
    padding-left: 16px;
  }
  .off-list li {
    margin: 2px 0;
  }
  .ncard {
    padding: 7px 9px;
    border-radius: 6px;
    background: var(--live-soft);
    color: var(--live);
    font-size: 11.5px;
    line-height: 1.4;
  }
  .ncard.warn {
    background: var(--failed-soft);
    color: var(--failed);
  }
  .ncard code {
    font-family: var(--mono);
    font-size: 10.5px;
  }

  /* Sections: a small uppercase label with a rule running to the edge. */
  .sect {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .sect-h {
    display: flex;
    align-items: center;
    gap: 10px;
    padding-bottom: 2px;
  }
  .sect-h::after {
    content: "";
    flex: 1;
    height: 1px;
    background: var(--line);
  }
  .sect-h .sub {
    font-size: 11px;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .lbl {
    font-size: 11.5px;
    color: var(--dim);
    width: 56px;
    flex-shrink: 0;
  }
  select,
  input[type="text"],
  /* Subagent rules in words (backlog 291): a box, a line under it. */
  .rules {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0 0 0.5rem;
  }
  .rules-box {
    width: 100%;
    box-sizing: border-box;
    resize: vertical;
    min-height: 72px;
    background: var(--paper);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 6px 8px;
    font-size: 12.5px;
    line-height: 1.4;
    font-family: inherit;
  }
  .rules-foot {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .rules-foot .note {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  /* Backlog 291: the exact limits, folded; the summary says what is on. */
  .exact {
    margin: 0 0 0.5rem;
  }
  .exact > summary {
    display: flex;
    align-items: baseline;
    gap: 8px;
    cursor: pointer;
    font-size: 12px;
    color: var(--ink);
    padding: 2px 0;
  }
  .exact > summary::-webkit-details-marker {
    display: none;
  }
  .exact > summary::before {
    content: "▸";
    color: var(--dim);
    font-size: 10px;
  }
  .exact[open] > summary::before {
    content: "▾";
  }
  .exact-sum {
    flex: 1;
    min-width: 0;
    font-size: 11px;
    line-height: 1.4;
    color: var(--dim);
  }
  .exact[open] > summary {
    margin-bottom: 4px;
  }
  .exact[open] .exact-sum {
    display: none;
  }
  /* The subagent limits (backlog 165): seven small numbers in a grid. */
  .limits-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 0.25rem 0.4rem;
    margin: 0 0 0.5rem;
  }
  .limit {
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
    font-size: 0.72rem;
    color: var(--muted);
  }
  .limit input[type="number"] {
    width: 100%;
    min-width: 0;
  }
  /* Backlog 253: the per-limit switch, a size down from the rail's. */
  .limit-k {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.25rem;
  }
  .sw.mini {
    width: 20px;
    height: 11px;
  }
  .sw.mini::after {
    top: 1.5px;
    left: 1.5px;
    width: 8px;
    height: 8px;
  }
  .sw.mini:checked::after {
    transform: translateX(9px);
  }
  .limit.off input[type="number"] {
    opacity: 0.45;
    text-decoration: line-through;
  }
  /* The subagents' model (backlog 165, pass 2): one select on its row. */
  .limits-model {
    margin: 0 0 0.5rem;
  }
  /* Nightshift 1024: the helper-model table under "Subagents use". */
  .helper-table {
    list-style: none;
    margin: -0.25rem 0 0.5rem;
    padding: 0;
    font-size: 11px;
    line-height: 1.45;
    color: var(--dim);
  }
  .helper-table li {
    display: flex;
    gap: 0.5rem;
    justify-content: space-between;
  }
  .helper-table .m {
    color: var(--ink);
    flex-shrink: 0;
  }
  /* Item 1342: the app's own dropdown fills its row, as the select did. */
  .limits-model :global(.limits-model-select),
  .row :global(.prompt-select) {
    flex: 1;
    min-width: 0;
    font-size: 12px;
  }
  input[type="number"] {
    background: var(--paper);
    color: var(--ink);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 5px 8px;
    font-size: 12.5px;
    font-family: inherit;
    width: 100%;
    min-width: 0;
  }
  .fld-wrap {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
  }
  .lock {
    position: absolute;
    left: 8px;
    top: 50%;
    transform: translateY(-50%);
    color: var(--dim);
    display: inline-flex;
    pointer-events: none;
  }
  .path {
    font-family: var(--mono);
    font-size: 11.5px;
    text-overflow: ellipsis;
  }
  .path.locked {
    padding-left: 26px;
  }
  /* A Chat's folder row (backlog 102): the sentence where the field is,
     in the field's shape, dimmed. */
  .dim-path {
    font-family: inherit;
    color: var(--dim);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 5px 8px;
    font-size: 11.5px;
    width: 100%;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
  }
  .dim-path.locked {
    padding-left: 8px;
  }
  /* The kind row under the engine cards (backlog 102): the name in the
     ink, the one-line gloss under it in the dim. */
  .kind-row {
    padding: 8px 0 0;
  }
  .kind-name {
    flex: 1;
    font-size: 12.5px;
  }
  .kind-line {
    margin: 2px 0 8px 64px;
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--dim);
  }
  /* The picker (backlog 144): two rows in the sidebar menu's shape — a
     dot, the name, the one-line gloss — and the confirm line under them. */
  .kind-pick {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 4px 0 6px 64px;
  }
  .kind-opt {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    padding: 4px 6px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .kind-opt.on {
    border-color: var(--line2);
    background: var(--accent-soft);
  }
  .kind-opt:disabled {
    cursor: default;
    opacity: 0.6;
  }
  .kind-opt:focus-visible {
    outline: 1px solid var(--accent);
    outline-offset: 1px;
  }
  .kind-opt .kind-line {
    margin: 1px 0 0;
  }
  .kind-glyph {
    flex: none;
    width: 12px;
    font-size: 10px;
    line-height: 18px;
    color: var(--accent);
  }
  .kind-text {
    display: flex;
    flex-direction: column;
  }
  .kind-opt-name {
    font-size: 12.5px;
  }
  .kind-tag {
    font-size: 10.5px;
    color: var(--dim);
    margin-left: 4px;
  }
  .kind-confirm {
    margin: 0 0 8px 64px;
    padding: 8px 10px;
    border: 1px solid var(--line2);
    border-radius: 8px;
    background: var(--paper);
  }
  .kind-confirm-line {
    margin: 0 0 8px;
    font-size: 11.5px;
    line-height: 1.45;
    color: var(--dim);
  }
  .kind-confirm-line strong {
    color: var(--ink);
    font-weight: 600;
  }
  .kind-confirm-btns {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }
  .kind-note {
    margin-top: 0;
  }
  /* Extra folders (backlog 143): a list under the Folder row, each with its
     alias, path, source and an ×; the add buttons under it. */
  .fold-row {
    align-items: flex-start;
  }
  .fold-list {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .fold-item {
    display: flex;
    gap: 6px;
    align-items: center;
    min-width: 0;
    font-size: 11.5px;
  }
  .fold-alias {
    flex: none;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--ink2);
  }
  .fold-path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
    color: var(--ink);
  }
  .fold-src {
    flex: none;
    font-size: 10.5px;
    color: var(--dim);
  }
  .fold-x {
    flex: none;
    border: none;
    background: none;
    color: var(--dim);
    font: inherit;
    font-size: 13px;
    line-height: 1;
    cursor: pointer;
    padding: 0 2px;
  }
  .fold-x:hover:not(:disabled) {
    color: var(--ink);
  }
  .fold-none {
    font-size: 11.5px;
  }
  .fold-refused .fold-src {
    color: var(--error);
  }
  .fold-add {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: 2px;
  }
  /* rtl keeps the tail of a long path visible — the leaf folder is the part
     worth reading, and it is the part ltr clips. Only on the read-only
     (project-set) field: it puts the caret at the wrong end while typing. */
  .path.tail {
    direction: rtl;
    text-align: left;
  }
  select:focus,
  input:focus {
    outline: none;
    border-color: var(--accent);
  }
  select:disabled,
  input:disabled {
    opacity: 0.55;
  }
  .note.indent {
    padding-left: 64px;
  }

  /* Provider pills: the dot is the key. */
  .pv {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .pv .p {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 9px;
    border: 1px solid var(--line2);
    border-radius: 999px;
    font: inherit;
    font-size: 12px;
    color: var(--ink2);
    background: var(--paper);
    cursor: pointer;
  }
  .pv .p .d {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--done);
  }
  .pv .p .d.no {
    background: var(--line2);
  }
  .pv .p.on {
    border-color: var(--accent);
    color: var(--ink);
    background: var(--accent-soft);
  }
  .pv .p.dis {
    opacity: 0.5;
    cursor: default;
  }
  .pv .p:disabled:not(.dis) {
    cursor: default;
  }
  .pv .p:hover:not(:disabled) {
    border-color: var(--dim);
  }
  /* The key cap inside a pill: smaller than the list's, no bottom lip. */
  .pv .p :global(.kbd) {
    height: 15px;
    min-width: 15px;
    padding: 0 3px;
    font-size: 9.5px;
    border-bottom-width: 1px;
    margin-left: 1px;
  }
  .more.bare {
    padding: 0 2px;
    border-top: none;
    display: flex;
    justify-content: flex-end;
    font-size: 11px;
    color: var(--dim);
  }

  /* The model list: radio rows. */
  .ml {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line2);
    border-radius: 8px;
    background: var(--paper);
    overflow: hidden;
  }
  .mfilter {
    border: none !important;
    border-bottom: 1px solid var(--line) !important;
    border-radius: 0 !important;
    background: transparent !important;
  }
  .ml .r {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border: none;
    border-top: 1px solid var(--line);
    background: transparent;
    color: var(--ink2);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
    width: 100%;
  }
  .ml .r:first-child {
    border-top: none;
  }
  .ml .r:hover:not(:disabled) {
    color: var(--ink);
  }
  .ml .r:disabled {
    cursor: default;
  }
  .ml .r .rad {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1.5px solid var(--line2);
    flex: none;
    position: relative;
  }
  .ml .r.on {
    background: var(--accent-soft);
    color: var(--ink);
  }
  .ml .r.on .rad {
    border-color: var(--accent);
  }
  .ml .r.on .rad::after {
    content: "";
    position: absolute;
    inset: 2px;
    border-radius: 50%;
    background: var(--accent);
  }
  .ml .r .id {
    font-family: var(--mono);
    font-size: 11.5px;
    flex: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ml .r .cx {
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--dim);
    min-width: 30px;
    text-align: right;
  }
  .ml .more {
    padding: 6px 10px;
    font-size: 11px;
    color: var(--dim);
    border-top: 1px solid var(--line);
    display: flex;
    justify-content: flex-end;
  }
  /* The instructions row under the list: the id the pencil opens a file for. */
  .mi .mi-id {
    flex: 1;
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--ink2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mi .mi-id.dim {
    font-family: inherit;
    color: var(--dim);
  }

  /* Thinking as a segmented control. */
  .segs {
    display: flex;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--line2);
    border-radius: 8px;
    background: var(--paper);
  }
  .segs button {
    flex: 1;
    padding: 4px 4px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--dim);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .segs button:hover:not(:disabled) {
    color: var(--ink);
  }
  .segs button.on {
    background: var(--accent);
    color: var(--paper);
    font-weight: 500;
  }
  .segs button:disabled {
    cursor: default;
    opacity: 0.6;
  }
  /* The approval segment (backlogs 084, 085): Off reads as the warning
     it is when it is the position chosen. */
  .segs button.on.off {
    background: var(--error);
  }
  .approval {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .approval .swq {
    cursor: default;
  }
  /* A labelled control under Behaviour (the design's Rail board): the
     label row with its `?`, the segment or pills, the line under it. */
  .ctl {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .ctl .swq {
    cursor: default;
  }
  /* The Effort segment's *default* position names the model's own value
     (board 3b revised, 2026-09-16): wider than the levels, the value dim
     beside the word, italic and fainter while it is unknown. */
  .segs button.d {
    flex: 1.6;
  }
  .segs .dv {
    font-size: 10.5px;
    opacity: 0.75;
  }
  .segs .dv.unk {
    font-style: italic;
    opacity: 0.6;
  }

  /* Switch rows: the label, its `?`, the pill. */
  .swq {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 0;
    cursor: pointer;
  }
  .swq .t {
    font-size: 12.5px;
    color: var(--ink);
    flex: 1;
  }
  .swq.sub,
  .sub-note {
    margin-left: 2px;
    padding-left: 12px;
    border-left: 2px solid var(--line);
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
  .sw:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .warn {
    margin: 0;
    font-size: 11px;
    line-height: 1.35;
    color: var(--error);
    opacity: 0.85;
  }
  .warn code {
    font-family: var(--mono);
    font-size: 10.5px;
  }
  /* A statement of fact about the connection, where .warn is a caution. */
  .note {
    margin: 0;
    font-size: 11px;
    line-height: 1.35;
    color: var(--dim);
  }
  .note .ok {
    color: var(--done);
  }
  /* `anywhere` rather than `break-word`: a Windows path has no space and no
     hyphen to break at, so without it the longest run sets the rail's width
     and the whole column grows a horizontal scrollbar. */
  .note code {
    font-family: var(--mono);
    font-size: 10.5px;
    overflow-wrap: anywhere;
  }

  .icon {
    background: transparent;
    border: 1px solid var(--line2);
    border-radius: 6px;
    color: var(--dim);
    padding: 6px 8px;
    cursor: pointer;
    flex-shrink: 0;
    display: inline-flex;
  }
  .icon:hover {
    color: var(--accent);
    border-color: var(--accent);
  }

  .reach-row {
    align-items: flex-start;
  }
  .reach-row .lbl {
    padding-top: 2px;
  }
  .none {
    font-size: 11px;
    color: var(--dim);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    min-width: 0;
  }
  .chip {
    display: inline-flex;
    align-items: baseline;
    gap: 4px;
    font-size: 11px;
    color: var(--ink2);
    background: var(--paper);
    border: 1px solid var(--line2);
    border-radius: 999px;
    padding: 1px 8px;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip b {
    font-weight: 600;
    color: var(--ink);
    font-family: var(--mono);
    font-size: 10.5px;
  }
  .chip.failed,
  .chip.failed b {
    color: var(--error);
    border-color: rgba(246, 109, 124, 0.35);
  }

  .error {
    color: var(--error);
    background: rgba(246, 109, 124, 0.08);
    border: 1px solid rgba(246, 109, 124, 0.3);
    border-radius: 6px;
    padding: 0.4rem 0.5rem;
    font-size: 0.72rem;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .spacer {
    flex: 1;
    min-height: 0.25rem;
  }
  .manage {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 7px 14px;
    border-radius: 6px;
    border: 1px solid var(--line2);
    background: var(--sheet);
    color: var(--ink);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
    flex: none;
  }
  .manage:hover {
    border-color: var(--dim);
  }
  /* A pill's model number (item 511), dim beside its alias. */
  .p .num {
    color: var(--dim);
    font-size: 0.9em;
  }

  /* Filament IV, item 577 (his "the menu that opens when u click 'claude
     code * subscription'", 2026-11-10): stage 6's menus grammar (item 570)
     on this pane — ruled mono titles with the note after the rule, the
     engine and kind choices as two-line radio rows (the chosen one on the
     control fill, its ring amber), flat mono keys, the chosen pill,
     segment and model row on the control fill rather than the accent
     block. Look only: no markup but the hidden-under-Classic Engine
     title. Behind `:where(:root:not([data-layout="classic"]))`; the rules
     above are Classic's, untouched. */
  .eng-h {
    display: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .eng-h {
    display: flex;
    margin-bottom: -6px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .sect-h {
    gap: 8px;
    padding: 2px 0 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .sect-h .ns-k {
    font: 500 10px var(--mono);
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--ink2);
    flex: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .sect-h::after {
    order: 1;
    flex: 1 1 12px;
    min-width: 12px;
    background: var(--line2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .sect-h .sub {
    order: 2;
    font-family: var(--mono);
    font-size: 10.5px;
    min-width: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .sect-h > :global(*:not(.ns-k):not(.sub)) {
    order: 3;
  }
  /* The engine: two radio rows, the name over its grey line. */
  :global(:where(:root:not([data-layout="classic"]))) .eng {
    gap: 1px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ecard {
    gap: 10px;
    padding: 7px 10px;
    border: none;
    border-radius: var(--r1);
    background: transparent;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ecard:hover:not(:disabled) {
    background: var(--well);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ecard.on {
    background: var(--well);
  }
  :global(:where(:root:not([data-layout="classic"]))) .radio {
    width: 9px;
    height: 9px;
    margin: 4px 2px 0;
    border: 1.5px solid var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ecard.on .radio {
    border-color: var(--accent);
    background: radial-gradient(circle, var(--accent) 0 2.5px, transparent 3px);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ecard.on .radio::after {
    content: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .et {
    font-weight: 400;
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ecard.on .et {
    font-weight: 500;
  }
  :global(:where(:root:not([data-layout="classic"]))) .et .ns-pill {
    border: none;
    background: transparent;
    padding: 0;
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ed {
    font-size: 11.5px;
  }
  /* The kind: a ruled title (the kind now after the rule), then the same
     radio rows, full width. */
  :global(:where(:root:not([data-layout="classic"]))) .kind-row {
    gap: 8px;
    padding: 4px 0 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-row .lbl {
    width: auto;
    flex: none;
    font: 500 10px var(--mono);
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--ink2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-row::after {
    content: "";
    order: 1;
    flex: 1 1 12px;
    min-width: 12px;
    height: 1px;
    background: var(--line2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-name {
    order: 2;
    flex: none;
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-row > :global(*:not(.lbl):not(.kind-name)) {
    order: 3;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-pick {
    gap: 1px;
    margin: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-opt {
    gap: 10px;
    padding: 6px 10px;
    border: none;
    border-radius: var(--r1);
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-opt:hover:not(:disabled) {
    background: var(--well);
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-opt.on {
    background: var(--well);
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-glyph {
    font-size: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 13px;
    height: 17px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-glyph::before {
    content: "";
    width: 9px;
    height: 9px;
    border-radius: 50%;
    border: 1.5px solid var(--dim);
    box-sizing: border-box;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-opt.on .kind-glyph::before {
    border-color: var(--accent);
    background: radial-gradient(circle, var(--accent) 0 2px, transparent 2.5px);
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-opt-name {
    font-size: 13px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-opt.on .kind-opt-name {
    font-weight: 500;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-confirm,
  :global(:where(:root:not([data-layout="classic"]))) .kind-line.kind-note {
    margin-left: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-confirm {
    background: var(--well);
    border-radius: var(--r1);
  }
  /* Pills: the chosen one on the control fill, keys flat. */
  :global(:where(:root:not([data-layout="classic"]))) .pv .p {
    background: var(--well);
  }
  :global(:where(:root:not([data-layout="classic"]))) .pv .p.on {
    background: var(--well2);
    border-color: var(--accent);
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .pv .p :global(.kbd) {
    border: none;
    background: transparent;
    padding: 0;
    min-width: 0;
    height: auto;
    color: var(--dim);
    font-size: 10px;
  }
  /* The API engine's model list: radio rows on the card, the chosen row
     on the control fill with the accent tick. */
  :global(:where(:root:not([data-layout="classic"]))) .ml {
    border-radius: var(--r1);
    background: var(--well);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ml .r {
    border-top-color: var(--line);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ml .r:hover:not(:disabled) {
    background: var(--well2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ml .r.on {
    background: var(--well2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ml .r.on::after {
    content: "✓";
    color: var(--accent);
    font-size: 12px;
    width: 12px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ml .r :global(.kbd) {
    border: none;
    background: transparent;
    padding: 0;
    min-width: 0;
    height: auto;
    color: var(--dim);
    font-size: 10.5px;
  }
  /* Segments (Thinking, Approval, Effort): the chosen one on the control
     fill, never the accent block (the accent block means the main action). */
  :global(:where(:root:not([data-layout="classic"]))) .segs {
    border-radius: var(--r1);
    background: var(--well);
  }
  :global(:where(:root:not([data-layout="classic"]))) .segs button {
    border-radius: calc(var(--r1) - 2px);
    color: var(--ink2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .segs button.on {
    background: var(--well2);
    color: var(--ink);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  /* Effort in the Filament popover (wave 6, w5v): six positions at equal widths cut "default · high"
     and "medium" to an ellipsis; each takes its text's width instead, the spare split evenly. */
  :global(:where(:root:not([data-layout="classic"]))) .segs.eff button {
    flex: 1 1 auto;
    padding: 4px 3px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .segs button.on.off {
    background: var(--failed-soft);
    color: var(--failed);
    box-shadow: inset 0 0 0 1px var(--failed);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ml .mfilter {
    font-family: var(--mono);
  }

  /* Item 612 — the condensed Model tab (Filament only; Classic keeps
     today's rail). The engine and kind as two one-line choices side by
     side, their descriptions in the `?`; the quiet status line hidden; the
     subagent and folder folds as ruled sub-titles; the "Nightloom handles"
     list. Markup changes are gated on `compact` in the script. */
  .status.quiet,
  .grp-h,
  .managed-list {
    display: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .eng {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ecard {
    gap: 8px;
    padding: 6px 8px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ecard .ed {
    display: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .et {
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .et .ns-pill {
    margin-left: 0;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-pick {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-opt {
    gap: 8px;
    padding: 6px 8px;
    align-items: center;
  }
  :global(:where(:root:not([data-layout="classic"]))) .kind-opt .kind-line {
    display: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .grp-h {
    display: flex;
    margin-top: 6px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .approval {
    margin-top: 2px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .subs {
    margin: 2px 0 0;
    padding: 6px 8px;
    border-radius: var(--r1);
    background: var(--well);
  }
  :global(:where(:root:not([data-layout="classic"]))) .subs > summary {
    font-size: 12.5px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .subs[open] > summary {
    margin-bottom: 8px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .subs .exact {
    margin: 6px 0 4px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .subs .limits-model {
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .subs .limits-model .lbl {
    width: auto;
  }
  :global(:where(:root:not([data-layout="classic"]))) .rules-ptr {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin: 0 0 6px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .ws-row .ws-path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--ink);
  }
  :global(:where(:root:not([data-layout="classic"]))) .ws-row .ws-path.dim {
    color: var(--dim);
  }
  :global(:where(:root:not([data-layout="classic"]))) .subs.folders .fold-row .lbl {
    display: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .managed-list {
    display: flex;
    flex-direction: column;
    gap: 3px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  :global(:where(:root:not([data-layout="classic"]))) .managed-list li {
    display: flex;
    gap: 8px;
    align-items: baseline;
    font-size: 11.5px;
    line-height: 1.35;
    cursor: default;
  }
  :global(:where(:root:not([data-layout="classic"]))) .mg-name {
    flex: none;
    width: 96px;
    color: var(--ink2);
  }
  :global(:where(:root:not([data-layout="classic"]))) .mg-line {
    flex: 1;
    min-width: 0;
    color: var(--dim);
  }
</style>
