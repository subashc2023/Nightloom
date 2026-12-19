import type { HomeRoute, RoutePick, RoutesReply } from "./homeRoutes";
import { invoke } from "@tauri-apps/api/core";
import type {
  AsideResult,
  FlatAlarm,
  EditedAttachments,
  AsideSendOptions,
  ClaudeAuthStatus,
  CliStatus,
  CliUpdateResult,
  AgentConnectArgs,
  AgentTurnResult,
  ApprovalDecision,
  Blocker,
  BlockerList,
  CaptureReport,
  BackfillStatus,
  ChatKind,
  ChatMode,
  CompactResult,
  ConnectArgs,
  CouncilTurnRow,
  ProviderCredit,
  ConnectResult,
  DocumentInput,
  FileInput,
  DreamReport,
  FolderGrant,
  ImageInput,
  ImportSummary,
  ItemList,
  KnowledgeInfo,
  LinkGraph,
  Morning,
  MorningPage,
  Note,
  NoteEntry,
  NoteScope,
  NightshiftRow,
  Plan,
  PendingLaunch,
  NightshiftUsage,
  InterviewView,
  InterviewWritten,
  ProjectInfo,
  ProjectsFolderInfo,
  NewProjectPath,
  UsageSummary,
  PlanUsage,
  PlanPace,
  TurnBudget,
  CapMode,
  Checkpoint,
  CliMemoryFile,
  CliPromptSnapshot,
  LayerChoice,
  PendingView,
  EditableLayer,
  PromptLayer,
  PromptLayersInfo,
  ProposalEntry,
  ProposalNotice,
  ProposalScope,
  ProviderInfo,
  DreamCommit,
  MemoryCommit,
  OutsideSync,
  AppliedNotice,
  BuildStamp,
  TidyOutcome,
  ThreadInfo,
  ThreadTidy,
  ThreadUpkeep,
  RevertPreview,
  SearchBackendInfo,
  ShiftSummary,
  ContextEdit,
  MessageEdit,
  RemoteStatus,
  SessionEvent,
  SessionMeta,
  SearchResult,
  SearchScope,
  TurnResult,
  WireView,
} from "./types";
import { aimArgs, type Aim } from "./aim";
import type { CouncilRequest } from "./council";
import type { ForYouRow } from "./forYou";
import type { PriorExchange } from "./noteEdit";
import type { TurnUsageLine } from "./replyUsage";
import { cleanPassage, shownText } from "./keep";
import type { HomeFeed, HomeInfo, HomeReach } from "./home";
import type { HomeSource, SourceId } from "./homeSources";

// All backend errors reject with a plain string.

export function providers(): Promise<ProviderInfo[]> {
  return invoke("providers");
}

/** Store an API key in the OS credential store (empty key clears it). */
export function setApiKey(provider: string, key: string): Promise<null> {
  return invoke("set_api_key", { provider, key });
}

export function clearApiKey(provider: string): Promise<null> {
  return invoke("clear_api_key", { provider });
}

/** Model ids the provider's API currently offers. */
export function listModels(
  provider: string,
  baseUrl?: string,
): Promise<string[]> {
  return invoke("list_models", { provider, baseUrl });
}

/** Context windows for `models` on `provider`, null where the table is silent. */
export function contextLimits(
  provider: string,
  models: string[],
): Promise<(number | null)[]> {
  return invoke("context_limits", { provider, models });
}

/** The draft's exact token count on `provider` (backlog 155); null where the
 *  provider has no counter Nightloom asks. Rejects on no key or a failed call. */
export function countDraftTokens(
  provider: string,
  model: string | undefined,
  text: string,
): Promise<number | null> {
  return invoke("count_draft_tokens", { provider, model, text });
}

/** Rewind to the turn at log index `to`; resolves with the new transcript.
 *  `at`, when given, is when the message at `to` was sent: the backend aims
 *  at that message even when the window's list is out of step with the log
 *  (as `editMessage`'s, backlog 361). */
export function rewind(to: number, at?: string): Promise<SessionEvent[]> {
  return invoke("rewind", at ? { to, at } : { to });
}

/**
 * Lift the rewind recorded at log index `of` — the undo of a rewind
 * (nightshift backlog 064); resolves with the new transcript. On Claude
 * Code the chat goes back to resuming the CLI file the rewind was cut
 * from, which is still on disk.
 */
export function unrewind(of: number): Promise<SessionEvent[]> {
  return invoke("unrewind", { of });
}

export function connect(args: ConnectArgs): Promise<ConnectResult> {
  return invoke("connect", {
    provider: args.provider,
    model: args.model,
    baseUrl: args.baseUrl,
    thinking: args.thinking,
    system: args.system,
    tools: args.tools,
    preamble: args.preamble,
    sidecar: args.sidecar,
    approval: args.approval,
    web: args.web,
    selfCompact: args.selfCompact,
    knowledge: args.knowledge,
    workspace: args.workspace,
  });
}

/**
 * Connect the Claude Code engine. Rejects if the binary will not run, which
 * is where that failure belongs: the alternative is a turn that dies with a
 * process error the first time the user sends anything.
 */
export function connectAgent(args: AgentConnectArgs): Promise<ConnectResult> {
  return invoke("connect_agent", {
    binary: args.binary,
    model: args.model,
    workspace: args.workspace,
    tools: args.tools,
    approval: args.approval,
    safeMode: args.safeMode,
    budget: args.budget,
    system: args.system,
    preamble: args.preamble,
    ask: args.ask,
    plan: args.plan,
    promptSuggestions: args.promptSuggestions,
    effort: args.effort,
    fallbackModel: args.fallbackModel,
    subagentsAuto: args.subagentsAuto,
    limits: args.limits,
    forkMode: args.forkMode,
    claudeAiConnectors: args.claudeAiConnectors,
    claudeAiBlocked: args.claudeAiBlocked,
    browser: args.browser,
    cold: args.cold,
    autoLayers: args.autoLayers,
    updateNow: args.updateNow,
    subagentRules: args.subagentRules,
  });
}

/**
 * Run one turn on the agent engine. Streams the same `turn-event`s the
 * provider path does, which is what lets the transcript render both without
 * knowing which produced a turn. Attachments take the same shape `send`
 * takes; the backend hands them to the CLI on stdin rather than argv.
 */
export function sendAgent(
  text: string,
  images?: ImageInput[],
  documents?: DocumentInput[],
  council?: CouncilRequest,
  stopKey?: string,
  spoken?: boolean,
  files?: FileInput[],
  target?: { chat: string; project: string | null },
): Promise<AgentTurnResult> {
  // `stopKey` (backlog 159, A3): the window's name for this turn, which a
  // Stop can use before the turn's first event names its chat. `spoken`
  // (item 246 wave 3): said aloud on the phone — answered for the ear.
  // `files` (item 277): saved in the chat's folder, named in the message.
  // `target` (blocker 1467): a queued message sent in the background goes
  // to that chat, in its project, or is refused — never the open chat.
  return invoke("send_agent", {
    text,
    images,
    documents,
    council,
    stopKey,
    spoken,
    files,
    chat: target?.chat,
    project: target?.project ?? undefined,
  });
}

/** What an office file became (item 277): a PDF, or its text. */
export interface PreparedOffice {
  media_type: string;
  name: string;
  data: string;
  via: "pdf" | "text";
  count: number | null;
  note: string | null;
  /** SHA-256 (hex) of the office file itself (item 428): Keep finds the
   *  same file kept before by this, its PDF differing on every run. */
  source_sha256?: string;
  /** Parts 2..n when the PDF was split to fit its limits (item 868); this
   *  one is part 1. Absent otherwise. */
  more?: PreparedOffice[];
}

/** What one PDF must fit (item 868): the engine's base64 cap, the API's
 *  pages. Over it, the backend shrinks pictures and then splits a deck. */
export interface PdfLimits {
  maxBase64?: number;
  maxPages?: number;
}

/** An office file as a PDF (LibreOffice) or its text; `textOnly` skips the
 *  converter — for a PDF that came out over the engine's cap. */
export function prepareOfficeAttachment(
  name: string,
  data: string,
  textOnly = false,
  limits: PdfLimits = {},
): Promise<PreparedOffice> {
  return invoke("prepare_office_attachment", {
    name,
    data,
    textOnly,
    maxBase64: limits.maxBase64 ?? null,
    maxPages: limits.maxPages ?? null,
  });
}

/** Whether LibreOffice is installed: an office file becomes a PDF. */
export function officeConverter(): Promise<boolean> {
  return invoke("office_converter");
}

/** A PDF's page count (item 491), or null when none is found. */
export function pdfPages(data: string): Promise<number | null> {
  return invoke("pdf_pages", { data });
}

/** A draft's long PDF kept on disk (item 491); its id. */
export function stashDraftFile(data: string): Promise<string> {
  return invoke("stash_draft_file", { data });
}

/** Item 491 follow-up: delete the draft copies over 30 days old that no
 *  id in `keep` names; what was done. */
export function pruneDraftFiles(keep: string[]): Promise<{ removed: number; kept: number; freed: number }> {
  return invoke("prune_draft_files", { keep });
}

/** Item 975: files attached to a question card's answer, saved in the
 *  chat's attachments folder under `workspace`; the note naming their
 *  paths, which the answer carries ("" for none). */
export function saveAnswerFiles(workspace: string, chat: string, files: { name: string; data: string }[]): Promise<string> {
  return invoke("save_answer_files", { workspace, chat, files });
}

/** A kept draft file's bytes (base64) by its id. */
export function readDraftFile(id: string): Promise<string> {
  return invoke("read_draft_file", { id });
}

/** Where a kept attachment went (item 306): `rel` as the system prompt
 *  lists it (`files/deck.pdf`); `already` when those bytes were there. */
export interface KeptFile {
  path: string;
  rel: string;
  already: boolean;
}

/** "Keep in project" (item 306): the bytes the model was sent (`data`), or
 *  a file the Claude Code engine saved in a chat's folder (`path`), copied
 *  into the open project's `.agents/files/` — never over another file. */
export function keepAttachment(
  name: string,
  mediaType: string,
  from: { data: string } | { path: string },
  dir?: string,
  // Item 428: the SHA-256 of the office file `data` was converted from.
  source?: string,
): Promise<KeptFile> {
  // Item 414: `dir` (a folder under `files/`) only for a zip's entries.
  return invoke("keep_attachment", {
    name,
    mediaType,
    ...from,
    ...(dir ? { dir } : {}),
    ...(source ? { source } : {}),
  });
}

/** A dropped zip, read (item 414): the folder under `files/` it unpacks
 *  into, its safe entries (`path` under that folder, bytes as base64), and
 *  what was left out (system files, paths that escape, too large). */
export interface UnpackedZip {
  folder: string;
  files: { path: string; data: string }[];
  skipped: { name: string; why: string }[];
}
export function unpackZip(name: string, data: string, folder?: string): Promise<UnpackedZip> {
  // Item 492: `folder`, the notes folder it was dropped on — its folder is
  // named free there instead of in `files/`.
  return invoke("unpack_zip", { name, data, ...(folder !== undefined ? { folder } : {}) });
}

/** Item 492: what came of a keep into a notes folder — kept (`replaced`:
 *  where the old file went in the notes trash, for a Replace), or the name
 *  is taken by other bytes and nothing was written (`both`: the name Keep
 *  both would use). */
export type Landing =
  | { kind: "kept"; path: string; rel: string; already: boolean; replaced?: string }
  | { kind: "taken"; rel: string; both: string };

/** Item 492: keep bytes in the notes folder `folder` (docspace-relative:
 *  `people`, `files/bundle`). `clash`: "ask" answers `taken` on a clash. */
export function keepInFolder(
  name: string,
  mediaType: string,
  data: string,
  folder: string,
  clash: "ask" | "both" | "replace",
  source?: string,
): Promise<Landing> {
  return invoke("keep_in_folder", { name, mediaType, data, folder, clash, ...(source ? { source } : {}) });
}

/** Item 498: an image the note toolbar inserts, kept in `folder` (the
 *  `attachments/` beside the note) of the note's own store, project notes
 *  or the vault; a name taken by other bytes is numbered. */
export function keepNoteFile(
  scope: NoteScope,
  folder: string,
  name: string,
  mediaType: string,
  data: string,
): Promise<Landing> {
  return invoke("keep_note_file", { scope, folder, name, mediaType, data });
}

/**
 * The recent council turns across the chats of the open project
 * (nightshift backlog 149): each chat's `<council>` records, newest first,
 * for Settings → Council's table.
 */
export function councilTurns(limit = 30): Promise<CouncilTurnRow[]> {
  return invoke("council_turns", { limit });
}

/**
 * What each provider says is left on its key (backlog 149, blocker 244):
 * OpenRouter's credits endpoint where a key is stored; the others say
 * `not exposed`.
 */
export function providerCredits(): Promise<ProviderCredit[]> {
  return invoke("provider_credits");
}

/**
 * A side question on the open chat's warm cache, kept out of it (nightshift
 * backlog 081): the CLI's `/btw`, done as a throwaway fork. Rejects with a
 * sentence when the chat has no Claude Code session yet. `seq` is the
 * card's number, echoed on each `aside-delta` event while the answer
 * streams (nightshift backlog 128).
 */
export function askAside(text: string, seq: number, opts: AsideSendOptions = {}): Promise<AsideResult> {
  // Only what is set crosses (backlog 283): an older call stays `{ text, seq }`.
  const extra: Record<string, unknown> = {};
  if (opts.images?.length) extra.images = opts.images;
  if (opts.documents?.length) extra.documents = opts.documents;
  if (opts.files?.length) extra.files = opts.files;
  if (opts.model != null) extra.model = opts.model;
  if (opts.effort != null) extra.effort = opts.effort;
  if (opts.aside) extra.aside = opts.aside;
  // Item 1056 (blocker 2392): Council and Fork helpers from here, in an aside.
  if (opts.council) extra.council = opts.council;
  if (opts.fork) extra.fork = opts.fork;
  // Item 1265: a Claude Code aside is pinned — its own session, where it branched.
  if (opts.pin) extra.pin = opts.pin;
  // Item 1274: the aside's own chat (and its project), never "whichever chat is open".
  if (opts.chat) {
    extra.chat = opts.chat;
    if (opts.project != null) extra.project = opts.project;
  }
  return invoke("ask_aside", { text, seq, ...extra });
}

/** Item 1265: a past aside deleted for good — its own CLI session file goes to Nightloom's trash. */
export function trashAsideSession(session: string, chat: string | null = null): Promise<void> {
  // Item 1274: the session's folder is its own chat's, not the open one's.
  return invoke("trash_aside_session", chat ? { session, chat } : { session });
}

/** His answer on an aside's approval card (item 919): written to that
 *  aside's own place, never the chat's. */
export function answerAsideAsk(
  seq: number,
  id: string,
  decision: "allow" | "deny",
  reason?: string,
  /** Item 982: the allow's `updatedInput` — a question card's answers, as `approveCall` sends them. */
  answer?: unknown,
): Promise<void> {
  return invoke("answer_aside_ask", { seq, id, decision, reason: reason ?? null, answer: answer ?? null });
}

/**
 * Interrupt the aside, if any (review F13, 2026-09-16): the × on the aside
 * card. Reaches an aside still waiting behind a running turn as well as one
 * that is running, and leaves the turn alone; `askAside` then rejects with
 * "the aside was cancelled" or resolves with an interrupted answer. Since
 * backlog 176 it names the exchange (`seq`): only that one stops.
 */
export function cancelAside(seq: number): Promise<null> {
  return invoke("cancel_aside", { seq });
}

/** Item 1044: a chat's aside threads written whole beside the chat (the
 *  stored form `asideServer.ts` builds), the copy the away server mirrors. */
export function saveChatAsides(chat: string, doc: unknown): Promise<null> {
  return invoke("save_chat_asides", { chat, doc });
}

/** Item 1044: a chat's aside threads as written beside it; null if none. */
export function loadChatAsides(chat: string): Promise<unknown> {
  return invoke("load_chat_asides", { chat });
}

/** Item 1044, phase 2: the away server's aside exchanges for `chat`, as the sync's pull brought them down
 *  (`aside_store::AWAY_FILE`); null when none came. */
export function loadAwayAsides(chat: string): Promise<unknown> {
  return invoke("load_away_asides", { chat });
}

/** Item 1057: the open chat's prefix parts changed since its newest turn
 *  (non-empty: its context figure is from before a prompt change). */
export function promptChangedSinceReply(chat: string): Promise<string[]> {
  return invoke("prompt_changed_since_reply", { chat });
}

/** How one note-edit turn ended (nightshift backlog 151, pass 2). Returned
 *  on a stop or a failure too: edits may have landed either way. */
export interface NoteEditResult {
  /** The note on disk when the turn ended. */
  text: string;
  /** The model's closing sentences. */
  summary: string;
  edits: number;
  interrupted: boolean;
  error: string | null;
  /** The saved file his unsaved buffer replaced, when they differed. */
  was_on_disk: string | null;
  cost_usd: number | null;
  notices: string[];
  /** The note's new name when the model renamed it with `rename_note`
   *  (item 460), same folder; null or absent when it did not. */
  renamed_to?: string | null;
}

/**
 * Edit a note to fit what he says changed (nightshift backlog 151), on the
 * Claude Code engine: the model has Read and Edit on the note's own file
 * and nothing else. `text` (the editor's buffer) is written to the file
 * first when it differs. Streams `note-edit-landed` (the file after each
 * Edit) and `note-edit-delta` (the model's text), both carrying `seq`.
 */
export function editNoteByPrompt(args: {
  scope: NoteScope;
  name: string;
  text: string;
  request: string;
  strike: boolean;
  today: string;
  seq: number;
  /** The thread's earlier exchanges, oldest first (backlog 326). */
  history?: PriorExchange[];
  /** How many earlier exchanges the thread holds in all (w3 review 4). */
  historyTotal?: number;
  binary?: string;
  model?: string;
  safeMode?: boolean;
}): Promise<NoteEditResult> {
  return invoke("edit_note_by_prompt", args);
}

/** Stop turn `seq`; edits that already landed stay. */
export function cancelNoteEdit(seq: number): Promise<null> {
  return invoke("cancel_note_edit", { seq });
}

/** The search backends, with which has a key and which one answers. */
export function searchBackends(): Promise<SearchBackendInfo[]> {
  return invoke("search_backends");
}

/**
 * Store a search backend's key, or remove it when `key` is empty. Write-only
 * from here, exactly like a provider key: the UI only ever learns whether one
 * is set, never what it is.
 */
export function setSearchKey(backend: string, key: string): Promise<null> {
  return invoke("set_search_key", { backend, key });
}

/**
 * Keep a secret he typed on a `request_secret` card (nightshift item 766),
 * before the card's Allow. The value goes to the host's private store only.
 */
export function storeSecret(chat: string, name: string, value: string): Promise<null> {
  return invoke("store_secret", { chat, name, value });
}

/** Item 1217: copy the value just stored to the file under ~/.config/ the model named; the path it wrote. */
export function keepSecret(chat: string, name: string, path: string): Promise<string> {
  return invoke("keep_secret", { chat, name, path });
}

/** Item 766 part 2: whether the Mac can read from Bitwarden (`bw status`). */
export function bitwardenReady(): Promise<import("./secret").BwReady> {
  return invoke("bitwarden_ready");
}

/** The key he pasted from `bw unlock --raw`; held in memory by the app. */
export function bitwardenUseSession(key: string): Promise<import("./secret").BwReady> {
  return invoke("bitwarden_use_session", { key });
}

/** Forget the held Bitwarden session now. */
export function bitwardenForgetSession(): Promise<null> {
  return invoke("bitwarden_forget_session");
}

/** Vault items matching `query`: names and field names, never a value. */
export function bitwardenSearch(query: string): Promise<import("./secret").BwItem[]> {
  return invoke("bitwarden_search", { query });
}

/** Read one item's field into the chat's private file; `alwaysFor` keeps the rule. */
export function bitwardenStore(
  chat: string,
  name: string,
  itemId: string,
  field: string,
  alwaysFor: string | null,
): Promise<null> {
  return invoke("bitwarden_store", { chat, name, itemId, field, alwaysFor });
}

/** Item 826: Touch ID unlock set up or not, the session, the pre-arm (`bitwarden_unlock::TouchStatus`). */
export interface BitwardenTouchStatus {
  stored: boolean;
  session: boolean;
  armed: { names: string[]; until: string } | null;
}

export function bitwardenTouchStatus(): Promise<BitwardenTouchStatus> {
  return invoke("bitwarden_touch_status");
}

/** Set up once: the master password he typed goes to `bw unlock` (its env), and to the Keychain only if bw accepts it. */
export function bitwardenTouchSetup(password: string): Promise<import("./secret").BwReady> {
  return invoke("bitwarden_touch_setup", { password });
}

/** Unlock with Touch ID (fallback: the login password). */
export function bitwardenTouchUnlock(): Promise<import("./secret").BwReady> {
  return invoke("bitwarden_touch_unlock");
}

/** Forget the stored master password. */
export function bitwardenTouchForget(): Promise<void> {
  return invoke("bitwarden_touch_forget");
}

/** Pre-arm: one Touch ID fetches these Always rules' values until `until` (RFC 3339); the vault locks at once. */
export function bitwardenArm(ruleIds: string[], until: string): Promise<{ names: string[]; until: string }> {
  return invoke("bitwarden_arm", { ruleIds, until });
}

/** End a pre-arm now. */
export function bitwardenDisarm(): Promise<void> {
  return invoke("bitwarden_disarm");
}

/** One "always" rule (`bitwarden::Rule`). */
export interface BitwardenRule {
  id: string;
  name: string;
  item_id: string;
  item_name: string;
  field: string;
  prefix: string;
  added: string;
}

/** A rule dropped on load because its prefix is a wrapper (item 825). */
export interface BitwardenDropped {
  name: string;
  item_name: string;
  prefix: string;
  why: string;
  when: string;
}

/** The "always" rules, the ones dropped on load, and whether a session is held. */
export function bitwardenRules(): Promise<{
  rules: BitwardenRule[];
  dropped?: BitwardenDropped[];
  session: boolean;
}> {
  return invoke("bitwarden_rules");
}

/** He pressed OK on the dropped-rule notes (item 825). */
export function bitwardenClearDropped(): Promise<void> {
  return invoke("bitwarden_clear_dropped");
}

/** Remove one "always" rule. */
export function bitwardenRemoveRule(id: string): Promise<BitwardenRule[]> {
  return invoke("bitwarden_remove_rule", { id });
}

/**
 * Answer one `tool-approval` prompt. `reason` is handed to the model
 * verbatim on a denial, which is what lets it try something else instead of
 * repeating the call; it is ignored for the other decisions. `answer` is the
 * replacement input a deferred call runs with on the Claude Code engine — a
 * question's answers, an approved plan — and is ignored elsewhere.
 */
export function approveCall(
  id: string,
  name: string,
  decision: ApprovalDecision,
  reason?: string,
  answer?: unknown,
  then?: "ask" | "auto",
  grant?: FolderGrant,
  /** His message in place of an answer (nightshift item 522): with "deny", the refusal's reason is his
   *  words and the turn reports the message delivered under `id` (the queued row's wire id). */
  reply?: { text: string; id: string },
): Promise<null> {
  return invoke("approve_call", {
    id,
    name,
    decision,
    reason,
    answer,
    then,
    grantDir: grant?.dir,
    grantScope: grant?.scope,
    reply: reply?.text,
    replyId: reply?.id,
  });
}

/**
 * A chat's Playwright switch (nightshift backlog 367): whether Playwright is
 * installed, and whether the chat runs it without asking — the card's
 * "Allow for this chat". `on` sets it first; off asks again on the next call.
 */
export function playwrightForChat(chat: string, on?: boolean): Promise<{ installed: boolean; on: boolean }> {
  return invoke("playwright_for_chat", { chat, on });
}

/** Item 1025: a chat's log path, title and mode read from its own session —
 *  held, or its log in `project`'s folder — for the next chat's history
 *  pointer; null for a chat with no log. */
export interface ChatHistoryMeta {
  id: string;
  path: string | null;
  title: string | null;
  mode: ChatMode;
}
export function chatHistoryMeta(chat: string, project: string | null): Promise<ChatHistoryMeta | null> {
  return invoke<ChatHistoryMeta | null>("chat_history_meta", { chat, project });
}

export function listSessions(): Promise<SessionMeta[]> {
  return invoke<SessionMeta[]>("list_sessions").then((l) => (Array.isArray(l) ? l.map(shownFirst) : l));
}

/** Item 771: every project's chats plus the unfiled ones, each with its project (`list_every_session`). */
export type ProjectChat = SessionMeta & { project: { id: string; name: string } | null };
export function listEverySession(): Promise<ProjectChat[]> {
  return invoke<ProjectChat[]>("list_every_session").then((l) => (Array.isArray(l) ? l.map(shownFirst) : []));
}

/** Item 515: a chat named by its first message never shows the note for
 *  the CLI (`[Attached a file — saved for you …]`): his words, else the
 *  file names. In memory only; the log and the CLI keep the note. */
function shownFirst<T extends { first_user?: string | null }>(s: T): T {
  return s && typeof s.first_user === "string" && s.first_user.includes("[Attached ")
    ? { ...s, first_user: shownText(s.first_user) }
    : s;
}

/** The search-everywhere panel's query (nightshift backlog 117): results
 *  per message grouped by chat, or per line grouped by note. */
export function searchEverywhere(
  query: string,
  scope: SearchScope,
): Promise<SearchResult> {
  return invoke<SearchResult>("search_everywhere", { query, scope }).then((r) =>
    r && Array.isArray(r.groups)
      ? { ...r, groups: r.groups.map((g) => ({ ...shownFirst(g), rows: g.rows.map((row) => (row.who === "you" ? { ...row, ...cleanPassage(row) } : row)) })) }
      : r,
  );
}

/** `active` is the open chat's id (backlog 136): with a turn running, the
 *  backend refuses to touch that chat and acts on any other at once
 *  instead of waiting the turn out. */
export function renameSession(id: string, title: string, active: string | null = null): Promise<void> {
  return invoke("rename_session", { id, title, active });
}

/** Item 842: his edit of one chapter (item 799) into the chat's log — the
 *  whole edit, `title` null for the code's name. Refused while a turn holds
 *  the chat; `chapterEdits` sends it again after. */
export function setChapterEdit(id: string, key: string, title: string | null, removed: boolean): Promise<void> {
  return invoke("set_chapter_edit", { id, key, title, removed });
}

/**
 * Retitle and enable the macOS Edit menu's Undo and Redo (nightshift
 * backlog 064): the operation each would reverse, or null for nothing;
 * `textField` when the focus is in a text box, which keeps the plain
 * items enabled for the box's own history. A no-op elsewhere.
 */
export function setUndoMenu(
  undo: string | null,
  redo: string | null,
  textField: boolean,
): Promise<void> {
  return invoke("set_undo_menu", { undo, redo, textField });
}

/**
 * The quit guard (nightshift backlog 308): what a quit would stop, one line
 * each (`running.ts` `quitLines`), pushed whenever it changes; Rust's ⌘Q,
 * menu Quit and close button read it and ask the window when it is not
 * empty (`quit_guard.rs`).
 */
export function setRunningWork(lines: string[], chats: string[] = []): Promise<void> {
  // Item 1119: `chats`, the chats the lines name a run of — Rust adds a line for any other chat whose process runs.
  return invoke("set_running_work", { lines, chats });
}

/** The quit dialog is up: a second quit waits for its answer. */
export function quitDialogShown(): Promise<void> {
  return invoke("quit_dialog_shown");
}

/** *Quit anyway*: the same `terminate:` ⌘Q sends, now let through. */
export function quitNow(): Promise<void> {
  return invoke("quit_now");
}

/**
 * Paste into the focused box as Edit ▸ Paste would (nightshift item 284):
 * the composer's ⌥⌘V marks the next paste as an attachment, then asks for
 * one. `false` where the backend cannot (off macOS); the caller then reads
 * the clipboard itself.
 */
export function pasteIntoFocus(): Promise<boolean> {
  return invoke("paste_into_focus");
}

/**
 * New chat: leave the open one and say what kind the next one will be;
 * `mode` absent is an ordinary one (see `ChatMode`). Nothing is created —
 * the first message creates the log in that kind — so what comes back is
 * the kind, not an id (nightshift backlog 061, 2026-09-15).
 */
/**
 * Leave the open chat and say what the next one will be: its privacy
 * (`mode`) and what it is for (`kind`, nightshift backlog 102). Nothing is
 * created; the first message makes the log in that mode and kind.
 */
export function newSession(
  mode?: ChatMode,
  kind?: ChatKind,
): Promise<{ mode: ChatMode; kind: ChatKind }> {
  return invoke("new_session", { mode, kind });
}

export function openSession(id: string): Promise<SessionEvent[]> {
  return invoke("open_session", { id });
}

/** `open_session` for a tab switch (item 1186): `events` is null when
 *  `stamp` — what the window was last sent this chat's log under — is still
 *  the log file's; `stamp` is null for a chat whose turn is running. */
export function openSessionSince(
  id: string,
  stamp: string | null,
): Promise<{ events: SessionEvent[] | null; stamp: string | null }> {
  return invoke("open_session_since", { id, stamp });
}

/** A chat's log read from disk without opening it (backlog 159): the view
 *  while a turn runs elsewhere. */
export function peekSession(id: string): Promise<SessionEvent[]> {
  return invoke("peek_session", { id });
}

/** The open chat's events; with `turn`, those of the chat the latest turn
 *  ran in (backlog 159, A1 — he may have opened another chat meanwhile). */
export function transcript(turn?: boolean, chat?: string | null): Promise<SessionEvent[]> {
  // `chat` (backlog 159, A2): that chat's log, whichever is open and
  // whichever turn ran last — two chats may have run at once.
  if (chat) return invoke("transcript", { chat });
  return invoke("transcript", turn ? { turn } : {});
}

/** Item 1283: the Mac's 1-minute load average (null where it cannot be read). */
export function loadAverage(): Promise<number | null> {
  return invoke("load_average");
}

/** The id of the chat the latest turn ran in (backlog 159, A1). */
export function turnSession(): Promise<string | null> {
  return invoke("turn_session");
}

export function send(
  text: string,
  images?: ImageInput[],
  documents?: DocumentInput[],
  stopKey?: string,
  spoken?: boolean,
): Promise<TurnResult> {
  // `stopKey` (backlog 159, A4): as `sendAgent`'s — a provider turn can run
  // off screen now, and its Stop names it before its chat is known.
  return invoke("send", { text, images, documents, stopKey, spoken });
}

export function cancel(chat?: string | null): Promise<null> {
  // `chat` (backlog 159, A2): stop that chat's turn only — two may run.
  return invoke("cancel", chat ? { chat } : {});
}

/** Compact the active session (earlier turns superseded by a summary). */
export function compact(): Promise<CompactResult> {
  return invoke("compact");
}

/** Item 1058: what his Compact on a Claude Code chat wrote. */
export interface ClaudeCompactResult {
  record: string;
  ledger: string;
  turn: string;
  ledger_chars: number;
}

/** Where a compaction came from, for its telemetry line (item 1062). */
export type CompactTrigger = "click" | "auto-cold" | "fly" | "busy-stretch" | "after-reply";
export type CompactSurface = "mac" | "aside" | "phone";

/** Item 1058: compact Claude Code chat `chat` — record by code, ledger by one Sonnet request. */
export function compactClaude(
  chat: string,
  project: string | null,
  trigger: CompactTrigger = "click",
  surface: CompactSurface = "mac",
): Promise<ClaudeCompactResult> {
  return invoke("compact_claude", { chat, project, trigger, surface });
}

/** Item 1362: his Compact while a reply (or a background step it left running) holds the chat — it compacts the
 *  moment the chat is idle. Its outcome comes as `claude-compact` events (trigger `after-reply`). */
export function compactAfterTurn(chat: string, project: string | null, surface: CompactSurface = "mac"): Promise<void> {
  return invoke("compact_after_turn", { chat, project, surface });
}

/** Item 1362: cancel a "compact when it ends"; false when none was armed. */
export function compactAfterCancel(chat: string): Promise<boolean> {
  return invoke("compact_after_cancel", { chat });
}

/** Item 1058: "Continue from the full chat instead" — back to the session the compaction left. */
export function uncompactClaude(chat: string, project: string | null): Promise<void> {
  return invoke("uncompact_claude", { chat, project });
}

/** Item 1271: the busy-stretch card for a chat (or its pinned aside `thread`), when its summary is ready. */
export function busySwapOffer(chat: string, thread: string | null): Promise<import("./busySwap").BusyOffer | null> {
  return invoke("busy_swap_offer", { chat, thread });
}

/** Item 1271: his "Continue from summary" — the chat swapped in place as his Compact would; the sentence to show. */
export function busySwapAccept(chat: string, thread: string | null, surface: CompactSurface = "mac"): Promise<string> {
  return invoke("busy_swap_accept", { chat, thread, surface });
}

/** Item 1271: his "Not now" — the summary is dropped; no new card this stretch. */
export function busySwapDismiss(chat: string, thread: string | null, surface: CompactSurface = "mac"): Promise<void> {
  return invoke("busy_swap_dismiss", { chat, thread, surface });
}

/** Item 1063: his Settings default for automatic compaction, and the size floor (tokens) it acts above. */
export interface AutoCompactDefault {
  on: boolean;
  /** The default floor (Opus, unknown models). */
  floor: number;
  /** Fable's floor; absent from an older backend. */
  fable_floor?: number;
  /** Sonnet is never compacted automatically; absent from an older backend. */
  sonnet_never?: boolean;
}

export function autoCompactDefault(): Promise<AutoCompactDefault> {
  return invoke("auto_compact_default");
}

export function autoCompactSetDefault(on: boolean): Promise<AutoCompactDefault> {
  return invoke("auto_compact_set_default", { on });
}

/** Item 1246: Settings → Tuning — values read by every user at use time, so a save needs no build. */
export interface Tuning {
  opus_floor: number;
  fable_floor: number;
  sonnet_never: boolean;
  openrouter_cap_usd: number;
  openrouter_max_turns: number;
  openrouter_model: string;
  /** Item 1278 (blocker 2709): the most one batch_llm output file may spend. */
  batch_cap_usd: number;
}

/** Item 1246: OpenRouter's fetched prices — when, how many rows, the last failure. */
export interface PriceStatus {
  fetched_ms: number | null;
  rows: number;
  error: string | null;
}

export interface TuningReply {
  values: Tuning;
  defaults: Tuning;
  prices: PriceStatus;
  /** Words when tuning.json exists but could not be read; absent from an older backend. */
  error?: string | null;
}

export function tuningGet(): Promise<TuningReply> {
  return invoke("tuning_get");
}

/** Refused (rejects with his words) when a value is out of range; nothing is saved then. */
export function tuningSet(values: Tuning): Promise<TuningReply> {
  return invoke("tuning_set", { values });
}

export function tuningRefreshPrices(): Promise<TuningReply> {
  return invoke("tuning_refresh_prices");
}

/** Item 1063: "Never auto-compact this chat", read and set per chat. */
/** Item 1113: `takes` — the clock will compact the chat before its cache goes cold (the away wrap-up yields);
 *  absent from an older backend. */
export function autoCompactChat(chat: string, project: string | null): Promise<{ never: boolean; takes?: boolean; model?: string | null }> {
  return invoke("auto_compact_chat", { chat, project });
}

export function autoCompactChatSet(chat: string, project: string | null, never: boolean): Promise<{ never: boolean }> {
  return invoke("auto_compact_chat_set", { chat, project, never });
}

/** Item 1063: every chat with a message of his waiting to go (the whole set each call; empty clears it) —
 *  automatic compaction holds back for those. */
export function autoCompactQueued(chats: string[]): Promise<void> {
  return invoke("auto_compact_queued", { chats });
}

/** Item 1265g: Undo on a pinned aside's compaction — `dropped` (seed not sent), `while-running` (its seeded message
 *  runs now: the one after goes back) or `next-question`. */
export function asideCompactUndo(chat: string, thread: string): Promise<"dropped" | "while-running" | "next-question"> {
  return invoke("aside_compact_undo", { chat, thread });
}

/** Item 1297 (#7): a pinned aside's newest compaction (`aside_compact::View`), for its divider and Summary. */
export interface AsideCompactView {
  stage: "pending" | "live";
  at_ms: number;
  seed: string;
  trigger: string;
  from_session: string;
  record: string;
  turn: string;
  undone: boolean;
  in_flight: boolean;
}
export function asideCompactState(chat: string, thread: string): Promise<AsideCompactView | null> {
  return invoke("aside_compact_state", { chat, thread });
}

/** Delete a session log; returns the deleted session's full id. */
export function deleteSession(id: string, active: string | null = null): Promise<string> {
  return invoke("delete_session", { id, active });
}

/** Move a chat of the open project's list into project `to`, or to the
 *  unfiled chats when `to` is null (nightshift backlog 370); its full id. */
export function moveSession(id: string, to: string | null): Promise<string> {
  return invoke("move_session", { id, to });
}

/** Put a deleted session back from the trash (nightshift backlog 064). */
export function restoreSession(id: string): Promise<string> {
  return invoke("restore_session", { id });
}

/** Itemize the request the active chat would send right now. */
export function contextView(): Promise<WireView> {
  return invoke("context_view");
}

/**
 * Remove (`remove: true`) or restore the content of log events.
 *
 * Resolves with the new view *and* the new transcript: an elision changes
 * every projection off the log, so the UI re-syncs from the backend rather
 * than patching its own copy — the same contract `rewind` uses.
 */
export function editContext(
  targets: number[],
  remove: boolean,
): Promise<ContextEdit> {
  return invoke("edit_context", { targets, remove });
}

/**
 * Reword the turn at `index` (nightshift backlog 062). `save` records an
 * `edit` marker on this chat; `send` forks the chat before the turn and
 * makes the fork the open chat, after which the caller sends the text as
 * an ordinary turn. On Claude Code both also rewrite the CLI's history by
 * copy, and a refusal there is the error, with nothing recorded.
 */
export function editMessage(
  index: number,
  text: string,
  mode: "save" | "send",
  /** Item 336: on a `save`, the user message's whole set of attachments
   *  from here on; absent leaves them as they are. */
  attachments: EditedAttachments | null = null,
  /** Backlog 361: when the user message at `index` was sent, so the
   *  backend forks before the message meant even when the window's list
   *  is out of step with the log; absent, `index` alone, as before.
   *  Backlog 364: a `save` is aimed by it too. */
  at: string | null = null,
  /** Backlog 364: on a `save` of a reply, its place among its exchange's
   *  replies (`aim.ts`); `at` is then its exchange's send time. */
  nth: number | null = null,
): Promise<MessageEdit> {
  const args: Record<string, unknown> = { index, text, mode };
  if (attachments) args.attachments = attachments;
  if (at) args.at = at;
  if (at && nth !== null) args.nth = nth;
  return invoke("edit_message", args);
}

/**
 * Reword one text block of the reply at `index` (nightshift backlog 066):
 * `edit_message` with `block`, an index into the reply's `blocks`; the
 * calls and the other text blocks around it stay where they were.
 */
export function editBlock(index: number, block: number, text: string, aim?: Aim | null): Promise<MessageEdit> {
  return invoke("edit_message", { index, text, mode: "save", block, ...aimArgs(aim) });
}

/** Remove the turn at `index` from the context: the `elide` marker, from the transcript.
 *  `aim` (backlog 364, `aim.ts`): the backend removes the turn meant, or refuses. */
export function removeMessage(index: number, aim?: Aim | null): Promise<MessageEdit> {
  return invoke("remove_message", { index, ...aimArgs(aim) });
}

/**
 * Remove one block of the reply at `index` from the context (nightshift
 * backlog 066): a text block, or a tool call with its result — the pair
 * leaves together. On Claude Code the CLI's copy drops the nodes.
 */
export function removeBlock(index: number, block: number, aim?: Aim | null): Promise<MessageEdit> {
  return invoke("remove_block", { index, block, ...aimArgs(aim) });
}

/** Put back a block `removeBlock` took out. */
export function restoreBlock(index: number, block: number, aim?: Aim | null): Promise<MessageEdit> {
  return invoke("restore_block", { index, block, ...aimArgs(aim) });
}

/**
 * Put back the turn `removeMessage` took out (nightshift backlog 064): the
 * `unelide` marker; on Claude Code a third copy of the CLI's file with the
 * turn's nodes back from the original, recorded and resumed.
 */
export function restoreMessage(index: number, aim?: Aim | null): Promise<MessageEdit> {
  return invoke("restore_message", { index, ...aimArgs(aim) });
}

/** Fork the open chat before the user turn at `upto`; the fork becomes the open chat.
 *  `at` (backlog 364, the phone's Fork): when that message was sent, so the
 *  backend forks before the message meant, or refuses (361's aim). */
export function forkSession(upto: number, at?: string | null): Promise<MessageEdit> {
  return invoke("fork_session", at ? { upto, at } : { upto });
}

/** A fresh chat that continues the open one after a hand-off (nightshift
 *  backlog 086): empty, same folder, linked with `reason: "handoff"`. */
export function continueSession(): Promise<MessageEdit> {
  return invoke("continue_session");
}

/** The open chat's switched-off prompt layers, and what the engine was built with. */
export function promptLayers(): Promise<PromptLayersInfo> {
  return invoke("prompt_layers");
}

/**
 * Record which prompt layers the open chat excludes. Resolves with the new
 * transcript — the event lands in the log — and changes nothing on the wire
 * until the caller reconnects, which `setPromptLayers` in state.svelte.ts
 * does.
 */
export function setPromptLayers(off: PromptLayer[]): Promise<SessionEvent[]> {
  return invoke("set_prompt_layers", { off });
}

/**
 * Make the open New chat a chat now, without sending (nightshift backlog
 * 527): resolves with its transcript, `session_created` first. An open
 * chat comes back as it is.
 */
export function startChat(): Promise<SessionEvent[]> {
  return invoke("start_chat");
}

/**
 * Whether a message could be sent into chat `chat` of `project` now, off
 * screen (nightshift backlog 535): resolves when it could; rejects with
 * the cause ("its project is not open", "its chat's log could not be
 * read", "Claude Code is not connected"). Sends nothing.
 */
export function canSendInChat(chat: string, project: string | null): Promise<null> {
  return invoke("can_send_in_chat", { chat, project });
}

/**
 * Keep (or with `keep: false` let go) the agent spec of chat `chat` for a
 * later send into it off screen (backlog 535): a scheduled message runs
 * in its own chat, in its own project, whatever is open at its time.
 * Resolves true when a spec is kept.
 */
export function reserveChatAgent(chat: string, keep: boolean): Promise<boolean> {
  return invoke("reserve_chat_agent", { chat, keep });
}

// Keep-warm (backlog 582; `keep_warm.rs`): a chat's switch, its status,
// and the stop a closed tab sends.
export function keepWarmSet(chat: string, mode: import("./keepWarm").KeepWarmMode): Promise<import("./keepWarm").KeepWarmStatus> {
  return invoke("keep_warm_set", { chat, mode });
}

/** Item 643: hold the chat warm for 12 or 24 h; 6 (the default) takes the hold away. */
export function keepWarmHold(chat: string, hours: number): Promise<import("./keepWarm").KeepWarmStatus> {
  return invoke("keep_warm_hold", { chat, hours });
}

export function keepWarmStatus(chat: string): Promise<import("./keepWarm").KeepWarmStatus> {
  return invoke("keep_warm_status", { chat });
}

/** Item 972: offer every restored tab's chat to keep-warm from its last reply; resolves to how many are still waiting for the rail to connect. */
export function keepWarmOfferRestored(chats: string[]): Promise<number> {
  return invoke("keep_warm_offer_restored", { chats });
}

export function keepWarmStop(chat: string): Promise<boolean> {
  return invoke("keep_warm_stop", { chat });
}

/** Item 913 (blocker 2282): Stop from Settings' list — stopped until the chat's next send or reply, even when he opens it. */
export function keepWarmStopUntilNext(chat: string): Promise<boolean> {
  return invoke("keep_warm_stop_until_next", { chat });
}

/** Item 913: every chat the backend holds a keep-warm entry for, with its status; item 1234: and its title and project. */
export function keepWarmList(): Promise<import("./keepWarm").KeptStatus[]> {
  return invoke("keep_warm_list");
}

/** Item 1240: what Sleep stopped (the door's `Slept`). */
export interface Slept {
  stopped: { chat: string; title: string }[];
  away: string[] | null;
  away_note: string | null;
  by: string;
}

/** Item 1240: Sleep — every chat's keep-warm stops until its next send, the away server's too. */
export function keepWarmSleep(): Promise<Slept> {
  return invoke("keep_warm_sleep");
}

/** Item 1240: Sleep's Undo — those chats keep warm again; returns the ones woken. */
export function keepWarmWake(chats: string[]): Promise<string[]> {
  return invoke("keep_warm_wake", { chats });
}

/** Item 608: his Settings default for every chat without its own switch. */
export function keepWarmDefault(): Promise<boolean> {
  return invoke("keep_warm_default");
}

export function keepWarmSetDefault(on: boolean): Promise<boolean> {
  return invoke("keep_warm_set_default", { on });
}

/** Item 1063b: keeping chats warm from the away server while this Mac is closed — the switch and the server's state. */
export interface FlyWarmStatus {
  on: boolean;
  server: "off" | "no-server" | "old" | "unreachable" | "checking" | "ok";
  why: string | null;
  stopped: string | null;
  server_cli: string | null;
  mac_cli: string | null;
  held: string[];
  /** Blocker 2437: held by the server but never pinged, and the first one's reason. */
  not_pinged: string[];
  not_pinged_why: string | null;
  owed: number;
  last_contact_ms: number | null;
}

export function flyWarmStatus(): Promise<FlyWarmStatus> {
  return invoke("fly_warm_status");
}

export function flyWarmSet(on: boolean): Promise<FlyWarmStatus> {
  return invoke("fly_warm_set", { on });
}

// Item 878: the hold rule — which one runs, his sleep, the scoreboard.
export interface HoldScore {
  avoided: number;
  pings: number;
  usd: number;
  /** Net list $, reads at 0.5 (item 580): the headline. */
  half: number;
}
export interface HoldLine {
  id: string;
  name: string;
  selectable: boolean;
  weeks: HoldScore[];
  window: HoldScore;
}
export interface HoldOvertake {
  id: string;
  active: string;
  challenger: string;
  active_usd: number;
  challenger_usd: number;
  weeks: number;
  /** Item 1276: the lead and its 95% bootstrap CI over days (absent on older lines). */
  lead?: number;
  ci_lo?: number;
  ci_hi?: number;
}
export interface HoldBoard {
  computed_ms: number;
  moments: number;
  weeks: { start_ms: number; end_ms: number; train: number; test: number }[];
  table: HoldLine[];
  active: string;
  leader: string;
  learned_sleep: import("./keepWarm").SleepWindow;
  overtake: HoldOvertake | null;
}
export interface HoldView {
  active: string;
  active_name: string;
  sleep: import("./keepWarm").SleepWindow;
  sleep_manual: boolean;
  learned_sleep: import("./keepWarm").SleepWindow | null;
  cap_ms: number;
  board: HoldBoard | null;
  scoring: boolean;
}
export function keepWarmBoard(): Promise<HoldView> {
  return invoke("keep_warm_board");
}
/** His click: switch the hold rule (never switched for him). */
export function keepWarmSetRule(id: string): Promise<HoldView> {
  return invoke("keep_warm_set_rule", { id });
}
/** His sleep by hand; both null goes back to the learned one. */
export function keepWarmSetSleep(start: number | null, end: number | null): Promise<HoldView> {
  return invoke("keep_warm_set_sleep", { start, end });
}
export function keepWarmRescore(): Promise<boolean> {
  return invoke("keep_warm_rescore");
}

/** Where a chat lives (backlog 535): the project whose folder holds its
 *  log (`project: null` — the unfiled chats), or `found: false`. */
export function chatHome(chat: string): Promise<{ found: boolean; project: string | null; name: string | null }> {
  return invoke("chat_home", { chat });
}

/**
 * Arm (or with `null` clear) a named wake of the backend's schedule clock
 * (backlog 535, `wake.rs`): the window gets a `wake-due` event carrying
 * the name at that wall-clock moment, whatever its own timers are doing.
 */
export function armWake(name: string, atMs: number | null): Promise<null> {
  return invoke("arm_wake", { name, atMs: atMs === null ? null : Math.max(0, Math.round(atMs)) });
}

/** Continue chat `chat` of `project` in a fresh linked chat without opening
 *  either (backlog 544): the new chat's id. */
export function continueChat(chat: string, project: string | null): Promise<string> {
  return invoke("continue_chat", { chat, project });
}

/** Seconds since the last keyboard or mouse input on this Mac (backlog
 *  544); null where it cannot be read. */
export function idleSeconds(): Promise<number | null> {
  return invoke("idle_seconds");
}

/** Blocker 1757's one-time switch of every chat's subagent model from Same
 *  to Choose (`subagentSwitch.ts` calls it once); how many were switched. */
export function switchSubagentsSameToChoose(): Promise<number> {
  return invoke("switch_subagents_same_to_choose");
}

/** A line for `<config dir>/logs/schedule.log` (backlog 535). */
export function scheduleLog(text: string): Promise<null> {
  return invoke("schedule_log", { text });
}

/** A debug build's schedule timing probe (item 535m): when to schedule a
 *  message for a chat that does not exist (one chat per time), and a limit
 *  resume; empty / null unless the run set `NIGHTLOOM_PROBE_DUE_S` / `_LIMIT_S`, and always in
 *  a release build. */
export function scheduleProbe(): Promise<{ due_ms: number[]; limit_ms: number | null }> {
  return invoke("schedule_probe");
}

/**
 * Make the open chat the other kind from the next turn on (nightshift
 * backlog 144). Resolves with the new transcript — a `kind` event lands in
 * the log — and changes nothing on the wire until the caller reconnects,
 * which `switchChatKind` in state.svelte.ts does. `workspace` is the
 * folder for a switch to Claude Code on a chat born as a Chat; the
 * project's when omitted. Refused when the folder does not exist.
 */
export function setChatKind(kind: ChatKind, workspace?: string): Promise<SessionEvent[]> {
  return invoke("set_chat_kind", { kind, workspace });
}

/**
 * Set the extra folders the open chat may see (nightshift backlog 143) —
 * the whole list. Resolves with the new transcript; the caller reconnects
 * (`setChatFolders` in state.svelte.ts does). Refused on a missing folder.
 */
export function setChatFolders(folders: string[]): Promise<SessionEvent[]> {
  return invoke("set_chat_folders", { folders });
}

/**
 * Bind the open chat to a research thread, or unbind it with null
 * (nightshift backlog 271). Resolves with the new transcript; the caller
 * reconnects (`setChatThread` in state.svelte.ts). Refused for a thread
 * the open project does not have.
 */
export function setChatThread(thread: string | null): Promise<SessionEvent[]> {
  return invoke("set_chat_thread", { thread });
}

/**
 * Bind any listed chat (not the open one) to a thread, or unbind it with
 * null (nightshift backlog 288: the sidebar's drag and row menu). Writes
 * the same `thread` event; refused while that chat runs a turn.
 */
export function setSessionThread(id: string, thread: string | null): Promise<void> {
  return invoke("set_session_thread", { id, thread });
}

/** The open project's research threads, most recently touched first. */
export function listThreads(): Promise<ThreadInfo[]> {
  return invoke("list_threads");
}

/** Start a thread from the template in the open project; never overwrites. */
export function newThread(slug: string, name: string): Promise<ThreadInfo> {
  return invoke("new_thread", { slug, name });
}

/** Rename a thread in the open project: its title only; the slug and folder stay (backlog 424). */
export function renameThread(slug: string, name: string): Promise<ThreadInfo> {
  return invoke("rename_thread", { slug, name });
}

/** Move a thread's folder to the project's `.agents/.trash/threads/`; returns where it went (backlog 424). */
export function deleteThread(slug: string): Promise<string> {
  return invoke("delete_thread", { slug });
}

/** Show a thread's folder in the file manager, selected (backlog 424). */
export function revealThread(slug: string): Promise<null> {
  return invoke("reveal_thread", { slug });
}

/** Append an aside's fold entry to a thread's log.md in the open project
 *  (backlog 282); append-only, refused for a thread with no thread.md.
 *  Resolves to the bytes appended. */
export function appendThreadLog(slug: string, entry: string): Promise<number> {
  return invoke("append_thread_log", { slug, entry });
}

/** Keep a thread chat's `<handoff>` prompt on its thread (item 464),
 *  replacing any earlier one. */
export function saveThreadHandoff(slug: string, text: string, fromChat: string): Promise<null> {
  return invoke("save_thread_handoff", { slug, text, fromChat });
}

/** The thread's + (item 464): the saved hand-off's text if no child chat
 *  has started from it yet (`chat` is then the one that did), else null. */
export function peekThreadHandoff(slug: string): Promise<string | null> {
  return invoke("peek_thread_handoff", { slug });
}

export function takeThreadHandoff(slug: string, chat: string): Promise<string | null> {
  return invoke("take_thread_handoff", { slug, chat });
}

/** One thread's upkeep: a dry run for the wrap-up's flags, or (apply) the
 *  mechanical moves and the index rewritten. */
export function threadUpkeep(slug: string, apply: boolean): Promise<ThreadUpkeep> {
  return invoke("thread_upkeep", { slug, apply });
}

/** The daily pass's thread step over every project. */
export function tidyThreads(apply: boolean): Promise<ThreadTidy[]> {
  return invoke("tidy_threads", { apply });
}

/**
 * Set a project's extra folders (backlog 143) — the whole list; applies to
 * its chats at their next connect. Resolves with the project as shown.
 */
export function setProjectFolders(id: string, folders: string[]): Promise<ProjectInfo> {
  return invoke("set_project_folders", { id, folders });
}

/**
 * Record the open chat's own text for one layer — the file's body as this
 * chat should read it — or drop it with `text` null. Resolves with the new
 * transcript, like `setPromptLayers`, and changes nothing on the wire until
 * the caller reconnects (`setPromptLayerText` in state.svelte.ts does).
 */
export function setPromptLayerText(
  kind: EditableLayer,
  text: string | null,
): Promise<SessionEvent[]> {
  return invoke("set_prompt_layer_text", { kind, text });
}

/**
 * What an editable layer reads from disk right now, as the body a user
 * could edit: the seed for *Edit for this chat*. Null when nothing is on
 * disk. For the project walk, the files joined with a blank line, outermost
 * first.
 */
export function promptLayerFile(kind: EditableLayer): Promise<string | null> {
  return invoke("prompt_layer_file", { kind });
}

/** The note a spoken turn carries (item 246 wave 3): `~/.nightloom/voice.md`. */
export interface VoiceNoteFile {
  path: string;
  text: string;
}

/** The Context page's "Spoken turns" row: the file, made with the default
 *  wording the first time it is read. */
export function voiceNoteFile(): Promise<VoiceNoteFile> {
  return invoke("voice_note_file");
}

/** Save the "Spoken turns" note; empty means spoken turns carry none. */
export function setVoiceNote(text: string): Promise<VoiceNoteFile> {
  return invoke("set_voice_note", { text });
}

/** Claude Code's auto memory for the built cwd, for the Context page's
 *  card (nightshift backlog 088). Read-only. */
export function cliMemoryFile(): Promise<CliMemoryFile> {
  return invoke("cli_memory_file");
}

/** One part of what a new chat starts with (item 574). */
export interface StartPart {
  name: string;
  /** The dial's shade: Claude Code's own, a Nightloom layer, an
   *  instruction file the CLI loads, or its auto memory. */
  kind: "claude_code" | "layer" | "instructions" | "memory";
  layer?: PromptLayer;
  tokens: number;
  approx: boolean;
}

/** What the open New chat already holds before its first message: the
 *  parts in the dial's order and their sum. */
export interface StartContext {
  parts: StartPart[];
  total: number;
  /** The Claude Code session file its own part was measured from. */
  measured_from?: string;
}

/** The new-chat dial's parts (item 574). Null on the provider engine and
 *  before a connect. */
export function startContext(safeMode: boolean): Promise<StartContext | null> {
  return invoke("start_context", { safeMode });
}

/** Claude Code's own system prompt for the open chat, from the CLI's
 *  session file (nightshift backlog 077). Read-only; null before the first
 *  turn, for an ephemeral chat, and on the other engine. */
export function cliPromptSnapshot(): Promise<CliPromptSnapshot | null> {
  return invoke("cli_prompt_snapshot");
}

/** The images tool calls returned (nightshift backlog 434), read from the
 *  CLI session file `session` for the calls `ids`; an id without one is
 *  absent. `skipped` counts images left out by the size and count caps. */
export interface ToolResultImages {
  images: { media_type: string; data: string }[];
  skipped: number;
}
export function toolResultImages(session: string, ids: string[]): Promise<Record<string, ToolResultImages>> {
  return invoke("tool_result_images", { session, ids });
}

/** The *newer version exists* marks of the connected chat (backlog 174). */
export function promptPending(): Promise<PendingView> {
  return invoke("prompt_pending");
}

/** A click on a mark: Update at the next cold moment, Keep, or back to the default. */
export function setPromptLayerChoice(session: string, kind: PromptLayer, choice: LayerChoice): Promise<PendingView> {
  return invoke("set_prompt_layer_choice", { session, kind, choice });
}

// ---- projects ----

/**
 * Ask the OS for a folder; null when the user cancelled.
 *
 * The native dialog is driven from the Rust side, so the webview never gets
 * filesystem access of its own — it can ask, and it gets back a path the user
 * chose themselves.
 */
export function pickFolder(title?: string, startAt?: string): Promise<string | null> {
  return invoke("pick_folder", { title, startAt });
}

/** Ask the OS for the claude.ai export zip; null when the user cancelled. */
export function pickExport(): Promise<string | null> {
  return invoke("pick_export");
}

/**
 * Import a claude.ai export as projects, and register them so the list shows
 * them.
 *
 * `into` is optional and normally omitted: each imported project then gets a
 * folder in the projects folder, where New project puts one (item 1017).
 */
export function importClaude(
  exportPath: string,
  unfiled: boolean,
  into?: string,
): Promise<ImportSummary> {
  return invoke("import_claude", { export: exportPath, into, unfiled });
}

export function listProjects(): Promise<ProjectInfo[]> {
  return invoke("list_projects");
}

/** Register a folder. Idempotent — the same folder is the same project. */
export function createProject(
  path: string,
  name?: string,
): Promise<ProjectInfo> {
  return invoke("create_project", { path, name });
}

/** Where new projects go; null on a machine with no user config directory. */
export function projectsFolderInfo(): Promise<ProjectsFolderInfo | null> {
  return invoke("projects_folder_info");
}

/**
 * Point new projects at a folder, or back at the default with `null`.
 * Moves nothing — the projects already made stay where they are.
 */
export function setProjectsFolder(dir: string | null): Promise<ProjectsFolderInfo | null> {
  return invoke("set_projects_folder", { dir });
}

/**
 * What Claude Code has cost, from the ledger under `~/.claude`. Never
 * rejects for a missing ledger — that comes back as `available: false`
 * with the reason, so Settings can open on a machine with no collector.
 */
export function usageLedger(): Promise<UsageSummary> {
  return invoke("usage_ledger");
}

/** Run the collector now and return the fresh summary; a few seconds. */
export function refreshUsageLedger(): Promise<UsageSummary> {
  return invoke("refresh_usage_ledger");
}

/**
 * The plan's five-hour and seven-day percentages for the top bar
 * (nightshift backlog 073). Two local files, the fresher sample wins;
 * never rejects for a machine with neither — that is `source: "none"`.
 */
export function planUsage(): Promise<PlanUsage> {
  return invoke("plan_usage");
}

/** The figure refreshed through the CLI's print-mode `/usage` when the
 *  files are over a minute old (backlog 166, blocker 264): exact, zero
 *  tokens, ~12 s on the backend. */
/** The plan's pace (item 769): forecast from his reading history. */
export function planPace(): Promise<PlanPace> {
  return invoke("plan_pace");
}

export function planUsageRefresh(afterMs?: number): Promise<PlanUsage> {
  // `afterMs` (item 323 review): a reading for a reply's end — a sample
  // from before that moment is not fresh, so `/usage` runs.
  return invoke("plan_usage_refresh", afterMs === undefined ? {} : { afterMs });
}

/** Item 569: the plan's per-model weeklies ("Weekly Fable"), from the CLI cache. */
export function planScopedLimits(): Promise<import("./usageFigures").ScopedLimits> {
  return invoke("plan_scoped_limits");
}

/** Item 1077: a chat's helpers' figures from their transcripts, by agent id (`helper_figures`). */
export function helperFigures(sessions: string[], agents: string[]): Promise<Record<string, import("./subagentRows").HelperFigures>> {
  return invoke("helper_figures", { sessions, agents });
}

/** Item 569: a Claude Code chat's /usage "This session" figures, by its
 *  Claude Code session id. `found: false` before its first turn ends.
 *  `earlier` (item 675): the sessions the chat ran on before this one —
 *  a rewind starts a new one — oldest first, so what they spent stays in
 *  the cost. */
export function sessionFigures(agentSession: string, earlier: string[] = []): Promise<import("./usageFigures").SessionFigures> {
  return invoke("session_figures", { agentSession, earlier });
}

/** Item 796: the no-model digest of a chat's Claude Code transcript, and
 *  the review pass's question built on it. Reads only. */
export interface RetroDigest {
  markdown: string;
  prompt: string;
  issues: number;
  corrections: number;
  misses: number;
  miss_cost_usd: number;
}

export function retroDigest(agentSession: string): Promise<RetroDigest> {
  return invoke("retro_digest", { agentSession });
}

/** Item 796: keep a review page under the chat's thread (or the project's
 *  `retrospectives/`), a new file each time; resolves to its path. */
export function retroSave(chat: string, title: string, thread: string | null, review: string, reviewCost: number | null, digest: string): Promise<string> {
  return invoke("retro_save", { chat, title, thread, review, reviewCost, digest });
}

/** Claude Code's version against the release feed, with the models the
 *  newer release adds (nightshift backlog 182). Zero tokens. `binary` is
 *  the connected chat's resolved CLI, or null for `claude` resolved. */
export function cliVersionCheck(binary: string | null): Promise<CliStatus> {
  return invoke("cli_version_check", { binary });
}

/** Item 758's canary: the installed CLI still holds the cache switch's
 *  strings (read once per install), and the second-request notices logged
 *  since. Zero tokens. */
export function flatCanary(binary: string | null): Promise<FlatAlarm[]> {
  return invoke("flat_canary", { binary });
}

/** Whether Claude Code is signed in (backlog 409), by `claude auth status`.
 *  Zero tokens; no account detail comes back. */
export function claudeAuthStatus(binary: string | null): Promise<ClaudeAuthStatus> {
  return invoke("claude_auth_status", { binary });
}

/** Item 1120 (Settings → Accounts): `claude auth logout`. Its error is a sentence, never the CLI's output. */
export function claudeAuthLogout(binary: string | null): Promise<void> {
  return invoke("claude_auth_logout", { binary });
}

/** Item 1120: whether the Codex CLI (ChatGPT plan) is installed and signed in — booleans and the
 *  install hint only; never an email, a token or a plan id. Never fails. */
export function codexStatus(): Promise<import("./types").CodexStatus> {
  return invoke("codex_status");
}

/** Item 1120: `codex logout`. */
export function codexSignOut(): Promise<void> {
  return invoke("codex_sign_out");
}

/** Run `claude update` (backlog 182) — only at a cold moment, or on "now"
 *  after its cost was shown. */
export function cliUpdate(binary: string | null): Promise<CliUpdateResult> {
  return invoke("cli_update", { binary });
}

/** The message's budget ledger for the live meter (backlog 165, pass 2):
 *  the chat's `turn-budget.json`, or null before its first turn. */
export function turnBudget(session: string): Promise<TurnBudget | null> {
  return invoke("turn_budget", { session });
}

/** His correction of the message's usage cap from the cap chip (item 538):
 *  a new percent, a new mode, both, or — both null — no cap for this
 *  message. Returns the ledger as it now stands. */
export function setTurnCap(session: string, capPercent: number | null, mode: CapMode | null): Promise<TurnBudget> {
  return invoke("set_turn_cap", { session, capPercent, mode });
}

/** The read and write rates the composer's `next ≈ $…` estimate prices
 *  the chat's context at (item 699); null when neither `usage-rates.json`
 *  nor the project's keep-warm pings can say. */
export function cacheRates(model: string): Promise<import("./cacheCost").CacheRatesWire | null> {
  return invoke("cache_rates", { model });
}

/** Item 1260: a cost's share of the plan at the fitted rates
 *  (`plan_estimate`), for the cache-miss toast's re-write; null with no fit. */
export function planEstimate(costUsd: number, model: string | null): Promise<import("./cacheCost").PlanEst | null> {
  return invoke("plan_estimate", { costUsd, model });
}

/** Item 1236: what a compaction has cost here (`compact_telemetry::price_facts`),
 *  for the cache-cold bar's "Compact (≈ $X)". */
export function compactPrice(): Promise<import("./compactPrice").PriceFacts> {
  return invoke("compact_price");
}

/** Each reply's share of the plan's windows (item 323): the chat's
 *  `turn-usage.jsonl`, one line per turn, oldest first. */
export function turnUsage(session: string): Promise<TurnUsageLine[]> {
  return invoke("turn_usage", { session });
}

/** The window saw him in this chat (backlog 189): open and focused, or
 *  `input` — he just sent a message. The hook holds a call past the stop
 *  line for his answer only when he is. */
export function notePresence(session: string, input = false): Promise<void> {
  return invoke("note_presence", { session, input });
}

/** The chat's steering notes (backlog 295), as `agent::steer` keeps them:
 *  queued per agent id (`main` for the chat's own thread) and delivered. */
export interface SteerState {
  queued: Record<string, Array<{ id: string; text: string; at_ms: number; about?: string }>>;
  delivered: Array<{
    id: string;
    agent_id: string;
    text: string;
    at_ms: number;
    delivered_at_ms: number;
    tool: string;
    tool_use_id: string;
  }>;
}

/** Queue a note for a running subagent (backlog 295): the hook hands it to
 *  that agent on its next tool call. `tellMain` queues a copy for the
 *  chat's own next call. Rejects when it cannot be queued. */
export function steerSubagent(
  session: string,
  agentId: string,
  id: string,
  text: string,
  about: string | null,
  tellMain: boolean,
): Promise<void> {
  return invoke("steer_subagent", { session, agentId, id, text, about, tellMain });
}

export function steerState(session: string): Promise<SteerState> {
  return invoke("steer_state", { session });
}

/** A message he sent while the turn runs, into that turn (backlog 328):
 *  `turn` is the window's turn key. `false` when no turn takes it now —
 *  it stays queued for the next turn. */
export function injectMessage(
  turn: string,
  id: string,
  text: string,
  images: ImageInput[] = [],
  documents: DocumentInput[] = [],
): Promise<boolean> {
  // Files ride along since backlog 339; text-only calls send none.
  return invoke("inject_message", {
    turn,
    id,
    text,
    ...(images.length ? { images } : {}),
    ...(documents.length ? { documents } : {}),
  });
}

/** Send now (backlog 339): the CLI stops the step it is in and takes the
 *  message at once. `delivered` when the turn had already taken it,
 *  `not_hurried` when the CLI did not confirm the cancel (it goes at the
 *  next step — or at once, if its answer comes late: item 1309), `taken_back` when a Take back won the race (341),
 *  `not_running` when no turn takes it. */
export function sendNowInjected(turn: string, id: string): Promise<import("./midTurn").SendNowResult> {
  return invoke("send_now_injected", { turn, id });
}

/** Stop the subagents still running in a turn whose reply ended (backlog
 *  329); how many were asked to stop. With `note` (item 593), Nightloom's
 *  words to the main agent go with the stop: at once when it is idle, else
 *  at its next tool call (the chat's `session` names where that queue is). */
export function stopSubagents(turn: string, session?: string | null, note?: string | null): Promise<number> {
  return invoke("stop_subagents", { turn, session: session ?? null, note: note ?? null });
}

/** Restart one helper silent for 15 min (item 752, blocker 2345): stop that
 *  subagent alone (`stop_task`) and give the main agent `note`, which asks it
 *  to launch the helper again from the same prompt. `false` when the turn is
 *  gone or the helper no longer runs in it — nothing was stopped or sent. */
export function restartSubagent(turn: string, taskId: string, session: string | null, note: string): Promise<boolean> {
  return invoke("restart_subagent", { turn, taskId, session, note });
}

/** Take back a message sent into the running turn (backlog 328). */
export function takeBackInjected(turn: string, id: string): Promise<"cancelled" | "delivered"> {
  return invoke("take_back_injected", { turn, id });
}

/** Take back a note not yet delivered; `false` when it had already gone. */
export function unsteerSubagent(session: string, agentId: string, id: string): Promise<boolean> {
  return invoke("unsteer_subagent", { session, agentId, id });
}

/** His answer on the card at the stop line (backlog 189): `continue` lets
 *  this message's calls through to the end of the turn; `stop` refuses. */
export function budgetOverride(session: string, decision: "continue" | "stop" | "wrap", text?: string): Promise<void> {
  // Backlog 192: `continue` covers the chat while he stays at the Mac;
  // `wrap` carries `text`, the instruction to finish and hand off now.
  return invoke("budget_override", { session, decision, text });
}

/** The chat's checkpoint (nightshift backlog 104): the message helpers
 *  fork from, or null before the chat's first exchange. */
export function checkpoint(session: string): Promise<Checkpoint | null> {
  return invoke("checkpoint", { session });
}

/** "Fork from here" (backlog 104): helpers fork from the end of the
 *  exchange the message at `index` belongs to. */
export function setCheckpoint(session: string, index: number): Promise<Checkpoint> {
  return invoke("set_checkpoint", { session, index });
}

/** The folder a name would get, for the form's live path row. */
export function resolveNewProjectPath(name: string): Promise<NewProjectPath> {
  return invoke("resolve_new_project_path", { name });
}

/**
 * The New project form's Create: makes the folder (`path` when the user
 * picked one, else `<projects folder>/<slug>`), writes `AGENTS.md` when
 * instructions were given, registers under the typed name. Never idempotent
 * and never a picker — that is `createProject` from `pickFolder`.
 */
export function newProject(
  name: string,
  path: string | null,
  instructions: string,
  claudeMd = false,
): Promise<ProjectInfo> {
  return invoke("new_project", { name, path, instructions, claudeMd });
}

/** Backlog 432: whether a folder has a `CLAUDE.md` (never touched if so)
 *  and whether `~/.claude/practices/practices.md` is there to import. */
export function claudeMdOffer(path: string): Promise<{ exists: boolean; practices: boolean }> {
  return invoke("claude_md_offer", { path });
}

/** Backlog 432: write the practices `CLAUDE.md` into a project's folder;
 *  `false` when one was already there (left as it was). */
export function addPracticesClaudeMd(id: string): Promise<boolean> {
  return invoke("add_practices_claude_md", { id });
}

/**
 * Open a project: its chats become the listing and its folder the workspace.
 * Drops the active session, and does *not* re-connect — the caller does that
 * with the settings it already holds.
 */
export function openProject(id: string): Promise<ProjectInfo> {
  return invoke("open_project", { id });
}

export function closeProject(): Promise<null> {
  return invoke("close_project");
}

export function renameProject(id: string, name: string): Promise<ProjectInfo> {
  return invoke("rename_project", { id, name });
}

/** Remove a project from the list. Forgets; deletes nothing on disk. */
export function forgetProject(id: string): Promise<null> {
  return invoke("forget_project", { id });
}

// ---- notes: the project docspace and the knowledge base ----
//
// One `scope` argument rather than a second set of four calls: the operations
// are identical and only the folder differs.

export function listNotes(scope: NoteScope): Promise<Note[]> {
  return invoke("list_notes", { scope });
}

export function readNote(scope: NoteScope, name: string): Promise<string> {
  return invoke("read_note", { scope, name });
}

/** A note that is not text (nightshift backlog 307) — a PDF, an image, a
 *  deck dropped in the project's files — as the file tab draws it; null
 *  for text, which `readNote` reads. */
export function readNoteMedia(scope: NoteScope, name: string): Promise<FileTabData | null> {
  return invoke("read_note_media", { scope, name });
}

/** Where a `memory_where` hit opens (backlog 296): `[scope, name]` in the
 *  note editor, or null for a file the editor does not reach. */
export function memoryNoteFor(path: string): Promise<[NoteScope, string] | null> {
  return invoke("memory_note_for", { path });
}

/** Strike a memory line with today's date (backlog 296); the new line. */
export function memoryStrike(path: string, line: number, text: string): Promise<string> {
  return invoke("memory_strike", { path, line, text });
}

/** Write a note. Also how one is created; an empty note is a real note. */
export function saveNote(scope: NoteScope, name: string, content: string): Promise<Note> {
  return invoke("save_note", { scope, name, content });
}

/** To the docspace's trash (item 457). Item 471: the answer is where it
 *  went inside the trash (`people 2` for `.trash/notes/people 2`). */
export function deleteNote(scope: NoteScope, name: string): Promise<string> {
  return invoke("delete_note", { scope, name });
}

/** Item 471: unsaved drafts into the notes trash, each `[name inside the
 *  trash, text]`, beside its deleted note as `<stem> (unsaved draft).md`;
 *  the names written. */
export function trashNoteDrafts(scope: NoteScope, drafts: [string, string][]): Promise<string[]> {
  return invoke("trash_note_drafts", { scope, drafts });
}

/** The docspace as the Notes panel draws it (item 457): every note, every
 *  folder (`a/b`, no trailing slash; empty ones too), and whether the walk
 *  saw everything (false: a bound left something out, and the panel says so). */
export interface NoteTree {
  notes: Note[];
  folders: string[];
  complete: boolean;
}

export function listNoteTree(scope: NoteScope): Promise<NoteTree> {
  return invoke("list_note_tree", { scope });
}

/** Move or rename a note or a folder of notes (item 457); the new name.
 *  Refused when `to` is taken — a move never writes over a note. */
export function moveNote(scope: NoteScope, from: string, to: string): Promise<string> {
  return invoke("move_note", { scope, from, to });
}

/** Make a folder among the notes (item 457); its name as listed. */
export function newNoteFolder(scope: NoteScope, name: string): Promise<string> {
  return invoke("new_note_folder", { scope, name });
}

// ---- proposals: the dream's suggested edits to the two fixed files ----
//
// Listed, read, dismissed, marked applied — never written to the file from
// here. Applying is the editor's ordinary `saveNote` of a draft; `markApplied`
// only records afterwards what was saved.

/** Pending proposals for a fixed file, newest first. */
export function listProposals(scope: ProposalScope): Promise<ProposalEntry[]> {
  return invoke("list_proposals", { scope });
}

/** Move a proposal aside as turned down; it is kept under `dismissed/`. */
export function dismissProposal(scope: ProposalScope, id: string): Promise<null> {
  return invoke("dismiss_proposal", { scope, id });
}

/** Record that the draft made from a proposal was saved, with the saved text. */
export function markApplied(scope: ProposalScope, id: string, text: string): Promise<null> {
  return invoke("mark_applied", { scope, id, text });
}

/** Show a folder in the OS file manager; defaults to the docspace. */
export function reveal(path?: string): Promise<null> {
  return invoke("reveal", { path });
}

/** A file a reply named that exists, for the card under the reply
 *  (nightshift backlog 078). */
export interface NamedFile {
  path: string;
  size: number;
  /** Item 1221: a folder (size 0) — a placed one is its card, the cards under a reply skip it. */
  dir?: boolean;
}

/** Which of these paths are real files: one answer per path, in order,
 *  null for anything that is not an existing regular file. */
export function namedFiles(paths: string[]): Promise<(NamedFile | null)[]> {
  return invoke("named_files", { paths });
}

/** Show one file in the OS file manager, selected. Creates nothing. */
export function revealFile(path: string): Promise<null> {
  return invoke("reveal_file", { path });
}

/** Open a file in the application the OS pairs it with. */
export function openFile(path: string): Promise<null> {
  return invoke("open_file", { path });
}

/** A sent file's Save (nightshift backlog 343): the Save dialog, then a
 *  copy there. The saved path, or null when he cancelled. Refused for
 *  anything but a copy in `send_file`'s store. */
export function saveSentFile(path: string): Promise<string | null> {
  return invoke("save_sent_file", { path });
}

/** Item 1263: a sent spreadsheet's bytes (.csv / .tsv / .xlsx, a copy in `send_file`'s store) for its inline card. */
export function readSentFile(path: string): Promise<ArrayBuffer> {
  return invoke("read_sent_file", { path });
}

/** A sent file's drag out (backlog 343): a native file drag from the
 *  pointer, while the button is down. macOS only. */
export function dragSentFile(path: string): Promise<null> {
  return invoke("drag_sent_file", { path });
}

/** A file read for a tab (nightshift backlog 161): refused, in words,
 *  outside `chat`'s folders unless its own tools wrote it. */
export interface FileTabData {
  path: string;
  /** `html` (item 819): text, drawn as a sandboxed page with a Source switch. */
  kind: "text" | "markdown" | "html" | "image" | "pdf" | "other";
  media_type: string;
  size: number;
  text: string | null;
  data: string | null;
  /** Why it could be read: inside the chat's folders, written by it, or
   *  chosen by him (opened from the Finder, or marked for him — 377/378). */
  via: "folder" | "written" | "chosen";
}
export function readFileTab(path: string, chat: string | null): Promise<FileTabData> {
  return invoke("read_file_tab", { path, chat });
}

/** A picture or a video a reply names, for the strip under it (item 820):
 *  base64 bytes, or none past the reply's size limit (16 MB a picture,
 *  32 MB a video). Refused like `readFileTab`, except that a picture or a
 *  video under a temp folder (where a script's plot is saved) is read. */
export interface ReplyMediaData {
  path: string;
  kind: "image" | "video";
  media_type: string;
  size: number;
  data: string | null;
}
export function readReplyMedia(path: string, chat: string | null): Promise<ReplyMediaData> {
  return invoke("read_reply_media", { path, chat });
}

/** A `.tex` tab's rendered side (nightshift backlog 381): the PDF (base64)
 *  on success; else the TeX log and/or a message; `missing_tex` when this
 *  Mac has no TeX. Refused like `readFileTab`. */
export interface LatexRender {
  pdf: string | null;
  missing_tex: boolean;
  log: string | null;
  message: string | null;
}
export function renderLatex(path: string, chat: string | null): Promise<LatexRender> {
  return invoke("render_latex", { path, chat });
}

/** Files for him (nightshift backlog 377): the open project's, newest first. */
/** A chat's preview (nightshift item 430): a dev server the app runs for
 *  the chat between its messages (`preview.rs`'s `Snapshot`). */
export interface PreviewSnapshot {
  chat: string;
  command: string;
  cwd: string;
  port: number;
  url: string;
  status: "starting" | "listening" | "exited";
  exit_code: number | null;
  /** The last 200 lines, oldest first. */
  log: string[];
  started_ms: number;
  pgid: number | null;
  /** It ended with the app (a quit or restart), found at launch (item 445). */
  ended_by_app?: boolean;
}
export function previewList(): Promise<PreviewSnapshot[]> {
  return invoke("preview_list");
}
export function previewGet(chat: string): Promise<PreviewSnapshot | null> {
  return invoke("preview_get", { chat });
}
export function previewStop(chat: string): Promise<void> {
  return invoke("preview_stop", { chat });
}
/** Start an ended preview again with its command and port (item 445). */
export function previewRestart(chat: string): Promise<PreviewSnapshot> {
  return invoke("preview_restart", { chat });
}
/** Why previews are not served in this app process, or null (item 444). */
export function previewUnavailable(): Promise<string | null> {
  return invoke("preview_unavailable");
}

/** Claude's browser (nightshift item 508): the chat's Playwright browser the
 *  app keeps between messages, as `notes/runner-design/508-interface-2026-11-09.md`
 *  names it. The viewport is fixed; the tab letterboxes its picture. */
export interface BrowserStatus {
  /** The browser process is up. */
  live: boolean;
  url: string;
  title: string;
  held_by: "model" | "user";
  width: number;
  height: number;
  /** Open pages (target=_blank adds one); the active one is shown. */
  pages: number;
  /** A message is using it now (item 557); false between messages, while
   *  it is only kept for its logins. Absent from an older backend: read as
   *  in use. */
  in_use?: boolean;
}
/** x, y in page CSS pixels of the 1280×800 viewport. */
export type BrowserInput =
  | { kind: "click"; x: number; y: number; button: "left" | "right" | "middle"; clicks: 1 | 2; modifiers: string[] }
  | { kind: "move"; x: number; y: number }
  | { kind: "wheel"; x: number; y: number; dx: number; dy: number }
  | { kind: "key"; key: string; modifiers: string[] }
  | { kind: "text"; text: string };
export type BrowserNav = "back" | "forward" | "reload" | "goto";
export interface BrowserFrameEvent {
  session: string;
  seq: number;
  /** base64 */
  jpeg: string;
  w: number;
  h: number;
}
export type BrowserStatusEvent = { session: string } & BrowserStatus;
export interface BrowserDialogEvent {
  session: string;
  kind: "alert" | "confirm" | "prompt" | "file";
  message: string;
}
/** Null: this chat has no app-owned browser. */
export function claudeBrowserStatus(session: string): Promise<BrowserStatus | null> {
  return invoke("claude_browser_status", { session });
}
/** Frames flow only while some tab watches. */
export function claudeBrowserWatch(session: string, on: boolean): Promise<null> {
  return invoke("claude_browser_watch", { session, on });
}
/** The first input while the model holds the browser takes it for him. */
export function claudeBrowserInput(session: string, input: BrowserInput): Promise<null> {
  return invoke("claude_browser_input", { session, input });
}
export function claudeBrowserNav(session: string, action: BrowserNav, url?: string): Promise<null> {
  return invoke("claude_browser_nav", url === undefined ? { session, action } : { session, action, url });
}
/** `true` Take over, `false` Give back. */
export function claudeBrowserHold(session: string, held: boolean): Promise<BrowserStatus> {
  return invoke("claude_browser_hold", { session, held });
}
export function forYouFiles(): Promise<ForYouRow[]> {
  return invoke("for_you_files");
}
/** The manifest's length and time — re-read the list only when it moves. */
export function forYouStamp(): Promise<string> {
  return invoke("for_you_stamp");
}
/** A file marked for him shown in the Finder; a folder opened there. */
export function forYouReveal(path: string): Promise<null> {
  return invoke("for_you_reveal", { path });
}
/** Files opened with Nightloom from the Finder (backlog 378), each once. */
export function takeOpenedFiles(): Promise<string[]> {
  return invoke("take_opened_files");
}
/** `nightloom://new` links opened while or before the page ran (item 976), each once. */
export function takePromptLinks(): Promise<string[]> {
  return invoke("take_prompt_links");
}

/** Open an `https://` link in the browser. */
export function openUrl(url: string): Promise<null> {
  return invoke("open_url", { url });
}

/** Item 1075: one toast, banner or push as the log keeps it
 *  (`~/.nightloom/logs/toasts-errors.jsonl` / `toasts-info.jsonl`). */
export interface ToastLogEntry {
  /** Local wall time, 12-hour. */
  time: string;
  at_ms: number;
  text: string;
  kind: "error" | "info";
  /** `window`, an aside's window label, `banner`, `phone` or `push`. */
  source: string;
  /** A banner's title, or a toast's button. */
  title?: string | null;
}

/** Item 1075: write one toast to the toast log. Best effort. */
export function toastLog(text: string, kind: "error" | "info", source: string, action: string | null): Promise<null> {
  return invoke("toast_log", { text, kind, source, action });
}

/** Item 1075: the notification history, newest first. */
export function toastHistory(limit = 300): Promise<ToastLogEntry[]> {
  return invoke("toast_history", { limit });
}

/** Item 1278b: the batches chats started (the backend's registry). */
export function batchRuns(): Promise<import("./batchRun").BatchRun[]> {
  return invoke("batch_runs");
}
/** Item 1278b: ask a batch to send no more rows. 1278c: only the asking
 *  chat's run (with `aside`, that aside's key: only its own) is stopped. */
export function batchStop(id: string, chat: string, aside: string | null = null): Promise<string> {
  return invoke("batch_stop", { id, chat, aside });
}
/** Item 1278b: a batch's end was told — never again for this run. */
export function batchNotified(id: string): Promise<null> {
  return invoke("batch_notified", { id });
}

/** Post a banner through the OS notification centre (nightshift backlog
 *  079). Whether to — the window's focus, the setting — is decided here in
 *  `notify.ts`; the backend only posts. */
export function notify(title: string, body: string): Promise<null> {
  return invoke("notify", { title, body });
}

/** Tell the subscribed phones what happened in a chat (item 739): the
 *  backend sends nothing while he is at the Mac, and nothing of the reply
 *  is passed — the chat's name and the state are all a push says. */
export type PushWhat = "done" | "failed" | "limit" | "approval" | "question" | "reminder" | "set_aside" | "unattended" | "stuck";
/** `detail`: a stuck run's line (item 784), the one push that says what ran. */
export function pushNote(what: PushWhat, chat: string | null, label: string | null, project: string | null, detail: string | null = null): Promise<null> {
  return invoke("push_note", { what, chat, label, project, detail });
}

/** The Refresh-now banner (backlog 116): its click comes back as the
 *  `usage-banner-clicked` event. */
export function notifyUsageRefreshed(title: string, body: string): Promise<null> {
  return invoke("notify_usage_refreshed", { title, body });
}

/** The needs-you banner with its one button (item 973): Allow when
 *  `allow`, else Deny; close ("Later") answers nothing. A press comes back
 *  as `approval-banner-answered` naming `id`. Off macOS a plain banner. */
export function notifyApproval(id: string, title: string, body: string, allow: boolean): Promise<null> {
  return invoke("notify_approval", { id, title, body, allow });
}

/** The keep-awake switches (nightshift backlog 101), for the holder in
 *  `power.rs`; `sleep.ts` keeps them and sends them at start-up and on
 *  each change. */
export function setPowerPrefs(prefs: { keepAwake: boolean; keepDisplayAwake: boolean }): Promise<null> {
  return invoke("set_power_prefs", { prefs });
}

/** Item 912: hold the Mac awake by `name` (on) or let it go — `power.rs`'s
 *  child, by the same switches as a turn's hold. */
export function powerHold(name: string, on: boolean): Promise<null> {
  return invoke("power_hold", { name, on });
}

/** Whole-app zoom (nightshift backlog 108): the webview's page zoom, 1 is
 *  Actual Size. `zoom.ts` keeps the factor; Rust only sets it. */
export function setZoom(factor: number): Promise<null> {
  return invoke("set_zoom", { factor });
}

/** The terminal pane's shells (nightshift backlog 113; `terminal.rs`). A
 *  shell is a pty in `cwd` running the login shell; its output arrives as
 *  `terminal-data` events (base64), its end as `terminal-exit`, and the
 *  foreground command's name as `terminal-title`. */
export interface ShellInfo {
  id: number;
  pid: number | null;
  shell: string;
  cwd: string;
  /** Item 1202: his zsh's prompt-mark token; null for a block's pty or another shell. */
  mark?: string | null;
}
export function terminalOpen(cwd: string, cols: number, rows: number): Promise<ShellInfo> {
  return invoke("terminal_open", { cwd, cols, rows });
}
/** A block of a reply's, run under his login shell in its own pty (item 503). */
export function terminalRun(cwd: string, cols: number, rows: number, command: string): Promise<ShellInfo> {
  return invoke("terminal_run", { cwd, cols, rows, command });
}
/** The folder an ended block's shell was in, once; null when none was left (backlog 529). */
export function terminalRunCwd(id: number): Promise<string | null> {
  return invoke("terminal_run_cwd", { id });
}
export function terminalWrite(id: number, data: string): Promise<null> {
  return invoke("terminal_write", { id, data });
}
export function terminalResize(id: number, cols: number, rows: number): Promise<null> {
  return invoke("terminal_resize", { id, cols, rows });
}
export function terminalClose(id: number): Promise<null> {
  return invoke("terminal_close", { id });
}
/** Item 1275's follow-up: every open Agent commands tab, in strip order,
 *  so a chat's `terminals` tool lists them and `read_terminal` reads them. */
export function terminalAgentTabs(tabs: { chat: string; cwd: string }[]): Promise<null> {
  return invoke("terminal_agent_tabs", { tabs });
}
/** xterm.js has drawn `bytes` more of a shell's output (backlog 135's
 *  flow control): past 256 KB unacknowledged the shell's output waits. */
export function terminalAck(id: number, bytes: number): Promise<null> {
  return invoke("terminal_ack", { id, bytes });
}

/** Where the per-model instruction files live (`~/.nightloom/models`);
 *  null on a machine with no user config directory. */
export function modelInstructionsDir(): Promise<string | null> {
  return invoke("model_instructions_dir");
}

/** Where the Chat instructions live (`~/.nightloom/CHAT.md`, nightshift
 *  backlog 102); null on a machine with no user config directory. */
export function chatInstructionsPath(): Promise<string | null> {
  return invoke("chat_instructions_path");
}

/** The practices layer (nightshift item 738): his switch for every chat,
 *  and the file's path and size (`bytes` null when there is no file). */
export interface PracticesLayer {
  on: boolean;
  path: string | null;
  bytes: number | null;
}
export function practicesLayer(): Promise<PracticesLayer> {
  return invoke("practices_layer");
}
export function setPracticesLayer(on: boolean): Promise<PracticesLayer> {
  return invoke("set_practices_layer", { on });
}

// ---- the knowledge base ----

/** Where the vault is; null on a machine with no user config directory. */
export function knowledgeInfo(): Promise<KnowledgeInfo | null> {
  return invoke("knowledge_info");
}

/** The window's timing of a launch step, for `<config>/logs/startup.log` (item 220). */
export function startupMark(step: string, ms: number, detail?: string): Promise<null> {
  return invoke("startup_mark", { step, ms, detail });
}

/** One line of `<config>/logs/handoffs.jsonl` (item 757): a hand-off, or one
 *  of its next chat's first turns (`handoffLog.ts` builds it). */
export function logHandoff(record: Record<string, unknown>): Promise<null> {
  return invoke("handoff_log", { record });
}

/**
 * Point the vault at a folder, or back at the default with `null`.
 *
 * Moves nothing — both folders are left as they are, which is what makes an
 * existing Obsidian vault usable as-is.
 */
export function setKnowledgeDir(dir: string | null): Promise<KnowledgeInfo | null> {
  return invoke("set_knowledge_dir", { dir });
}

/** The vault as notes and the links between them. */
export function knowledgeGraph(): Promise<LinkGraph> {
  return invoke("knowledge_graph");
}

/** Observations awaiting the next dream. */
export function dreamStatus(): Promise<number> {
  return invoke("dream_status");
}

/**
 * Run one consolidation pass over the observation log. Streams
 * `dream-event`s (the `TurnEvent` shape, on its own channel) while it works,
 * and resolves with what the pass did.
 */
export function dream(args: PassArgs): Promise<DreamReport> {
  return invoke("dream", {
    provider: args.provider,
    model: args.model,
    baseUrl: args.baseUrl,
    thinking: args.thinking,
    binary: args.binary,
    safeMode: args.safeMode,
  });
}

/**
 * What a background pass runs on. `provider` is a provider kind, or
 * `"claude-code"` for the Claude Code engine (2026-09-16), in which case
 * `model` is a CLI alias and `binary` / `safeMode` are the rail's agent
 * settings; `baseUrl` and `thinking` are the provider's alone.
 */
export interface PassArgs {
  provider: string;
  model?: string;
  baseUrl?: string;
  thinking?: string;
  binary?: string;
  safeMode?: boolean;
}

/** What the thread lift did (item 1038), flattened by the backend. */
export interface LiftReport {
  lifted: number;
  interrupted: boolean;
  /** The daily pass's clause, or null when nothing was due. */
  line: string | null;
  projects: {
    project: string;
    threads: { slug: string; sent: number; waiting: number; listed: number; older: number }[];
    gone: string[];
    skipped: string[];
    refused: number;
    git: string;
  }[];
}

/** The thread lift (item 1038): settled thread conclusions into each
 *  project's memory, on the dream's connection. Apply only; the dry run
 *  (`apply: false`) returns the plan, for the CLI-style check. */
export function liftThreads(args: PassArgs): Promise<LiftReport> {
  return invoke("lift_threads", {
    provider: args.provider,
    model: args.model,
    baseUrl: args.baseUrl,
    thinking: args.thinking,
    binary: args.binary,
    safeMode: args.safeMode,
    apply: true,
  });
}

/** Interrupt the in-flight dream; nothing is consumed. */
export function cancelDream(): Promise<null> {
  return invoke("cancel_dream");
}

/** Session logs with bytes past their capture watermark. */
export function captureStatus(): Promise<number> {
  return invoke("capture_status");
}

/** Milliseconds since the Mac last saw a key or the pointer, or null when
 *  it cannot be read (nightshift item 278: the nightly pass waits for it). */
/** Whether this is a debug build on a scratch `NIGHTLOOM_HOME` (item 1002):
 *  the automatic daily pass stays off there. */
export function devScratchHome(): Promise<boolean> {
  return invoke("dev_scratch_home");
}

export function macIdleMs(): Promise<number | null> {
  return invoke("mac_idle_ms");
}

/**
 * Run one capture pass over the session logs. Streams `capture-event`s (the
 * `TurnEvent` shape, on its own channel) while it works, and resolves with
 * what the pass did.
 */
export function capture(args: PassArgs, chat?: string): Promise<CaptureReport> {
  return invoke("capture", {
    provider: args.provider,
    model: args.model,
    baseUrl: args.baseUrl,
    thinking: args.thinking,
    binary: args.binary,
    safeMode: args.safeMode,
    // "Save memory from this chat" (backlog 371): that one chat, whatever
    // the cutoff; absent, the whole pass.
    ...(chat ? { chat } : {}),
  });
}

/**
 * One backfill run (item 779): the capture pass over the older outside
 * Claude Code sessions, at most a few model calls this run and `cap` today.
 * An empty report when nothing older is unread or the day's cap is spent.
 */
export function captureBackfill(args: PassArgs, cap: number): Promise<CaptureReport> {
  return invoke("capture", {
    provider: args.provider,
    model: args.model,
    baseUrl: args.baseUrl,
    thinking: args.thinking,
    binary: args.binary,
    safeMode: args.safeMode,
    backfillCap: cap,
  });
}

/** The backfill's numbers: older sessions left, today's calls against `cap`. */
export function captureBackfillStatus(cap: number): Promise<BackfillStatus> {
  return invoke("capture_backfill_status", { cap });
}

/** Interrupt the in-flight capture; the chat it stopped in is re-read next time. */
export function cancelCapture(): Promise<null> {
  return invoke("cancel_capture");
}

// ---- the notification centre and the daily pass (nightshift backlog 069) ----

/** Every pending proposal, the user's and every project's. */
export function centreProposals(): Promise<ProposalNotice[]> {
  return invoke("centre_proposals");
}

/** The newest dream commits per folder, with the files each touched. */
export function centreDreamCommits(limit?: number): Promise<DreamCommit[]> {
  return invoke("centre_dream_commits", { limit });
}

/** Version Claude Code's memory folders and list the newest changes
 *  (item 751): his files are read, never written. */
export function centreClaudeMemory(limit?: number): Promise<MemoryCommit[]> {
  return invoke("centre_claude_memory", { limit });
}

/** One Claude Code memory change's patch, whole or for one file. */
export function centreClaudeMemoryDiff(hash: string, file?: string): Promise<string> {
  return invoke("centre_claude_memory_diff", { hash, file });
}

/** Mirror Claude Code sessions Nightloom did not start, said-only, so
 *  search_chats and capture read them (item 751). */
export function outsideSync(): Promise<OutsideSync> {
  return invoke("outside_sync");
}

/** One dream commit's patch, whole or for one file. */
export function centreDreamDiff(repo: string, hash: string, file?: string): Promise<string> {
  return invoke("centre_dream_diff", { repo, hash, file });
}

/** Put one file back as it was before the dream's commit, committed; the
 *  sentence returned is the toast. */
export function centreRevertFile(repo: string, hash: string, file: string): Promise<string> {
  return invoke("centre_revert_file", { repo, hash, file });
}

/** The dream's `AGENTS.md` writes that no commit carries (backlog 344). */
export function centreApplied(limit?: number): Promise<AppliedNotice[]> {
  return invoke("centre_applied", { limit });
}

/** One such write's diff: the copy from before against the text written. */
export function centreAppliedDiff(project: string | null, id: string): Promise<string> {
  return invoke("centre_applied_diff", { project, id });
}

/** Put the file back from the copy kept before the dream; the sentence is the toast. */
export function centreRevertApplied(project: string | null, id: string): Promise<string> {
  return invoke("centre_revert_applied", { project, id });
}

/** The running build's version and binary stamp. */
export function buildStamp(): Promise<BuildStamp> {
  return invoke("build_stamp");
}

/** The tidy step over the vault and every project's memory folder: a dry
 *  run with `apply` false, a move (committed) with it true. */
export function tidyMemory(apply: boolean, days?: number): Promise<TidyOutcome[]> {
  return invoke("tidy_memory", { apply, days });
}

// ---- Nightshift ----

/** Every registered project with whether it is a Nightshift project. */
export function nightshiftProjects(): Promise<NightshiftRow[]> {
  return invoke("nightshift_projects");
}

/** One row, fresh — what the surface re-reads on a change event. */
export function nightshiftProject(projectId: string): Promise<NightshiftRow> {
  return invoke("nightshift_project", { projectId });
}

/**
 * **Enable Nightshift** on a project: scaffold `<workspace>/nightshift/`.
 * `kind` defaults to `research`. Resolves with the row and the scaffold's
 * notes (what it could not do).
 */
export function nightshiftEnable(
  projectId: string,
  kind?: string,
  runner?: string,
): Promise<[NightshiftRow, string[]]> {
  return invoke("nightshift_enable", { projectId, kind, runner });
}

/**
 * **Disable Nightshift** on a project: rename `nightshift.json` to
 * `nightshift.json.disabled`. Deletes nothing; refused while a shift is
 * live. Only after the warning has been shown and confirmed.
 */
export function nightshiftDisable(projectId: string): Promise<NightshiftRow> {
  return invoke("nightshift_disable", { projectId });
}

/**
 * The one runner install a registered project shows — the nightshift repo
 * itself when it is a project here — or null. What the Enable form starts
 * with.
 */
export function nightshiftDefaultRunner(): Promise<string | null> {
  return invoke("nightshift_default_runner");
}

export function nightshiftItems(projectId: string): Promise<ItemList> {
  return invoke("nightshift_items", { projectId });
}

/** Rewrite `backlog/order.json`. Refused while a shift is live. */
export function nightshiftSetOrder(
  projectId: string,
  order: string[],
): Promise<string[]> {
  return invoke("nightshift_set_order", { projectId, order });
}

/** Scaffold a backlog item; returns the new id. */
export function nightshiftNewItem(projectId: string, title: string, kind: string): Promise<string> {
  return invoke("nightshift_new_item", { projectId, title, kind });
}

/** Move an item to backlog/trash/ and drop it from the order; returns where it went. */
export function nightshiftDeleteItem(projectId: string, id: string): Promise<string> {
  return invoke("nightshift_delete_item", { projectId, id });
}

/** Replace an item's whole text (the Edit screen's Save). */
export function nightshiftWriteItem(projectId: string, id: string, text: string): Promise<null> {
  return invoke("nightshift_write_item", { projectId, id, text });
}

export function nightshiftBlockers(projectId: string): Promise<BlockerList> {
  return invoke("nightshift_blockers", { projectId });
}

/** A question a chat's turn ended on, and his answer to it (item 753). */
export interface AnsweredAsk {
  question: string;
  answer: string;
  options: string[];
  chat: string;
  /** "2026-11-16 9:05 AM". */
  when: string;
}

/** File it as an answered blocker in his words, in the project's Nightshift
 *  root or its `blockers/` folder; null (nothing written) for a project
 *  with neither. */
export function askFileAnswer(projectId: string, ask: AnsweredAsk): Promise<{ id: string; file: string } | null> {
  return invoke("ask_file_answer", { projectId, ask });
}

/**
 * Write `## Answer` and flip `status` to `answered` — the two edits the
 * contract gives the GUI. Refused while a shift is live.
 */
export function nightshiftAnswerBlocker(
  projectId: string,
  id: string,
  answer: string,
): Promise<Blocker> {
  return invoke("nightshift_answer_blocker", { projectId, id, answer });
}

export function nightshiftShifts(projectId: string): Promise<ShiftSummary[]> {
  return invoke("nightshift_shifts", { projectId });
}

/** The last `maxBytes` of a shift's `run.log` (default 64 KiB). */
export function nightshiftShiftLog(
  projectId: string,
  shiftId: string,
  maxBytes?: number,
): Promise<string> {
  return invoke("nightshift_shift_log", { projectId, shiftId, maxBytes });
}

/**
 * A plan the way `shiftctl plan synth` would write it, with a fresh shift
 * id, for the plan form to start from. Writes nothing.
 */
export function nightshiftSynthPlan(
  projectId: string,
  maxUnits?: number,
  until?: string,
  budgetUsd?: number,
): Promise<Plan> {
  return invoke("nightshift_synth_plan", {
    projectId,
    maxUnits,
    until,
    budgetUsd,
  });
}

/**
 * Write `shifts/<id>/plan.json`. Resolves with its root-relative path — the
 * argument `nightshiftLaunch` takes. Refused while a shift is live and when
 * the plan exists.
 */
export function nightshiftWritePlan(
  projectId: string,
  plan: Plan,
): Promise<string> {
  return invoke("nightshift_write_plan", { projectId, plan });
}

/**
 * Launch the runner on a written plan, detached. macOS only; elsewhere it
 * rejects saying so. Resolves with the wrapper pid.
 */
export function nightshiftLaunch(
  projectId: string,
  planPath: string,
): Promise<number> {
  return invoke("nightshift_launch", { projectId, planPath });
}

/**
 * Hold a plan and launch it at `fireAtMs` (epoch milliseconds): the backend
 * writes `plan.json` — with the id re-minted to the launch moment — and
 * starts the runner, then emits `nightshift-launched`. Replaces a pending
 * launch on the same project; refused while a shift is live.
 */
export function nightshiftScheduleLaunch(
  projectId: string,
  plan: Plan,
  fireAtMs: number,
): Promise<PendingLaunch> {
  return invoke("nightshift_schedule_launch", { projectId, plan, fireAtMs });
}

export function nightshiftCancelLaunch(projectId: string): Promise<null> {
  return invoke("nightshift_cancel_launch", { projectId });
}

export function nightshiftPendingLaunch(
  projectId: string,
): Promise<PendingLaunch | null> {
  return invoke("nightshift_pending_launch", { projectId });
}

/** The runner's own usage probe (`bin/usagectl.py --json`), for the Start
 *  field's "when usage resets". Rejects when the probe is missing or unreadable. */
export function nightshiftUsage(projectId: string): Promise<NightshiftUsage> {
  return invoke("nightshift_usage", { projectId });
}

export function nightshiftInterviewStart(projectId: string, idea: string, model?: string): Promise<InterviewView> {
  return invoke("nightshift_interview_start", { projectId, idea, model: model ?? null });
}
export function nightshiftInterviewSend(projectId: string, text: string): Promise<InterviewView> {
  return invoke("nightshift_interview_send", { projectId, text });
}
export function nightshiftInterviewState(projectId: string): Promise<InterviewView | null> {
  return invoke("nightshift_interview_state", { projectId });
}
export function nightshiftInterviewCancel(projectId: string): Promise<null> {
  return invoke("nightshift_interview_cancel", { projectId });
}
export function nightshiftInterviewWrite(projectId: string): Promise<InterviewWritten> {
  return invoke("nightshift_interview_write", { projectId });
}

export function nightshiftMornings(projectId: string): Promise<Morning[]> {
  return invoke("nightshift_mornings", { projectId });
}

/**
 * A morning page by name, or the newest when `name` is omitted. `null` for a
 * project with no page yet — an ordinary state, not an error.
 */
export function nightshiftMorning(
  projectId: string,
  name?: string,
): Promise<MorningPage | null> {
  return invoke("nightshift_morning", { projectId, name });
}

export function nightshiftNotes(projectId: string): Promise<NoteEntry[]> {
  return invoke("nightshift_notes", { projectId });
}

/** Any text file inside the contract root by relative path. */
export function nightshiftReadFile(
  projectId: string,
  path: string,
): Promise<string> {
  return invoke("nightshift_read_file", { projectId, path });
}

/** What one unit changed: the diff of its commit. */
export function nightshiftDiff(
  projectId: string,
  sha: string,
): Promise<string> {
  return invoke("nightshift_diff", { projectId, sha });
}

/** What a whole shift changed: `head_at_start..HEAD` from its `status.json`. */
export function nightshiftShiftDiff(
  projectId: string,
  shiftId: string,
): Promise<string> {
  return invoke("nightshift_shift_diff", { projectId, shiftId });
}

/**
 * The diff a revert of this shift would discard, and whether the tree is
 * clean enough to do it. Shown before `nightshiftRevert` is offered.
 */
export function nightshiftRevertPreview(
  projectId: string,
  shiftId: string,
): Promise<RevertPreview> {
  return invoke("nightshift_revert_preview", { projectId, shiftId });
}

/**
 * `git reset --hard <head_at_start>`. Only with `confirm`; the caller has
 * shown the preview and the user has said yes. Never automatic.
 */
export function nightshiftRevert(
  projectId: string,
  shiftId: string,
  confirm: boolean,
): Promise<RevertPreview> {
  return invoke("nightshift_revert", { projectId, shiftId, confirm });
}

/**
 * Watch a project's contract root; a change emits a `nightshift-change`
 * window event (`NightshiftChange`). Replaces an existing watch on the same
 * project.
 */
export function nightshiftWatch(projectId: string): Promise<null> {
  return invoke("nightshift_watch", { projectId });
}

/**
 * Item 869: watch this window's project notes and the knowledge base; an
 * outside add, remove or rename emits `notes-changed` (`NotesChanged` in
 * notesFollow.ts: the scope and the batch's paths). Kept
 * when the folders are unchanged; refused while one does not exist yet.
 */
export function watchNotes(): Promise<null> {
  return invoke("watch_notes");
}

export function nightshiftUnwatch(projectId: string): Promise<null> {
  return invoke("nightshift_unwatch", { projectId });
}

// ---- the phone page over the tailnet (nightshift backlog 091, Shape B) ----
// The listener's switch and its token; `remote.rs`. Off by default; every
// call answers with the card's whole state.

export function remoteStatus(): Promise<RemoteStatus> {
  return invoke("remote_status");
}

/** Bind the Mac's tailnet address at `port` (the last one when omitted);
 *  refused with a sentence naming Tailscale when there is none. */
export function remoteStart(port?: number): Promise<RemoteStatus> {
  return invoke("remote_start", { port: port ?? null });
}

export function remoteStop(): Promise<RemoteStatus> {
  return invoke("remote_stop");
}

export function remoteSetKeepAwake(on: boolean): Promise<RemoteStatus> {
  return invoke("remote_set_keep_awake", { on });
}

/** The token, made if there is none; `regenerate` replaces it, and every
 *  phone must scan again. */
export function remoteToken(regenerate: boolean): Promise<RemoteStatus> {
  return invoke("remote_token", { regenerate });
}

/** Item 993g: a phone in Settings → Phone's lists. No code: only the phone shows an ask's code, and he types it here
 *  (review 2026-11-27, finding 1). */
export interface PhoneKeyRow {
  id: string;
  name: string;
  at: string;
}
/** Item 993g: the phones asking to send from a card and the phones allowed; `error` when the Keychain could not be
 *  read (then no phone can send). */
export interface PhoneKeys {
  asked: PhoneKeyRow[];
  allowed: PhoneKeyRow[];
  error: string | null;
}
export function phoneKeysList(): Promise<PhoneKeys> {
  return invoke("phone_keys_list");
}
/** Item 993g: his Allow click (Settings → Phone), with the code he typed from his phone's screen. The only way a
 *  phone becomes allowed to send; called from `PhoneKeys.svelte` and nowhere else. A wrong code is refused (three
 *  drop the ask). */
export function phoneKeyAllow(id: string, code: string): Promise<PhoneKeys> {
  return invoke("phone_key_allow", { id, code });
}
export function phoneKeyDeny(id: string): Promise<PhoneKeys> {
  return invoke("phone_key_deny", { id });
}
/** Item 993g: he removed an allowed phone; it sends nothing until allowed again. */
export function phoneKeyRevoke(id: string): Promise<PhoneKeys> {
  return invoke("phone_key_revoke", { id });
}

/** The window's answer to a phone's `remote-send` (backlog 132): the
 *  listener is waiting on it to answer the phone — sent, queued behind
 *  the chat's turn, or not taken and why. */
export function remoteSent(id: number, queued: boolean, error: string | null): Promise<null> {
  return invoke("remote_sent", { id, queued, error });
}

// ---- Home (nightshift item 763) ----

/** Home's project, today's chat, its folder, brief and scan time. */
/** Item 763 H6: Home's unattended spend today (percent of the week), its daily cap, and why its runs are paused. */
export interface HomeToday {
  points: number;
  cap: number;
  week: number | null;
  five_hour: number | null;
  stop: string | null;
  /** Item 1050: phones the Mac would push to; 0 = none would be told. */
  phones?: number;
}
export function homeToday(): Promise<HomeToday> {
  return invoke("home_today");
}

export function homeInfo(): Promise<HomeInfo> {
  return invoke("home_info");
}
/** Home's feed, newest first, and when he last marked it seen. */
export function homeFeed(limit?: number): Promise<HomeFeed> {
  return invoke("home_feed", limit === undefined ? {} : { limit });
}
/** Mark the feed seen now; the new seen time. */
export function homeMarkSeen(): Promise<string> {
  return invoke("home_mark_seen");
}
/** Item 767: Settings → Outside control's card. */
export function doorCard(): Promise<import("./door").DoorCard> {
  return invoke("door_card");
}
/** Item 767: the switch — read only (false) or start and message (true). */
export function doorSetWrites(writes: boolean): Promise<import("./door").DoorCard> {
  return invoke("door_set_writes", { writes });
}
/** Item 767: chat id → who started it from outside (the sidebars' mark). */
export function doorStarted(): Promise<Record<string, string>> {
  return invoke("door_started");
}
/** Item 763 H5: Home's Start cards and the chats it started (the read is also a look of the routes' clock). */
export function homeRoutes(): Promise<RoutesReply> {
  return invoke("home_routes");
}
/** His tap on a Start card: the prompt as he left it; his pick on a cold card. */
export function homeRouteStart(id: string, prompt: string | null, pick: RoutePick | null): Promise<HomeRoute> {
  return invoke("home_route_start", { id, prompt, pick });
}
/** His Dismiss on a Start card. */
export function homeRouteDismiss(id: string): Promise<HomeRoute> {
  return invoke("home_route_dismiss", { id });
}
/** Save his standing brief for Home. */
export function homeSaveBrief(text: string): Promise<null> {
  return invoke("home_save_brief", { text });
}

/** Item 993d: the item a card was opened on, as the connector call needs it. */
export interface RefActItem {
  kind: string;
  id: string;
  src: string;
  cal?: string;
  name: string;
}
/** What the connector answered: done, not there any more, or an error — each with its one line. */
export interface RefActReceipt {
  /** `unknown` (993e review): a mail was let through and no success came back — it may have gone. */
  outcome: "done" | "not_found" | "error" | "unknown";
  text: string;
}
/**
 * Item 993d: run his click in a card — one connector call in its own throwaway Haiku process, let through by a
 * one-time pass for exactly this call. Call it only from the card's own confirm button (`refAct.ts`): this is
 * the one way anything is sent, and nothing but his click may start it (blocker 2304).
 */
export function refAct(item: RefActItem, act: { type: "rsvp" | "saveDraft" | "send"; [k: string]: unknown }, binary?: string, safeMode?: boolean): Promise<RefActReceipt> {
  return invoke("ref_act", { item, act, binary, safeMode });
}

/** Item 993f: the "may have gone" lock the Mac keeps for both screens (set by an unknown outcome on the Mac or the
 *  phone), or null. */
export function refLock(key: string, mark?: string | null): Promise<string | null> {
  return invoke("ref_lock", { key, mark: mark ?? null });
}
/** Item 993f: he checked Gmail's Sent on the Mac's card: the lock goes for both screens. */
export function refChecked(key: string): Promise<void> {
  return invoke("ref_checked", { key });
}

/** Item 993e (review finding 1): an email's own headers, read through the connector's read-only `get_message`. */
export interface RefHeads {
  from: string;
  from_name?: string;
  to: string[];
  cc: string[];
  subject?: string;
  /** Display names by lower-case address. */
  names: Record<string, string>;
}
/** Read an email's headers before its reply can be sent: one read-only call, its own throwaway process. */
export function refRead(item: RefActItem, binary?: string, safeMode?: boolean): Promise<RefHeads> {
  return invoke("ref_read", { item, binary, safeMode });
}
/** A card action that was on its way when Nightloom last quit or died (993e): the item's `refKey`, what was going
 *  ("a reply to a@x", never "Sent"), the item's name, and whether it was a mail (an RSVP is not). */
export interface RefUnfinished {
  key: string;
  what: string;
  item: string;
  mail: boolean;
}
/** Card actions that were on their way when Nightloom last quit (read once, then cleared). */
export function refUnfinished(): Promise<RefUnfinished[]> {
  return invoke("ref_unfinished");
}

/** Item 804: what Home can reach, from the last check (nothing is run). */
export function homeReach(): Promise<HomeReach> {
  return invoke("home_reach");
}

/** Item 804: ask Claude Code what it reaches now (no model request). */
export function homeReachCheck(binary?: string): Promise<HomeReach> {
  return invoke("home_reach_check", binary ? { binary } : {});
}
/** Item 845: one connector checked on its own (Watch's per-source Check now). */
export function homeReachCheckOne(connector: string, binary?: string): Promise<HomeReach> {
  return invoke("home_reach_check_one", binary ? { connector, binary } : { connector });
}

/** Item 804: turn one connector on or off for Home. */
export function homeReachSet(connector: string, on: boolean): Promise<HomeReach> {
  return invoke("home_reach_set", { connector, on });
}

/** Item 845: one task on Home's stage, as Home's `update_task` wrote it (`data` is the view's own payload). */
export interface HomeTask {
  id: string;
  view: string;
  name: string;
  doing: string;
  step: number;
  of: number;
  state: "live" | "done" | string;
  needs: number;
  why: string;
  data: unknown;
  started_at: string;
  updated_at: string;
}
/** Item 845: the tasks on Home's stage, oldest first (a file read; no model). */
export function homeTasks(): Promise<HomeTask[]> {
  return invoke("home_tasks");
}
/** Item 845: one click of his that Home reads at its next look (a "kind B" control), in plain words. */
export function homeTaskEvent(task: string, view: string, line: string): Promise<null> {
  return invoke("home_task_event", { task, view, line });
}
/** Item 845 (846 §7 step 3): the view in focus on the stage, for the header on his next message to Home. */
export function homeStageFocus(view: string, task: string): Promise<null> {
  return invoke("home_stage_focus", { view, task });
}
/** Item 845: his × on a task's tab — the tab goes; the work is not stopped. */
export function homeTaskClose(id: string): Promise<null> {
  return invoke("home_task_close", { id });
}

/** Item 808: Messages, Contacts, Reminders and the Calendar app — status read now, no dialog. */
export function homeSources(): Promise<HomeSource[]> {
  return invoke("home_sources");
}

/** Item 808: his Allow on a row (the one place macOS may show its dialog). */
export function homeSourceAllow(id: SourceId): Promise<HomeSource[]> {
  return invoke("home_source_allow", { id });
}

/** Item 808: his On/Off switch on an allowed row. */
export function homeSourceSet(id: SourceId, on: boolean): Promise<HomeSource[]> {
  return invoke("home_source_set", { id, on });
}

// ---- feedback to the agent (nightshift item 805) ----------------------------

/** What the feedback box sends: his words and what it attaches. */
export interface FeedbackNote {
  text: string;
  surface: string;
  chat?: string | null;
  chat_title?: string | null;
  project?: string | null;
  /** Item 815: the images he attached, base64; the service saves them
   *  beside the item under `backlog/shots/`. */
  attach?: { data: string; kind: "paste" | "page" }[];
}
export interface FeedbackFiled {
  project: string;
  item: string;
  file: string;
}
export interface FeedbackSent {
  filed: FeedbackFiled | null;
  pending_why: string | null;
  saved: string | null;
  also_filed: FeedbackFiled[];
}
/** File his feedback as a backlog item (saved first, so nothing is lost). */
export function feedbackSend(note: FeedbackNote): Promise<FeedbackSent> {
  return invoke("feedback_send", { note });
}
/** File what was saved but not filed (a shift was live); at launch. */
export function feedbackFlush(): Promise<FeedbackFiled[]> {
  return invoke("feedback_flush");
}
/** Item 815: a PNG (base64) of the page as WebKit renders it — no screen
 *  capture, so no permission dialog. */
export function feedbackPageShot(): Promise<string> {
  return invoke("feedback_page_shot");
}

// ---- the image tool that is not built yet (nightshift item 823) -------------

/** One `generate_image` call, as its log line has it. */
export interface ImageCall {
  at: string;
  engine: string;
  chat?: string | null;
  project?: string | null;
  /** Absent for a chat that writes nothing (`private`). */
  prompt?: string | null;
  size?: string | null;
  style?: string | null;
  edit?: string | null;
  private?: boolean;
}
export interface ImageCallSummary {
  total: number;
  /** Calls in the last `recent_days` days. */
  recent: number;
  recent_days: number;
  /** Newest first, at most 200. */
  calls: ImageCall[];
  path: string;
}
/** The image tool's count and its calls, from `~/.nightloom/logs/image-tool-calls.jsonl`. */
export function imageToolCalls(): Promise<ImageCallSummary> {
  return invoke("image_tool_calls");
}

// ---- the `codex` engine (item 1120): a ChatGPT plan through OpenAI's Codex CLI ----

/** The ChatGPT models the Codex CLI lists, cached by the backend; rejects with a sentence when Codex is
 *  not installed or signed out and nothing is cached. */
export function codexModels(force?: boolean): Promise<import("./types").CodexModel[]> {
  return invoke("codex_models", { force });
}

export interface CodexConnectArgs {
  model?: string;
  workspace?: string;
  approval: boolean;
  effort?: string;
}

/** Connect the `codex` engine; the same answer `connect` gives, `engine: "codex"`. Rejects with a sentence:
 *  not installed (with the install hint), or signed out. */
export function connectCodex(args: CodexConnectArgs): Promise<ConnectResult> {
  return invoke("connect_codex", { args });
}

/** One turn on the `codex` engine. It streams the `turn-event`s `send` does; `stopKey` names it for
 *  `cancel` before its chat is known, as `send`'s. */
export function sendCodex(
  text: string,
  stopKey?: string,
  images: ImageInput[] = [],
  documents: DocumentInput[] = [],
  files: FileInput[] = [],
  council: import("./council").CouncilRequest | null = null,
  // Item 1177: a scheduled job's run, in its own chat and project, off screen.
  job: JobTarget | null = null,
): Promise<import("./types").CodexTurn> {
  // Item 1121: only what is set crosses, so a text-only turn stays `{ text, stopKey }`.
  const extra: Record<string, unknown> = {};
  if (job) Object.assign(extra, job);
  if (images.length) extra.images = images;
  if (documents.length) extra.documents = documents;
  if (files.length) extra.files = files;
  // Item 1121 wave 2 (c): a council turn, as `sendAgent` sends one.
  if (council) extra.council = council;
  return invoke("send_codex", { text, stopKey, ...extra });
}

/**
 * Item 1121: send-now mid-reply on a ChatGPT chat — his message joins the running Codex turn
 * (`turn/steer`). Rejects with "no reply is running" when the turn has ended (the caller then sends it
 * as a normal message); any other rejection leaves it queued.
 */
/** `id`: the queued row's id, which comes back on the turn's `message_delivered` event (Rust makes one when absent). */
export function steerCodex(text: string, images: ImageInput[] = [], documents: DocumentInput[] = [], files: FileInput[] = [], id?: string): Promise<void> {
  const extra: Record<string, unknown> = {};
  if (id) extra.id = id;
  if (images.length) extra.images = images;
  if (documents.length) extra.documents = documents;
  if (files.length) extra.files = files;
  return invoke("steer_codex", { text, ...extra });
}

// ---- the `gemini` engine (item 1125): a Google AI Pro plan through Google's Antigravity CLI (`agy acp`) ----

/** Item 1125: whether the Antigravity CLI is installed (path, version); never the account. Never rejects. */
export function geminiStatus(): Promise<import("./types").GeminiStatus> {
  return invoke("gemini_status");
}

/** Item 1326: `geminiStatus` plus whether it is signed in and can sign out — asked of `agy acp` with no prompt
 *  (no model tokens; ~1–2 s). Settings → Accounts only. Never rejects. */
export function geminiAccountStatus(): Promise<import("./types").GeminiStatus> {
  return invoke("gemini_account_status");
}

/** Item 1326: sign the Antigravity CLI out (ACP `logout`), after his confirm. Rejects with a sentence. */
export function geminiSignOut(): Promise<void> {
  return invoke("gemini_sign_out");
}

/** Item 1125: the Gemini models the last Antigravity session offered; empty before the first Gemini turn. */
export function geminiModels(): Promise<import("./types").GeminiModel[]> {
  return invoke("gemini_models");
}

/** Item 1125: connect the `gemini` engine; the same answer `connect` gives, `engine: "gemini"`. Rejects
 *  with a sentence when the CLI is not installed (with the install hint). */
export function connectGemini(args: CodexConnectArgs): Promise<ConnectResult> {
  return invoke("connect_gemini", { args });
}

/** Item 1177: where a scheduled job's ChatGPT or Gemini run goes (`send_codex` / `send_gemini`). */
export interface JobTarget {
  chat: string;
  project: string | null;
  job: true;
}

/** Item 1125: one turn on the `gemini` engine; streams the `turn-event`s `send` does. */
export function sendGemini(
  text: string,
  stopKey?: string,
  images: ImageInput[] = [],
  documents: DocumentInput[] = [],
  files: FileInput[] = [],
  // Item 1177: a scheduled job's run, in its own chat and project, off screen.
  job: JobTarget | null = null,
  // Item 1181: a council turn, as `sendCodex` sends one — Gemini seats, the chat chairs.
  council: import("./council").CouncilRequest | null = null,
): Promise<import("./types").GeminiTurn> {
  const extra: Record<string, unknown> = {};
  if (job) Object.assign(extra, job);
  if (images.length) extra.images = images;
  if (documents.length) extra.documents = documents;
  if (files.length) extra.files = files;
  if (council) extra.council = council;
  return invoke("send_gemini", { text, stopKey, ...extra });
}

/** Item 1125: send-now mid-reply on a Gemini chat (a second prompt into the running turn). Rejects with
 *  "no reply is running" when the turn has ended, as `steerCodex` does. */
export function steerGemini(text: string, images: ImageInput[] = [], documents: DocumentInput[] = [], files: FileInput[] = [], id?: string): Promise<void> {
  const extra: Record<string, unknown> = {};
  if (id) extra.id = id;
  if (images.length) extra.images = images;
  if (documents.length) extra.documents = documents;
  if (files.length) extra.files = files;
  return invoke("steer_gemini", { text, ...extra });
}

/** Item 1125: an aside was closed — a Gemini chat's aside session is let go; nothing on other engines. */
export function closeAside(aside: string): Promise<void> {
  return invoke("close_aside", { aside });
}

/** Item 1121 wave 2: ChatGPT's sign-in inside Nightloom — Codex's own login opens his browser; the
 *  `codex-login` event says where it stands. `false` when one is already waiting. */
export function codexSignIn(): Promise<boolean> {
  return invoke("codex_sign_in");
}

/** Cancel the ChatGPT sign-in that waits for the browser. */
export function codexSignInCancel(): Promise<void> {
  return invoke("codex_sign_in_cancel");
}

/** Whether a ChatGPT sign-in waits for the browser (a reopened pane's state). */
export function codexSignInWaiting(): Promise<boolean> {
  return invoke("codex_sign_in_waiting");
}

/** One window of the ChatGPT plan (item 1121 wave 2), labelled by its own length. */
export interface CodexPlanWindow {
  label: string;
  minutes: number | null;
  used_percent: number;
  resets_at: string | null;
  /** Item 1182: this window's pace from the engine's reading log (`engine_plan.rs`); absent before the first. */
  pace?: import("./types").WindowPace | null;
}

/** The ChatGPT plan's usage (`account/rateLimits/read`): shortest window first.
 *  Item 1182: the Gemini plan's (`agy usage --json`) has the same shape. */
export interface CodexPlan {
  windows: CodexPlanWindow[];
  plan: string | null;
  limit_reached: boolean;
  sampled_at_ms: number;
}

/** Read the ChatGPT plan's usage (a read; no turn, nothing spent). Rejects with a sentence when signed out. */
export function codexPlanUsage(): Promise<CodexPlan> {
  return invoke("codex_plan_usage");
}

/** Item 1182: read the Google AI Pro plan's quota (`agy usage --json`; no turn, nothing spent). Rejects with a sentence. */
export function geminiPlanUsage(): Promise<CodexPlan> {
  return invoke("gemini_plan_usage");
}
