/**
 * The phone page's pure half (nightshift backlog 091, Shape B): the token
 * from the QR's link, the API calls, the event stream's parser, the fold of
 * a live turn, the transcript's rows, and the queue for messages typed
 * while the Mac is unreachable. Nothing here touches the DOM, so all of it
 * is under `client.test.ts`; `Remote.svelte` is the screen over it.
 */
import { footerStopNote, isStandIn, signedOutWords } from "../lib/replyFooter";
import { resumeMessage } from "../lib/limit";
import { helperOf } from "../lib/helperCard";
import { gatewayDown, stalls } from "./stall";
import type { Source } from "../lib/listen";
import type { RefActItem, RefActReceipt, RefHeads } from "../lib/api";
import type { HomeReach } from "../lib/home";
/** An action as the listener takes it (`ref_action::Act`). */
/** Item 993g: where a phone's key stands on the Mac (`phone_keys.rs` `Standing`). */
export interface PhoneStanding {
  state: "allowed" | "waiting" | "none";
  /** The key's id: what a tap names. */
  id: string;
  /** Waiting: the six digits the Mac shows beside its Allow. */
  code?: string;
}

export type RefWireAct = { type: "rsvp" | "saveDraft" | "send"; [k: string]: unknown };
import type { HomeRoute, RoutePick, RoutesReply } from "../lib/homeRoutes";
import type { HomeSource, SourceId } from "../lib/homeSources";
import type { HomeTask } from "../lib/homeStage/host";
import type { Job, JobPatch, JobsReply, NewJob } from "./jobs";
import type { ApprovalRequest, DocumentInput, ImageInput, PlanPace, SessionEvent, StoppedAgent, TurnEvent } from "../lib/types";
import type { RuleEdit, RulesListing } from "./rules";
import type { SubagentLimits } from "../lib/catalog";
import type { WireView } from "../lib/types";
import type { CacheRatesWire } from "../lib/cachePrice";
import type { ContextReply, LayerChange } from "./ContextSheet.svelte";
import { isCouncilBlock } from "../lib/council";
import { isSecretRequest, type BwItem, type BwReady } from "../lib/secret";
import { isDriveRequest } from "../lib/drive";
import { parseSubagentBlock } from "../lib/subagent";
import { cleanPassage, shownText, splitAttachNote } from "../lib/keep";
import { isSendFile, parseSentFile, sentFileRoute, type SentFile } from "../lib/sentFiles";
import { googleSheetsOfCalls, sheetsVerb, type GoogleSheet } from "../lib/googleSheet";
import { aimOf } from "../lib/aim";
import { isPlaywright } from "../lib/playwright";
import { isStuck } from "../lib/stuck";
import { applyRetry, type RetrySegment } from "../lib/retryLine";
// Pure over the log (only a type import inside): the desktop's per-reply
// sizes, so the phone's line under a reply says the Mac's number.
import { fmtTokens, turnSizes, type TurnSize } from "../lib/tokens";
import { helperSum, helpersAfter, withHelpers } from "../lib/helperSpend";

export const TOKEN_KEY = "nightloom.remote.token";
export const QUEUE_KEY = "nightloom.remote.queue";
export const DRAFTS_KEY = "nightloom.remote.drafts";

// ---- the token ----------------------------------------------------------

/**
 * The token the QR carries: `#token=<hex>` on the page's URL. A fragment
 * never leaves the browser — not in the request, not in Safari's history
 * sync, not in a referer — which is why it rides there and not in a query.
 */
export function tokenFromHash(hash: string): string | null {
  const m = /(?:^#|[#&])token=([0-9a-fA-F]{16,128})(?:&|$)/.exec(hash);
  return m ? m[1].toLowerCase() : null;
}

// ---- the API ------------------------------------------------------------

/** What `/api/state` answers — `RemoteState` in the service crate. */
export interface RemoteState {
  project: string | null;
  active_chat: string | null;
  busy: boolean;
  connected: boolean;
  engine: string | null;
  pending: ApprovalRequest[];
  /** What this host serves beyond pass 1 (item 246 wave 1, design §4):
   *  the `Host` method names — `act`, `rail`, `running`, `usage`, … A
   *  listener from before wave 1 sends none, and the page greys out what
   *  is missing. */
  features?: string[];
  /** This host's voice (item 246 wave 3), or null when its programs are
   *  not set up — the page then offers keyboard dictation instead. */
  voice?: import("./voice/socket").VoiceInfo | null;
  /** Which kind of host this is (wave 3, item 246 wave 4B): the Mac's
   *  listener or the away server (`nightloom serve`). Absent: a Mac from
   *  before the field — the only host "older than the phone page" is true
   *  of (`missingSentence` in `hosts.ts`). */
  host?: "mac" | "serve";
  /** The desktop's chosen palette id (wave 3 B1, blocker 577): "A"–"D";
   *  absent or null on serve and on a Mac from before the field. */
  palette?: string | null;
  /** The desktop's look (item 1066): "filament" (Jarvis) or "classic", from
   *  Settings → Appearance → Layout on the Mac; the phone follows it. Absent
   *  on serve and on a Mac from before the field (the phone keeps the last one). */
  look?: string | null;
  /** A turn the plan's usage limit paused (wave 3 B1, item 164): the
   *  chat, when the window resets and which window. Absent or null when
   *  nothing is paused. */
  limit_pause?: LimitPauseWire | null;
  /** Item 1310: the Mac's 1-minute load, for the waiting line's "the Mac is busy (load N)". Absent on Away (no Mac
   *  to read) and from a Mac before the field. */
  load?: number | null;
}

/** `/api/state.limit_pause` (B1's `{ chat, resets_at, window, text,
 *  subagents, resume_at }`, times unix seconds). The reset is read in
 *  whichever form the host sends: unix seconds (the CLI's), unix ms (the
 *  window's `resetsAtMs`) or an ISO time. */
export interface LimitPauseWire {
  chat: string | null;
  resets_at: number | string | null;
  window?: string | null;
  /** The host's own sentence for the pause. */
  text?: string;
  /** Subagents the pause stopped. */
  subagents?: string[];
  /** Set while the host has a resume scheduled (reset + 30 s). */
  resume_at?: number | string | null;
  /** Item 1294c: when the limit stopped the turn (unix seconds) — the ring fills from it. Absent from an older host. */
  paused_at?: number | string | null;
  /** Item 1294c: every child that had not returned, with its agent id — so the card shows the exact message sent. */
  agents?: StoppedAgent[];
  /** Item 1363: a continue-later whose time a later reply moved — the time it said before (any form `resetMs` reads). */
  moved_from?: number | string | null;
  /** Item 1294: the exact message the host's Continue sends (its resume entry's text). Absent from an older host. */
  sends?: string;
}

/** `?chat=…&project=…` for the rules routes; neither when no chat is named. */
export function rulesQuery(chat: string | null, project: string | null): string {
  if (!chat) return "";
  const q = new URLSearchParams({ chat });
  if (project) q.set("project", project);
  return `?${q.toString()}`;
}

/** Whether the host serves `name` (design §4's `features`). */
/** The phone's note when the Mac queued its message behind a running reply (backlog 132). Item 1121 wave 2 (d):
 *  a ChatGPT reply cannot take it mid-reply from the phone, so it says when it goes, and names no Claude. */
export function queuedNote(engine: string | null | undefined): string {
  return engine === "codex"
    ? "The Mac is mid-reply — your message goes to ChatGPT when this reply ends"
    : engine === "gemini"
      ? "The Mac is mid-reply — your message goes to Gemini when this reply ends"
    : "The Mac is mid-turn — Claude takes your message as soon as it can";
}

/** Item 1159: the chat's own engine, read from its log (the newest `agent_session` names it), never the Mac's rail,
 *  which follows whichever chat the Mac shows. A chat with no log yet falls back to `fallback`. */
export function chatEngineOf(events: readonly { event: string; agent?: string }[], fallback: string | null | undefined): string | null {
  for (let i = events.length - 1; i >= 0; i--) {
    const e = events[i];
    if (e.event === "agent_session" && typeof e.agent === "string") return e.agent;
  }
  return events.length === 0 ? (fallback ?? null) : null;
}

export function hasFeature(state: RemoteState, name: string): boolean {
  return Array.isArray(state.features) && state.features.includes(name);
}

// ---- wave 1: the chat's actions, the rail, running tasks, usage -----------
// The wire shapes of design §4 (`remote/api.rs` in the service crate, serde
// `rename_all = "snake_case"`, `ChatAction` tagged by `op`).

export type EditMode = "save" | "send";

/** Backlog 364: the turn an action names, besides its index — the send time
 *  of his message that opened its exchange, and a reply's place among that
 *  exchange's replies (`lib/aim.ts`). Added from the phone's own list as the
 *  action goes (`aimAction`); the host aims by it or refuses. */
export interface ActionAim {
  at?: string;
  nth?: number;
}

export type ChatAction =
  | ({ op: "edit"; index: number; text: string; mode: EditMode; block: number | null } & ActionAim)
  | ({ op: "remove"; index: number } & ActionAim)
  | ({ op: "restore"; index: number } & ActionAim)
  | ({ op: "remove_block"; index: number; block: number } & ActionAim)
  | ({ op: "restore_block"; index: number; block: number } & ActionAim)
  | { op: "rewind"; to: number; at?: string }
  | { op: "unrewind"; of: number }
  | { op: "fork"; upto: number; at?: string }
  | { op: "continue" }
  | { op: "compact" }
  // Item 1063: Undo the live compaction; read (no `never`) or set "Never auto-compact this chat".
  | { op: "uncompact" }
  | { op: "auto_compact_never"; never?: boolean }
  // Item 1271: the busy-stretch card — read, or his answer (the Mac's `busy_swap_*`).
  | { op: "busy_swap"; answer?: "accept" | "dismiss" }
  | { op: "delete" }
  | { op: "undelete" }
  | { op: "kind"; kind: "build" | "chat" }
  | { op: "resume_limit" }
  | { op: "budget"; decision: string; text: string | null }
  | { op: "checkpoint"; index: number }
  // Item 1032: the X on a chat's question, and its Show (the Mac tells the model with the next message).
  | { op: "dismiss_ask"; question: string; options?: string[] }
  | { op: "reopen_ask" };

/** `ActReply`: the chat now showing (a fork's new id) and its log. */
export interface ActReply {
  chat: string;
  events: SessionEvent[];
  /** A sentence when the action did something other than change the log (`note` in `api.rs`); item 1063 reads "never"/"auto". */
  note?: string;
}

/** A council seat on the rail (`RailCouncil` in `api.rs`). */
export interface CouncilSeat {
  model: string;
  engine?: "subscription" | "api";
}

/** The rail's engine settings (`GET /api/rail`, `Rail` in the service
 *  crate's `remote/api.rs` — 1A's patch note of 2026-09-30). Every field
 *  optional on the way in: a host that lacks one leaves its control out. */
export interface Rail {
  engine?: string;
  provider?: string;
  model?: string;
  /** The models the picker offers (item 272, the host's `model-list.json`);
   *  absent from an older host, which leaves the built-in aliases. */
  models?: string[];
  effort?: string;
  fallback?: string;
  thinking?: string;
  limits?: SubagentLimits;
  approval?: boolean;
  ask?: boolean;
  plan?: boolean;
  subagents_auto?: boolean;
  fork_mode?: boolean;
  council?: { seats: CouncilSeat[]; mode: "answer" | "disproof" } | null;
  /** Read-only: the Mac's connection after the change. */
  connected?: boolean;
  connecting?: boolean;
  /** The change waits for the running turn and connects after it. */
  deferred?: boolean;
  error?: string | null;
}
/** `POST /api/rail`: merged into the Mac's rail, which then reconnects.
 *  `limits` is partial — only the named limits change. An empty patch is
 *  a 400. */
export type RailPatch = Partial<
  Pick<Rail, "engine" | "model" | "effort" | "fallback" | "thinking" | "ask" | "plan" | "subagents_auto" | "fork_mode" | "council">
> & { limits?: Partial<SubagentLimits> };

/** One row of `GET /api/running` (`RunningChat` in `api.rs`). */
export interface RunningChat {
  /** Null for a new chat not yet on disk. */
  chat: string | null;
  project?: string | null;
  title: string;
  /** When its turn started, unix milliseconds. */
  since: number | null;
  /** The chat on the Mac's screen. */
  on_screen?: boolean;
  /** Its unanswered approval prompts. */
  waiting?: number;
}
export interface Running {
  chats: RunningChat[];
  /** The host's own shapes, passed through; the Mac sends none of the
   *  last three yet. */
  subagents?: unknown;
  budget?: unknown;
  asides?: unknown[];
  dream?: unknown | null;
  capture?: unknown | null;
  /** Item 741 (763 H8): each running chat's context now, in tokens, by chat id. */
  contexts?: Record<string, number>;
}

/** The plan's windows (`PlanUsage` in the service crate): percent used. */
export interface PlanUsage {
  five_hour: number | null;
  seven_day: number | null;
  five_hour_resets_at: string | null;
  seven_day_resets_at: string | null;
  /** Read from an old sample: the line greys out. */
  stale?: boolean;
  source?: string;
}
/** `GET /api/usage`. */
export interface Usage {
  plan: PlanUsage;
  ledger?: unknown;
  /** Item 824: the plan's pace (`pace::read`), for the dials' projected
   *  mark; absent from an older host or one with no reading history. */
  pace?: PlanPace | null;
  /** Item 1182: the ChatGPT and Gemini plans' last readings the Mac took (each window with its pace); absent when
   *  none, or from an older host. */
  engines?: { codex?: import("../lib/api").CodexPlan; gemini?: import("../lib/api").CodexPlan } | null;
}

/** A council turn's request (the desktop's `CouncilRequest`, council.ts). */
export interface CouncilSend {
  seats: CouncilSeat[];
  mode: "answer" | "disproof";
  /** Empty: the backend reads the last council turn's areas itself. */
  areas?: string[];
}

/** What a send carries besides its text (design §4 `SendRequest`). */
export interface SendExtras {
  project?: string | null;
  images?: ImageInput[];
  /** Item 277: a PDF, a text file as `text/plain`, or an office file as
   *  it was — the server puts its text in its place. */
  documents?: DocumentInput[];
  spoken?: boolean;
  /** Wave 2C: the message goes to a council of seats, not one model. */
  council?: CouncilSend | null;
  /** Wave 4 C1: the same on every try of one message, so a try after a
   *  lost reply is answered, not run again ([`nonceFor`]). */
  nonce?: string;
  /** Item 1014: give up after this long and throw `Unreachable` (the page holds it; `nonce` keeps a try that did
   *  land from running twice). Unset: wait as long as the browser does — about a minute to a dead address. */
  deadlineMs?: number;
}

/** Item 1014 (740 audit): a text send's deadline. The first Hold while the page still read "connecting" waited
 *  ~1 min on a dead address with the message shown nowhere; now it is held after this. */
export const SEND_DEADLINE_MS = 10_000;

/** A signal that aborts after `ms` (Safari before 16 has no `AbortSignal.timeout`). */
export function deadlineSignal(ms: number): AbortSignal {
  if (typeof AbortSignal.timeout === "function") return AbortSignal.timeout(ms);
  const c = new AbortController();
  setTimeout(() => c.abort(), ms);
  return c.signal;
}

/** `POST /api/feedback`'s answer (item 805). */
export interface FeedbackSent {
  filed: { project: string; item: string; file: string } | null;
  pending_why: string | null;
  saved: string | null;
  also_filed: { project: string; item: string; file: string }[];
}

/** A fresh nonce: 32 hex digits. `crypto.getRandomValues`, not
 *  `randomUUID` — the page is plain HTTP over the tailnet, where
 *  `randomUUID` (secure contexts only) is absent. */
export function newNonce(): string {
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

/** One message's tries (wave 4 C1): `key` names the message (its chat or
 *  project and its text), `nonce` rides on every try of it. */
export interface Try {
  key: string;
  nonce: string;
}

/** The try for `key`: the last one again when it was this message (a try
 *  after a failure that may have been a lost reply), else a fresh one. */
export function nonceFor(last: Try | null, key: string): Try {
  return last && last.key === key ? last : { key, nonce: newNonce() };
}

/** The body of a send: absent fields are left out, so a pass-1 listener
 *  that knows only `text` reads it as before. */
export function sendBody(text: string, extras: SendExtras = {}): Record<string, unknown> {
  const body: Record<string, unknown> = { text };
  if (extras.project) body.project = extras.project;
  if (extras.images && extras.images.length > 0) body.images = extras.images;
  if (extras.documents && extras.documents.length > 0) body.documents = extras.documents;
  if (extras.spoken) body.spoken = true;
  if (extras.council) body.council = { seats: extras.council.seats, mode: extras.council.mode, areas: extras.council.areas ?? [] };
  if (extras.nonce) body.nonce = extras.nonce;
  return body;
}

// ---- wave 2C: notes, search, projects, asides, council ----------------------------

/** The note scopes the Mac's editor reaches (`NOTE_SCOPES` in `api.rs`). */
export type NoteScope = "project" | "knowledge" | "instructions" | "memory" | "models" | "chat";

/** The fixed-file scopes: one file each, read and written, never listed or
 *  deleted (the desktop's `NoteScope::fixed_name`). */
export const FIXED_NOTES: Partial<Record<NoteScope, string>> = {
  instructions: "AGENTS.md",
  memory: "AGENTS.md",
  chat: "CHAT.md",
};

/** One row of `GET /api/notes?scope=` (`project::Note`). */
export interface NoteRow {
  /** The path under the scope, `/`-separated. */
  name: string;
  bytes: number;
  modified: string;
  /** First heading or line; null for a file that is not text. */
  summary: string | null;
}

/** A note's address in the route: each path segment escaped, the `/`
 *  between them kept (the listener's `{*name}`). */
export function notePath(scope: NoteScope, name: string, project?: string | null): string {
  const q = project ? `?project=${encodeURIComponent(project)}` : "";
  return `/notes/${encodeURIComponent(scope)}/${name.split("/").map(encodeURIComponent).join("/")}${q}`;
}

/** Why a new note's name will not do, or null. The listener refuses an
 *  empty or `..` segment; a name without an extension gets `.md`. */
export function noteNameProblem(name: string): string | null {
  const n = name.trim();
  if (!n) return "A note needs a name.";
  if (n.split("/").some((s) => !s.trim() || s === "..")) return "A name cannot have an empty or “..” part.";
  return null;
}

export function noteFileName(name: string): string {
  const n = name.trim().replace(/\s*\/\s*/g, "/");
  return /\.[a-z0-9]+$/i.test(n) ? n : `${n}.md`;
}

/** The last part of a note's path, without `.md`, for a row's title. */
export function noteTitle(name: string): string {
  const leaf = name.split("/").pop() ?? name;
  return leaf.replace(/\.md$/i, "");
}

/** `GET /api/search`'s answer (`store::search::SearchResult`). */
export interface SearchHit {
  index: number;
  who: string;
  at: string;
  before: string;
  matched: string;
  after: string;
  matches: number;
}
export interface SearchChatGroup {
  id: string;
  /** `SessionSummary`, flattened: his name for it, else his first line. */
  title?: string | null;
  first_user?: string | null;
  project?: { id: string; name: string } | null;
  hits: number;
  rows: SearchHit[];
  /** The chat's last change (the flattened summary's), newest first when parts are joined (item 1353). */
  modified?: string;
}
export interface SearchNoteGroup {
  scope: string;
  name: string;
  modified: string;
  hits: number;
  rows: { line: number; before: string; matched: string; after: string; matches: number }[];
}
export interface SearchResult {
  matches: number;
  messages: number;
  chats: number;
  shown: number;
  elapsed_ms: number;
  groups: SearchChatGroup[];
  notes: SearchNoteGroup[];
  /** Item 1353: asked in parts (`from`), where the next part starts; absent on the last (or a whole search). */
  next?: number | null;
}
export type SearchScope = "this" | "all" | "notes";

/** A group's name as the drawer shows it: the chat's label, else its id. */
export function searchGroupLabel(g: SearchChatGroup): string {
  // Item 515: a first message that is only files is named by them.
  for (const t of [g.title, g.first_user ? shownText(g.first_user) : g.first_user]) if (typeof t === "string" && t.trim()) return t.trim().replace(/\s+/g, " ");
  return "Untitled chat";
}

/** The count line under the search box: "14 matches in 4 chats · 2 notes". */
export function searchSummary(r: SearchResult | null): string {
  if (!r) return "";
  if (r.matches === 0) return "No matches.";
  const parts = [`${r.matches} match${r.matches === 1 ? "" : "es"}`];
  if (r.groups.length > 0) parts.push(`in ${r.groups.length} chat${r.groups.length === 1 ? "" : "s"}`);
  if (r.notes.length > 0) parts.push(`${r.notes.length} note${r.notes.length === 1 ? "" : "s"}`);
  return parts.join(" · ").replace(" · in ", " in ");
}

// ---- asides -------------------------------------------------------------------
// The Mac's shapes, from 2A's patch note (`246w2-patch-p2a-to-p2c.md`, current version ~4:25 AM:
// 2C's first proposal with 2A's differences). The first version's `op` / threads shapes are
// still read, so either host build works.

/** One aside exchange as the page holds it: the question, the answer so
 *  far, and whether it has ended (well, stopped, or failed). */
export interface Aside {
  chat: string;
  /** The exchange's number (the 202's), which its `aside-event`s carry. */
  seq: number;
  /** The Mac's card it is on (for Stop). */
  thread: number | null;
  question: string;
  answer: string;
  state: "asking" | "done" | "failed";
  error?: string;
  /** Item 1201: the answer's calls, in order, each with where in `answer`
   *  it came (`textAt`) — drawn by the main chat's tool box. */
  tools?: ToolRow[];
  /** Item 1228: asked on the Mac, not from this page (no "it answered" note here). */
  mac?: boolean;
  /** Item 1265: said under the answer when its thread lost its place (re-made where it branched). */
  notice?: string | null;
  /** Item 1265: a new aside opened while a main turn ran — it branched at the last finished reply. */
  midTurn?: boolean;
  /** Item 1273: his messages that joined the running answer, each where the model read it. */
  joined?: JoinedRow[];
  /** Item 1296: Claude Code on the Mac refused it because it is signed out — one notice, not the sentence twice. */
  signedOut?: boolean;
  /** Item 1297c: the answer's figures as the host kept them at its end — the reply line under it (model · tokens ·
   *  $ · helpers, as under a chat's reply) and the thread's context dial. Absent from a host before 1297c. */
  figures?: AsideFigures;
  /** Item 1297a (the 1297c report's #20): the model compacted the thread's context while answering — its summary. */
  compacted?: string;
  /** Item 1297c: the usage limit stopped this answer — the chat's limit card, with Continue (the Mac's item 1290). */
  limit?: LimitPauseWire;
  /** Item 1297c: Continue was pressed here before the reset and the Mac holds it for then (ms epoch). */
  limitSet?: number | null;
  /** Item 1320: its stream ended before its result, and why — "cut off · <why>" under it, as the Mac's aside says. */
  cutOff?: string;
}

/** Item 1297c: an aside answer's figures, as the host's end event carries them (all optional). */
export interface AsideFigures {
  model?: string | null;
  usage?: { input_tokens: number; output_tokens: number; cache_read_tokens?: number } | null;
  /** What this answer itself cost at API prices (the Mac's `added`, item 675) — never the fork's whole-chat figure. */
  added?: number | null;
  /** The newest round's prompt plus output: the thread's context, what the next question carries. */
  context?: number | null;
  /** Blocker 2694: the helpers this answer called. */
  helpers?: import("../lib/helperSpend").HelperRun[] | null;
}

/** Item 1297c: the figures an end event or a row carries, or none. */
export function asideFiguresOf(v: Record<string, unknown>): AsideFigures | undefined {
  const out: AsideFigures = {};
  if (typeof v.model === "string" && v.model) out.model = v.model;
  const u = v.usage as Record<string, unknown> | null | undefined;
  if (u && typeof u === "object" && typeof u.input_tokens === "number" && typeof u.output_tokens === "number")
    out.usage = {
      input_tokens: u.input_tokens,
      output_tokens: u.output_tokens,
      ...(typeof u.cache_read_tokens === "number" ? { cache_read_tokens: u.cache_read_tokens } : {}),
    };
  if (typeof v.added === "number" && Number.isFinite(v.added)) out.added = v.added;
  if (typeof v.context === "number" && Number.isFinite(v.context) && v.context > 0) out.context = v.context;
  if (Array.isArray(v.helpers) && v.helpers.length > 0) out.helpers = v.helpers as AsideFigures["helpers"];
  return Object.keys(out).length > 0 ? out : undefined;
}

/** Item 1297c: an end event's limit pause (the `/api/state` `limit_pause` shape), or none. */
export function asideLimitOf(v: unknown): LimitPauseWire | undefined {
  if (!v || typeof v !== "object") return undefined;
  const l = v as Record<string, unknown>;
  const at = l.resets_at;
  if (at !== null && at !== undefined && typeof at !== "number" && typeof at !== "string") return undefined;
  return {
    chat: typeof l.chat === "string" ? l.chat : null,
    resets_at: (at as number | string | null | undefined) ?? null,
    window: typeof l.window === "string" ? l.window : null,
    ...(typeof l.text === "string" ? { text: l.text } : {}),
    ...(typeof l.resume_at === "number" || typeof l.resume_at === "string" ? { resume_at: l.resume_at } : {}),
    // Item 1294c: the pause's own time, the subagents it stopped and their agent ids (the Mac card's fold).
    ...(typeof l.paused_at === "number" || typeof l.paused_at === "string" ? { paused_at: l.paused_at } : {}),
    ...(Array.isArray(l.subagents) ? { subagents: l.subagents.filter((x): x is string => typeof x === "string") } : {}),
    ...(Array.isArray(l.agents) ? { agents: stoppedAgentsOf(l.agents) } : {}),
  };
}

/** Item 1294c: the wire's stopped children, each field a string (a malformed entry dropped). */
export function stoppedAgentsOf(v: unknown[]): StoppedAgent[] {
  const str = (x: unknown) => (typeof x === "string" ? x : "");
  return v
    .filter((a): a is Record<string, unknown> => !!a && typeof a === "object" && typeof (a as Record<string, unknown>).tool_use_id === "string")
    .map((a) => ({ tool_use_id: str(a.tool_use_id), agent_id: str(a.agent_id), description: str(a.description), status: str(a.status) }));
}

/** Item 1273: a message he sent into a pinned aside's running answer — its words, and where it was read: after
 *  `textAt` characters of the answer and its first `tools` calls. */
export interface JoinedRow {
  text: string;
  textAt: number;
  tools: number;
}

/** `POST /api/chats/{id}/aside`'s 202. */
export interface AsideStarted {
  chat: string;
  thread: number | null;
  seq: number | null;
}

/** An `aside-event` from the stream: a piece of an answer (sent for every
 *  aside on the Mac, his own included), or the end of one asked from a
 *  phone. The desktop's bare `aside-delta` (`{seq, text}`) reads as a
 *  delta. Null for a payload the page cannot read. */
export type AsideEvent =
  | { kind: "delta"; seq: number; text: string }
  /** Item 1201: a call, its result or a subagent's call, as the chat's turn events. */
  | { kind: "turn"; seq: number; event: TurnEvent }
  | { kind: "done"; seq: number; answer: string | null; error: string | null; cancelled: boolean; segs?: unknown; notice?: string | null; midTurn?: boolean; figures?: AsideFigures; limit?: LimitPauseWire; cutOff?: string };
// (An `error` event — `{kind: "error", seq, error, answer, cancelled}` — is
// read as a `done` with its `error` set.)

/**
 * Item 786: the desktop's word on a chat's cache expiry (`tellPhoneCache`
 * in `remoteHandlers.ts`), on the `aside-event` stream: `{kind: "cache",
 * chat, warm_until}`, `warm_until` ms epoch or null. Null for anything else.
 */
/** Item 1217: an aside's card as the Mac tells it on the `aside-event`
 *  stream (`{kind: "ask", seq, call}`): the card to show in the phone's aside,
 *  or `call: null` once it is answered or gone. `null` for any other event. */
export function parseAsideAsk(data: string): { seq: number; card: ApprovalRequest | null } | null {
  let v: Record<string, unknown>;
  try {
    const o: unknown = JSON.parse(data);
    if (!o || typeof o !== "object") return null;
    v = o as Record<string, unknown>;
  } catch {
    return null;
  }
  if (v.kind !== "ask" || typeof v.seq !== "number") return null;
  const c = v.call as { id?: unknown; name?: unknown; input?: unknown } | null | undefined;
  if (!c) return { seq: v.seq, card: null };
  if (typeof c.id !== "string" || typeof c.name !== "string") return null;
  // Item 1228: the model's reason rides along (a Playwright card shows it).
  const reason = typeof v.reason === "string" && v.reason ? { reason: v.reason } : {};
  return { seq: v.seq, card: { id: c.id, name: c.name, input: c.input ?? {}, effect: "mutating", aside: v.seq, ...reason } as ApprovalRequest };
}

/**
 * Item 1228: what a phone card offers besides its answer, by where it sits.
 * In the main chat, everything. In an aside it mirrors the Mac's aside card
 * (`ApprovalPrompt.svelte`, `resolveAsideApproval`): no note (it would become
 * the main chat's next message), no Always (an aside allows once), no Later
 * (it would reach the aside as a Deny), no Rules, and no plan "After
 * approval" pick (the aside's answer carries no `then`).
 * Item 1216d review: a write helper's card (`helperOf`) offers no Always —
 * the Mac takes it as this one call.
 */
export function phoneCardExtras(
  req: Pick<ApprovalRequest, "aside"> & Partial<Pick<ApprovalRequest, "id" | "input">>,
): { note: boolean; always: boolean; later: boolean; rules: boolean; planThen: boolean } {
  const chat = req.aside === undefined;
  return { note: chat, always: chat && helperOf(req) === null, later: chat, rules: chat, planThen: chat };
}

/**
 * Item 1228: an aside exchange the Mac started (`asidePhone.ts`) —
 * `{kind: "start", chat, thread, seq, question}` on the `aside-event`
 * stream — as the phone's live aside, asked on the Mac. Null for anything else.
 */
export function parseAsideStart(data: string): Aside | null {
  let v: Record<string, unknown>;
  try {
    const o: unknown = JSON.parse(data);
    if (!o || typeof o !== "object") return null;
    v = o as Record<string, unknown>;
  } catch {
    return null;
  }
  if (v.kind !== "start" || typeof v.seq !== "number" || typeof v.chat !== "string" || !v.chat) return null;
  return {
    chat: v.chat,
    seq: v.seq,
    thread: typeof v.thread === "number" ? v.thread : null,
    question: typeof v.question === "string" ? v.question : "",
    answer: "",
    state: "asking",
    mac: true,
    // Item 1297a: the model the Mac's aside asks with — the live head's, until the end's figures name the answer's.
    ...(typeof v.model === "string" && v.model ? { figures: { model: v.model } } : {}),
  };
}

/**
 * Item 1228: what a start does to the chat's live aside: it takes the slot
 * unless the slot's own aside still answers (a second at once is left to
 * Earlier asides when it ends) or is this very exchange (the phone asked it;
 * its 202 got there first). Returns the slot's aside after.
 */
export function takeAsideStart(cur: Aside | undefined, start: Aside): Aside {
  if (!cur) return start;
  // Item 1297a: the phone's own aside (its 202 got there first) still takes the start's model for its live head.
  if (cur.seq === start.seq) return start.figures && !cur.figures ? { ...cur, figures: start.figures } : cur;
  if (cur.state === "asking") return cur;
  return start;
}

/**
 * Item 1228: an exchange still answering in the chat's list (one asked on
 * the Mac before this page was told) as the live aside, when the page has
 * none answering. Null when nothing answers.
 */
export function askingFromList(chat: string, list: (AsideThread | AsideRow)[]): Aside | null {
  if (!Array.isArray(list)) return null;
  let found: Aside | null = null;
  for (const x of list) {
    const turns: { seq?: number | null; question: string; answer: string; asking?: boolean }[] =
      "turns" in x && Array.isArray(x.turns) ? x.turns : [x as AsideRow];
    const thread = "turns" in x ? (x as AsideThread).id : ((x as AsideRow).thread ?? null);
    for (const t of turns) {
      if (!t.asking || typeof t.seq !== "number") continue;
      if (!found || t.seq > found.seq) found = { chat, seq: t.seq, thread, question: t.question, answer: t.answer ?? "", state: "asking", mac: true };
    }
  }
  return found;
}

export function parseCacheEvent(data: string): { chat: string; warmUntil: number | null } | null {
  try {
    const v: unknown = JSON.parse(data);
    if (!v || typeof v !== "object") return null;
    const o = v as Record<string, unknown>;
    if (o.kind !== "cache" || typeof o.chat !== "string") return null;
    const w = o.warm_until;
    return { chat: o.chat, warmUntil: typeof w === "number" && Number.isFinite(w) ? w : null };
  } catch {
    return null;
  }
}

export function parseAsideEvent(data: string): AsideEvent | null {
  let v: Record<string, unknown>;
  try {
    const o: unknown = JSON.parse(data);
    if (!o || typeof o !== "object") return null;
    v = o as Record<string, unknown>;
  } catch {
    return null;
  }
  if (typeof v.seq !== "number") return null;
  const seq = v.seq;
  const kind = typeof v.kind === "string" ? v.kind : "delta";
  if (kind === "delta" && typeof v.text === "string") return { kind, seq, text: v.text };
  if (kind === "turn" && v.event && typeof v.event === "object" && typeof (v.event as { type?: unknown }).type === "string")
    return { kind, seq, event: v.event as TurnEvent };
  if (kind === "done" || kind === "error")
    return {
      kind: "done",
      seq,
      answer: typeof v.answer === "string" ? v.answer : null,
      error: typeof v.error === "string" && v.error.trim() ? v.error : kind === "error" ? "The aside failed." : null,
      cancelled: v.cancelled === true,
      ...(Array.isArray(v.segs) ? { segs: v.segs } : {}),
      // Item 1265: the pinned aside's tip lines.
      ...(typeof v.notice === "string" && v.notice.trim() ? { notice: v.notice } : {}),
      ...(v.mid_turn === true ? { midTurn: true } : {}),
      // Item 1297c: the answer's figures and, when the usage limit stopped it, its pause.
      ...(() => {
        const f = asideFiguresOf(v);
        return f ? { figures: f } : {};
      })(),
      ...(() => {
        const l = v.cancelled !== true ? asideLimitOf(v.limit) : undefined;
        return l ? { limit: l } : {};
      })(),
      // Item 1320: cut off before its result, and why.
      ...(v.cancelled !== true && typeof v.cut_off === "string" && v.cut_off.trim() ? { cutOff: v.cut_off } : {}),
    };
  return null;
}

/** Fold one event into the exchange with its `seq`; any other leaves it
 *  as it was. The end's whole `answer` replaces the deltas (a lost delta
 *  is healed); a stop keeps what had arrived. */
export function foldAside(a: Aside, ev: AsideEvent): Aside {
  if (ev.seq !== a.seq) return a;
  if (ev.kind === "delta") return a.state === "asking" ? { ...a, answer: a.answer + ev.text } : a;
  if (ev.kind === "turn") {
    // Item 1201: the chat's own fold, over the answer so far — each call keeps where it came.
    if (a.state !== "asking") return a;
    // Item 1273: his message joined the answer — drawn where the model read it, as the Mac draws it.
    const e = ev.event as { type: string; text?: unknown };
    if (e.type === "message_delivered") {
      if (typeof e.text !== "string" || !e.text.trim()) return a;
      return { ...a, joined: [...(a.joined ?? []), { text: e.text, textAt: a.answer.length, tools: a.tools?.length ?? 0 }] };
    }
    // Item 1297a: the model's own compaction inside the answer — said under it, with the summary.
    if (e.type === "compacted") {
      const summary = (ev.event as { summary?: unknown }).summary;
      return { ...a, compacted: typeof summary === "string" ? summary : "" };
    }
    const live = foldTurnEvent({ text: a.answer, tools: a.tools ?? [], compacted: false }, ev.event);
    return { ...a, tools: live.tools };
  }
  const answer = ev.answer && ev.answer.trim() ? ev.answer : a.answer;
  // The calls as kept: when none came live (a host that sends only its end), or the end's whole text replaced the deltas.
  const kept = segsTools(ev.segs, answer);
  const tools = (a.tools?.length ?? 0) > 0 && answer === a.answer ? a.tools : kept.length > 0 ? kept : a.tools;
  // Item 1273: the joined messages as they came live, else as kept with the exchange.
  const keptJoined = segsJoined(ev.segs, answer);
  const joined = (a.joined?.length ?? 0) > 0 && answer === a.answer ? a.joined : keptJoined.length > 0 ? keptJoined : a.joined;
  const t = {
    ...(tools && tools.length > 0 ? { tools } : {}),
    ...(joined && joined.length > 0 ? { joined } : {}),
    ...(ev.notice ? { notice: ev.notice } : {}),
    ...(ev.midTurn ? { midTurn: true } : {}),
    // Item 1297c: the end's figures; a limit pause only on the end that names it (a later end of the same exchange
    // without one — the Mac tells some twice — keeps it).
    ...(ev.figures ? { figures: { ...a.figures, ...ev.figures } } : {}),
    ...(ev.limit ? { limit: ev.limit } : {}),
    ...(ev.cutOff ? { cutOff: ev.cutOff } : {}),
  };
  if (ev.cancelled) return { ...a, ...t, answer, state: "failed", error: "Stopped — what had arrived is kept." };
  // Item 1296: signed out — the CLI's sentence once, in the notice; not as the answer too.
  if (ev.error && (signedOutWords(ev.error) || signedOutWords(answer)) && !(a.tools?.length ?? 0)) {
    const why = signedOutWords(ev.error) ? ev.error : answer.trim();
    return { ...a, ...t, answer: "", state: "failed", error: why, signedOut: true };
  }
  if (ev.error) return { ...a, ...t, answer, state: "failed", error: ev.error };
  return { ...a, ...t, answer, state: "done" };
}

/**
 * Item 1273: the messages that joined an answer, from its kept segments (`{k:"jn",text}`), each placed by the text
 * runs and calls before it — at the answer's start when the runs do not add up to it (as `segsTools` places calls).
 */
export function segsJoined(segs: unknown, answer: string): JoinedRow[] {
  if (!Array.isArray(segs)) return [];
  const runs = segs.filter((x) => x && typeof x === "object" && (x as { k?: unknown }).k === "tx").map((x) => Number((x as { n?: unknown }).n));
  const whole = runs.length > 0 && runs.every((n) => Number.isInteger(n) && n >= 0) && runs.reduce((p, n) => p + n, 0) === answer.length;
  const out: JoinedRow[] = [];
  let at = 0;
  let tools = 0;
  for (const raw of segs) {
    if (!raw || typeof raw !== "object") continue;
    const x = raw as Record<string, unknown>;
    if (x.k === "tx" && whole) at += Number(x.n);
    else if (x.k === "tl") tools += 1;
    else if (x.k === "jn" && typeof x.text === "string" && x.text.trim()) out.push({ text: x.text, textAt: whole ? at : 0, tools });
  }
  return out;
}

/**
 * Item 1273: an aside's answer in the order it happened — its words, its calls (`liveSegments`) and his messages that
 * joined it, each where the model read it (after its text so far and its calls so far).
 */
export function asideSegments(
  answer: string,
  tools: ToolRow[] | undefined,
  joined: JoinedRow[] | undefined,
): ({ kind: "text"; text: string } | { kind: "tools"; tools: ToolRow[] } | { kind: "joined"; text: string })[] {
  const base = liveSegments({ text: answer, tools: tools ?? [], compacted: false });
  if (!joined || joined.length === 0) return base;
  const q = [...joined];
  const out: ({ kind: "text"; text: string } | { kind: "tools"; tools: ToolRow[] } | { kind: "joined"; text: string })[] = [];
  let at = 0;
  let n = 0;
  const due = (pos: number) => q.length > 0 && q[0]!.tools <= n && q[0]!.textAt <= pos;
  const flush = () => {
    while (due(at)) out.push({ kind: "joined", text: q.shift()!.text });
  };
  flush();
  for (const s of base) {
    if (s.kind === "text") {
      // Where this run sits in the answer (`liveSegments` skips blank runs, so it is searched from `at`).
      const from = Math.max(at, answer.indexOf(s.text, at));
      const end = from + s.text.length;
      let start = from;
      while (q.length > 0 && q[0]!.tools <= n && q[0]!.textAt < end) {
        const cut = Math.max(q[0]!.textAt, start);
        const words = answer.slice(start, cut);
        if (words.trim()) out.push({ kind: "text", text: words });
        start = cut;
        out.push({ kind: "joined", text: q.shift()!.text });
      }
      const rest = answer.slice(start, end);
      if (rest.trim()) out.push({ kind: "text", text: rest });
      at = end;
      flush();
    } else {
      for (const t of s.tools) {
        at = Math.max(at, Math.min(t.textAt ?? at, answer.length));
        flush();
        const last = out[out.length - 1];
        if (last?.kind === "tools") last.tools.push(t);
        else out.push({ kind: "tools", tools: [t] });
        n += 1;
      }
      flush();
    }
  }
  for (const j of q) out.push({ kind: "joined", text: j.text });
  return out;
}

/**
 * Item 1201: an aside's calls from its kept segments (the window's stored
 * shape, `asides.ts` `StoredSeg`: `th` / `rd` / `tx` with its length / `tl`
 * with its result) as the chat's tool rows, each placed in `answer` by the
 * text runs before it — or all before the words when the runs do not add
 * up to the answer (the window's own reading, `loadSegs`). Thinking is not
 * drawn on the phone (the main chat draws none either).
 */
export function segsTools(segs: unknown, answer: string): ToolRow[] {
  if (!Array.isArray(segs)) return [];
  const runs = segs.filter((x) => x && typeof x === "object" && (x as { k?: unknown }).k === "tx").map((x) => Number((x as { n?: unknown }).n));
  const whole = runs.length > 0 && runs.every((n) => Number.isInteger(n) && n >= 0) && runs.reduce((p, n) => p + n, 0) === answer.length;
  const out: ToolRow[] = [];
  let at = 0;
  for (const raw of segs) {
    if (!raw || typeof raw !== "object") continue;
    const x = raw as Record<string, unknown>;
    if (x.k === "tx" && whole) at += Number(x.n);
    else if (x.k === "tl" && typeof x.id === "string" && typeof x.name === "string") {
      const r = x.result && typeof x.result === "object" ? (x.result as Record<string, unknown>) : null;
      const content = r && typeof r.content === "string" ? r.content : null;
      const isError = r?.is_error === true;
      const sent = content === null ? undefined : sentFrom(x.name, content, isError);
      out.push({
        id: x.id,
        name: x.name,
        summary: toolSummary(x.name, x.input),
        ok: content === null ? null : !isError,
        children: [],
        textAt: whole ? at : 0,
        ...(sent ? { sent } : {}),
        ...editInput(x.name, x.input),
        ...(content === null ? {} : gsOut(x.name, content, isError)),
      });
    }
  }
  return out;
}

/** One thread of `GET /api/chats/{id}/asides` (oldest first; open threads,
 *  then closed ones). */
export interface AsideThread {
  id: number | null;
  key?: string | null;
  open: boolean;
  name?: string | null;
  quote?: string | null;
  turns: { seq: number | null; question: string; answer: string; error?: string | null; cancelled?: boolean; asking?: boolean; segs?: unknown; figures?: AsideFigures; cutOff?: string }[];
}

/** Item 1320: a row's cut-off why (`cut_off`), none on a stopped or failed one. */
export function rowCut(r: Pick<AsideRow, "cut_off" | "cancelled" | "error">): string | undefined {
  return !r.cancelled && !r.error && typeof r.cut_off === "string" && r.cut_off.trim() ? r.cut_off : undefined;
}

/** Item 1292: one pending change (the Mac window's `PendingRow`). */
export interface PendingChangeRow {
  kind: "own" | "shared";
  recipient: string;
  id: string;
  from: string;
  path: string;
  /** Item 1339 (a Mac window from 1339 on; Away's own rows lack them): the source named now, its id, when. */
  label?: string;
  source?: string;
  at?: number;
}

export interface PendingChanges {
  rows: PendingChangeRow[];
  sharing: boolean;
}

/** An earlier exchange, for the sheet's list. */
export interface PastAside {
  seq: number | null;
  question: string;
  answer: string;
  thread: string;
  /** Item 1201: its calls, from the row's kept segments. */
  tools?: ToolRow[];
  /** Item 1273: his messages that joined its answer, from the row's kept segments. */
  joined?: JoinedRow[];
  /** Item 1297c: its figures, for the reply line under it (rows from a host before 1297c carry none). */
  figures?: AsideFigures;
  /** Item 1320: cut off before its result, and why. */
  cutOff?: string;
}

/** One row of the flat list 2A serves (current version): Past threads
 *  first (oldest closed first), then the open cards' exchanges. */
export interface AsideRow {
  seq?: number | null;
  question: string;
  answer: string;
  at?: string | null;
  thread?: number | null;
  key?: string | null;
  open?: boolean;
  name?: string | null;
  error?: string | null;
  cancelled?: boolean;
  asking?: boolean;
  /** Item 1201: the answer's thinking and calls (the stored shape). */
  segs?: unknown;
  /** Item 1265 (the away server): a row of the thread the next question continues, the main-chat replies it
   *  could add, and their rough size in tokens (`asideUpdates.ts`). */
  next?: boolean;
  updates?: number;
  updates_tokens?: number;
  /** Item 1297c: the answer's figures (`AsideFigures`), on a Mac from 1297c. */
  model?: string | null;
  usage?: AsideFigures["usage"];
  added?: number | null;
  context?: number | null;
  helpers?: AsideFigures["helpers"];
  /** Full review should-fix 2: the open thread's last exchange the usage limit stopped (the end event's shape). */
  limit?: unknown;
  /** Item 1320: cut off before its result, and why (a host before 1320 sends none). */
  cut_off?: string | null;
}

/**
 * Full review should-fix 2: the newest exchange in the list, when the usage limit stopped it and nothing asks now — the
 * sheet's card again after a reload, with its limit card and Continue (a host before the rows carried `limit`: null).
 */
export function limitedFromList(chat: string, list: (AsideThread | AsideRow)[]): Aside | null {
  if (!Array.isArray(list)) return null;
  let newest: AsideRow | null = null;
  for (const x of list) {
    if ("turns" in x && Array.isArray(x.turns)) continue;
    const r = x as AsideRow;
    if (typeof r.seq !== "number") continue;
    if (r.asking) return null;
    if (!newest || r.seq > (newest.seq as number)) newest = r;
  }
  const limit = newest ? asideLimitOf(newest.limit) : undefined;
  if (!newest || !limit || newest.cancelled || newest.open === false) return null;
  const answer = newest.answer ?? "";
  const tools = answer ? segsTools(newest.segs, answer) : [];
  const figures = asideFiguresOf(newest as unknown as Record<string, unknown>);
  return {
    chat,
    seq: newest.seq as number,
    thread: newest.thread ?? null,
    question: newest.question,
    answer,
    state: newest.error ? "failed" : "done",
    ...(newest.error ? { error: newest.error } : {}),
    mac: true,
    ...(tools.length > 0 ? { tools } : {}),
    ...(figures ? { figures } : {}),
    ...(rowCut(newest) ? { cutOff: rowCut(newest)! } : {}),
    limit,
  };
}

/** The exchanges, newest first, without `skip` (the one on the sheet's
 *  card) and without any still asking. Reads 2A's flat rows or its first
 *  version's threads. */
export function pastAsides(list: (AsideThread | AsideRow)[], skip: number | null = null): PastAside[] {
  if (!Array.isArray(list)) return [];
  const threads: AsideThread[] = list.map((x) =>
    "turns" in x && Array.isArray(x.turns)
      ? x
      : {
          id: (x as AsideRow).thread ?? null,
          open: (x as AsideRow).open ?? (x as AsideRow).thread != null,
          name: (x as AsideRow).name ?? null,
          turns: [
            {
              seq: (x as AsideRow).seq ?? null,
              question: (x as AsideRow).question,
              answer: (x as AsideRow).answer,
              error: (x as AsideRow).error ?? null,
              asking: (x as AsideRow).asking,
              segs: (x as AsideRow).segs,
              figures: asideFiguresOf(x as unknown as Record<string, unknown>),
              ...(rowCut(x as AsideRow) ? { cutOff: rowCut(x as AsideRow) } : {}),
            },
          ],
        },
  );
  const out: PastAside[] = [];
  threads.forEach((t, i) => {
    const label = t.name?.trim() || (t.open ? "Open card" : "Closed thread");
    void i;
    for (const turn of t.turns) {
      if (turn.asking || (skip !== null && turn.seq === skip)) continue;
      const answer = turn.answer || turn.error || "";
      const tools = turn.answer ? segsTools(turn.segs, turn.answer) : [];
      const joined = segsJoined(turn.segs, turn.answer ?? "");
      out.push({ seq: turn.seq, question: turn.question, answer, thread: label, ...(tools.length > 0 ? { tools } : {}), ...(joined.length > 0 ? { joined } : {}), ...(turn.figures ? { figures: turn.figures } : {}), ...(turn.cutOff ? { cutOff: turn.cutOff } : {}) });
    }
  });
  return out.reverse();
}

// ---- council ------------------------------------------------------------------

export const COUNCIL_MODELS = ["fable", "opus", "sonnet", "haiku"];
export const MIN_SEATS = 2;
export const MAX_SEATS = 6;

/** Whether `seats` make a council the listener takes. */
export function councilProblem(seats: CouncilSeat[]): string | null {
  if (seats.length < MIN_SEATS) return `A council needs at least ${MIN_SEATS} seats.`;
  if (seats.length > MAX_SEATS) return `A council has at most ${MAX_SEATS} seats.`;
  if (seats.some((s) => s.engine === "api")) return "An API-engine seat cannot sit on a council yet.";
  return null;
}

// ---- gestures (pass 1's leftovers: swipe and pull) -------------------------------

/** How far a pull or a drag must go, in CSS px, before letting go acts. */
export const PULL_AT = 70;
export const DISMISS_AT = 110;
/** A touch this close to the left edge may open the drawer (item 300, A8:
 *  wider than Safari's own back-swipe strip, so a thumb that lands a little
 *  in from the edge still catches it). */
export const EDGE = 32;

/** A drag's shown distance: the finger's, damped past `at` so it slows. */
export function damp(d: number, at = PULL_AT): number {
  if (d <= 0) return 0;
  return d <= at ? d : at + (d - at) * 0.35;
}

/** Whether a horizontal drag from `x0` that moved (`dx`, `dy`) opens the
 *  drawer (from the edge, rightward, more across than down) or closes it. */
export function swipeVerdict(x0: number, dx: number, dy: number, open: boolean): "open" | "close" | null {
  if (Math.abs(dx) < 50 || Math.abs(dy) > Math.abs(dx) * 0.7) return null;
  if (!open && x0 <= EDGE && dx > 0) return "open";
  if (open && dx < 0) return "close";
  return null;
}

// ---- the drawer follows the finger (item 300, row A8) ------------------------------

/** A let-go faster than this (CSS px per ms) settles the drawer the way the
 *  finger was going, wherever it is; slower, it settles by position. */
export const FLICK = 0.3;

/** The axis a drag has taken once it has gone `slop` px: `x` for one more
 *  across than down, `y` for one more down, null while still deciding. */
export function dragAxis(dx: number, dy: number, slop = 8): "x" | "y" | null {
  if (Math.hypot(dx, dy) < slop) return null;
  return Math.abs(dx) > Math.abs(dy) ? "x" : "y";
}

/** Where the drawer's left edge sits (0 open, `-width` closed) for a finger
 *  that has moved `dx` since a drag began on a drawer that was `fromOpen`:
 *  1:1 with the finger, clamped to the drawer's travel. */
export function drawerX(dx: number, width: number, fromOpen: boolean): number {
  const x = (fromOpen ? 0 : -width) + dx;
  return Math.max(-width, Math.min(0, x));
}

/** Whether the drawer, let go at `x` (as `drawerX` gives it) while the finger
 *  moved at `v` px/ms (positive = rightward), settles open: a flick goes its
 *  way; otherwise it opens past halfway. */
export function settleOpen(x: number, width: number, v: number): boolean {
  if (v >= FLICK) return true;
  if (v <= -FLICK) return false;
  return x + width > width / 2;
}

/** A finger's speed in px/ms over its last `window` ms of samples (`t` in
 *  ms, `x` in px); 0 with fewer than two samples in reach. */
export function fingerSpeed(samples: { t: number; x: number }[], window = 100): number {
  if (samples.length < 2) return 0;
  const last = samples[samples.length - 1];
  // The oldest sample inside the window, or the one just before the last
  // when the finger paused longer than the window.
  let first = samples[samples.length - 2];
  for (let i = samples.length - 2; i >= 0 && last.t - samples[i].t <= window; i--) first = samples[i];
  const dt = last.t - first.t;
  return dt > 0 ? (last.x - first.x) / dt : 0;
}

/** Whether a sheet let go after a `dy` drag down in `ms` dismisses it: past
 *  `DISMISS_AT`, or a flick (fast and more than 30 px). */
export function dismissVerdict(dy: number, ms: number): boolean {
  if (dy >= DISMISS_AT) return true;
  return dy > 30 && ms > 0 && dy / ms > 0.6;
}

// ---- drafts for the sheets' editors (practices §7) -----------------------------------

export const NOTE_DRAFTS_KEY = "nightloom.remote.notedrafts";

/** A note being edited on the phone: his text, and the note's text when he
 *  began (so a reopen can say the Mac's copy changed since). For a new
 *  note `name` is what he typed as its name. */
export interface NoteDraft {
  text: string;
  base: string;
  name?: string;
}

/** The key of a note's draft: `<scope>/<name>`, or `new:<scope>`. A note
 *  that belongs to one project (its notes, its AGENTS.md) carries the
 *  project's id in front, `project:<id>:…` (item 300, A20: a draft typed in
 *  Recipes was offered on Garden Planner's instructions). With no project
 *  given, the key is the old unkeyed one, which a draft from before this
 *  change still sits under — offered back, never dropped. */
export function noteDraftKey(scope: NoteScope, name: string | null, project?: string | null): string {
  const bare = name === null ? `new:${scope}` : `${scope}/${name}`;
  return project && (scope === "project" || scope === "instructions") ? `project:${project}:${bare}` : bare;
}

function readNoteDrafts(): Record<string, NoteDraft> {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(NOTE_DRAFTS_KEY) ?? "{}");
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, NoteDraft>) : {};
  } catch {
    return {};
  }
}

export function loadNoteDraft(key: string): NoteDraft | null {
  const d = readNoteDrafts()[key];
  return d && typeof d === "object" && typeof d.text === "string" ? { text: d.text, base: typeof d.base === "string" ? d.base : "", ...(typeof d.name === "string" ? { name: d.name } : {}) } : null;
}

/** `null` drops the draft (Save, or a confirmed Discard); so does a draft
 *  that says nothing new (its text is the note's and no name was typed). */
export function saveNoteDraft(key: string, draft: NoteDraft | null): boolean {
  const all = readNoteDrafts();
  const words = !!draft && (draft.text !== draft.base || !!(draft.name ?? "").trim());
  if (draft && words) all[key] = draft;
  else delete all[key];
  try {
    if (Object.keys(all).length === 0) localStorage.removeItem(NOTE_DRAFTS_KEY);
    else localStorage.setItem(NOTE_DRAFTS_KEY, JSON.stringify(all));
    return keptDraft(`note:${key}`, true, words);
  } catch {
    // Storage off: the draft lives in the sheet's state only.
    return keptDraft(`note:${key}`, false, words);
  }
}

/** The keys with a kept draft, for the list's "draft kept" marks. */
export function noteDraftKeys(): string[] {
  return Object.keys(readNoteDrafts());
}

/** One row of `/api/chats` — `ChatRow` in the service crate. */
export interface ChatRow {
  id: string;
  label: string;
  modified: string;
  user_turns: number;
  kind: string;
  mode: string;
  /** When he last wrote in it (300 B8); absent from an older host. */
  last_message?: string | null;
  /** When it was last used — birth, message or reply, never a rename (item 1068). Absent from an older host. */
  active?: string | null;
  /** Item 767: who started it from outside the app, when someone did. */
  started_by?: string | null;
}

/** One row of `/api/projects` — `ProjectRow` in the service crate. */
export interface ProjectRow {
  id: string;
  name: string;
  /** The project open on the Mac. */
  active: boolean;
  /** Item 1016: this is Home (the drawer has its own button); absent from an older host. */
  home?: boolean;
}

export class ApiError extends Error {
  constructor(
    public status: number,
    message: string,
    /** The host that answered (`Client.base`). */
    public base = "",
  ) {
    super(message);
  }
}

/** Thrown when the host could not be reached at all — the queue's cue.
 *  `base` says which host (wave 3: the page knows two). */
export class Unreachable extends Error {
  constructor(
    message: string,
    public base = "",
  ) {
    super(message);
  }
}

/** Item 302: calls that change something on a host (any method but GET),
 *  still on their way. The page does not reload for a scheme change while
 *  one is out — a send cut short by a reload may never have arrived. */
let writing = 0;
export const writesInFlight = (): number => writing;

/** Item 303 (302 review 2): the drafts whose last save failed while they
 *  held words — storage full or blocked. A field marked `data-kept` is only
 *  kept when its save worked, so the scheme reload counts these as at risk
 *  (`unsavedDrafts`). Keyed by store (`chat:`, `note:`, `ns:`) and draft. */
const unsaved = new Set<string>();
export const unsavedDrafts = (): number => unsaved.size;

/** Record a draft save's outcome; returns whether its words are in storage.
 *  An emptied draft has nothing to lose, saved or not. */
export function keptDraft(key: string, ok: boolean, words: boolean): boolean {
  if (ok || !words) unsaved.delete(key);
  else unsaved.add(key);
  return ok;
}

/** `fetch`, counted in `writesInFlight` when it writes. */
export async function countedFetch(url: string, init: RequestInit): Promise<Response> {
  const write = (init.method ?? "GET").toUpperCase() !== "GET";
  if (write) writing += 1;
  try {
    return await fetch(url, init);
  } finally {
    if (write) writing -= 1;
  }
}

// ---- item 763 H8: what the phone's Home reads ---------------------------------

/** `GET /api/home/today` (built by 763's H6): `points` is the percent of
 *  the week Home's unattended runs used today, `cap` its daily cap,
 *  `stop` why those runs are stopped now. */
export interface HomeTodayWire {
  points: number;
  cap: number;
  week: number | null;
  five_hour: number | null;
  stop: string | null;
  /** Item 1050: phones this host would push to; 0 = no phone will be told. Absent from an older host. */
  phones?: number;
}

/** One row of Home's feed (`home/feed.jsonl`). */
export interface HomeFeedRowWire {
  at: string;
  kind: string;
  label?: string | null;
  chat?: string | null;
  project?: string | null;
  line: string;
}

export interface HomeFeedWire {
  rows: HomeFeedRowWire[];
  seen_at: string | null;
  /** When the feed was last written, unix ms. */
  as_of: number | null;
  home: { project: string | null; chat: string | null };
}

export interface HomeScanWire {
  date: string;
  text: string;
  ran_at: number | null;
  today: boolean;
  skipped: string | null;
}

export interface HeldBlockerWire {
  project: string;
  project_name: string;
  id: string;
  item: string;
  question: string;
}

/** One row of `/push/feed`: the last thing in a chat he has not opened. */
export interface PushFeedWire {
  what: string;
  chat: string;
  label?: string | null;
  project?: string | null;
  at: number;
}

export class Client {
  /** `base`: the host's origin (`hosts.ts`); empty is the page's own. */
  constructor(
    public token: string,
    public base = "",
  ) {}

  private async call(path: string, init: RequestInit = {}): Promise<Response> {
    let r: Response;
    // Item 1096: a read with no headers in 3 s marks this host "not answering yet" (`stall.ts`).
    const watched = stalls.begin(this.base, init.method ?? "GET");
    try {
      r = await countedFetch(`${this.base}/api${path}`, {
        ...init,
        headers: {
          ...(init.headers ?? {}),
          Authorization: `Bearer ${this.token}`,
          ...(init.body ? { "Content-Type": "application/json" } : {}),
        },
        cache: "no-store",
      });
    } catch (e) {
      throw new Unreachable(String(e), this.base);
    } finally {
      stalls.end(watched);
    }
    if (!r.ok) {
      const body = await r.text();
      // Item 1096: a gateway's 502–504 (Fly's proxy with no machine) is the host not answering: held, offline bar.
      if (gatewayDown(r.status, body)) throw new Unreachable(`the host's gateway answered ${r.status}: it is not answering`, this.base);
      throw new ApiError(r.status, body || r.statusText, this.base);
    }
    return r;
  }

  /** Item 1075: a toast this page showed, into the host's toast log
   *  (`~/.nightloom/logs/toasts-*.jsonl`, `source: "phone"`); the host's
   *  words decide error or routine. */
  async toastLog(text: string): Promise<void> {
    await this.call("/toast-log", { method: "POST", body: JSON.stringify({ text }) });
  }

  /** His feedback to the agent (item 805): one backlog item on the host,
   *  his words verbatim; `nonce` makes a resend after a lost reply the
   *  same item. */
  async feedback(body: {
    text: string;
    chat?: string | null;
    chat_title?: string | null;
    project?: string | null;
    nonce?: string;
    /** Item 815 (`feedback_images`): photos or pasted screenshots, base64. */
    images?: { data: string; kind: "paste" }[];
  }): Promise<FeedbackSent> {
    return (await this.call("/feedback", { method: "POST", body: JSON.stringify(body) })).json();
  }

  /** Item 801: `text` read aloud by the host's Piper voice, one WAV file;
   *  `brief` first rewrites it for the ear (its words come back too). */
  async listen(text: string, brief: boolean): Promise<{ blob: Blob; words?: string }> {
    const r = await this.call("/listen", { method: "POST", body: JSON.stringify({ text, brief }) });
    const raw = r.headers.get("x-brief-words");
    let words: string | undefined;
    if (raw) {
      try {
        words = decodeURIComponent(raw);
      } catch {
        words = undefined;
      }
    }
    return { blob: await r.blob(), words };
  }

  /** Item 862: the Brief's words alone, then read a part at a time. */
  async listenBrief(text: string): Promise<string> {
    const r = (await (await this.call("/listen/brief", { method: "POST", body: JSON.stringify({ text }) })).json()) as { words?: string };
    if (!r.words?.trim()) throw new Error("the Brief came back empty");
    return r.words;
  }

  /** Item 862: part `i` of `text` read aloud, and how many parts there are
   *  (`x-listen-parts`; a host older than 862 sends the whole file, one part). */
  async listenPart(text: string, i: number): Promise<{ bytes: ArrayBuffer; parts: number }> {
    const r = await this.call("/listen", { method: "POST", body: JSON.stringify({ text, part: i }) });
    const parts = Number(r.headers.get("x-listen-parts"));
    return { bytes: await r.arrayBuffer(), parts: Number.isFinite(parts) && parts > 0 ? parts : 1 };
  }

  /** Item 862: this host as Listen's source. */
  listenSource(): Source {
    return { brief: (t) => this.listenBrief(t), part: (t, i) => this.listenPart(t, i) };
  }

  /** Item 820: a picture or a video a reply names, read by the Mac under
   *  its own rules; the type rides in `x-media-type` (the body is always
   *  `application/octet-stream`), and the blob is built with it. */
  async replyMedia(chat: string, path: string): Promise<{ mediaType: string; bytes: Blob }> {
    const r = await this.call(`/chats/${encodeURIComponent(chat)}/media`, { method: "POST", body: JSON.stringify({ path }) });
    const mediaType = r.headers.get("x-media-type") ?? "application/octet-stream";
    return { mediaType, bytes: new Blob([await r.blob()], { type: mediaType }) };
  }

  /** A file a reply sent (backlog 343), with the bearer like every call. */
  async sentFile(f: Pick<SentFile, "id" | "name">): Promise<Blob> {
    return (await this.call(sentFileRoute(f))).blob();
  }

  /** `signal`: the host choice's 1.5 s deadline (`hosts.ts`). */
  async state(signal?: AbortSignal): Promise<RemoteState> {
    return (await this.call("/state", signal ? { signal } : {})).json();
  }

  /** The open project's chats, or `project`'s (item 246's drawer). */
  async chats(project: string | null = null): Promise<ChatRow[]> {
    return (await this.call(project ? `/projects/${encodeURIComponent(project)}/chats` : "/chats")).json();
  }

  async projects(): Promise<ProjectRow[]> {
    return (await this.call("/projects")).json();
  }

  /** A new chat on the Mac, in `project` or the open one (item 246). */
  async newChat(
    project: string | null,
    text: string,
    images: ImageInput[] = [],
    nonce?: string,
    documents: DocumentInput[] = [],
  ): Promise<"sent" | "queued"> {
    const r = await this.call("/new", {
      method: "POST",
      body: JSON.stringify({ ...sendBody(text, { images, nonce, documents }), project }),
    });
    return parseSendReply(await r.text());
  }

  /** One of the Mac's actions on a chat (design §4 `act`). `project` is
   *  the chat's project when the Mac has another open (blocker 665: the
   *  Mac opens it first); the query is ignored by a host that finds chats
   *  by id alone. A 409 is the host's sentence for refusing. */
  async act(chat: string, action: ChatAction, project: string | null = null): Promise<ActReply> {
    const q = project ? `?project=${encodeURIComponent(project)}` : "";
    const r = await this.call(`/chats/${encodeURIComponent(chat)}/act${q}`, { method: "POST", body: JSON.stringify(action) });
    return r.json();
  }

  async rail(): Promise<Rail> {
    return (await this.call("/rail")).json();
  }

  /** Merge `patch` into the Mac's rail; the reply is the rail after. */
  async setRail(patch: RailPatch): Promise<Rail> {
    const r = await this.call("/rail", { method: "POST", body: JSON.stringify(patch) });
    const body = await r.text();
    try {
      return JSON.parse(body) as Rail;
    } catch {
      // A bare 2xx: read the rail as it now stands.
      return this.rail();
    }
  }

  async running(): Promise<Running> {
    return (await this.call("/running")).json();
  }

  /** Item 1278b: the batches chats on this host started (`GET /api/batches`);
   *  an older host without the route has none. 1278c: only `chat`'s own runs
   *  and its asides' (the host refuses a list with no chat). */
  async batches(chat: string): Promise<import("../lib/batchRun").BatchRun[]> {
    try {
      return await (await this.call(`/batches?chat=${encodeURIComponent(chat)}`)).json();
    } catch (e) {
      if (e instanceof ApiError && e.status === 404) return [];
      throw e;
    }
  }

  /** Item 1278b: ask a batch to send no more rows (rows in flight finish).
   *  1278c: `chat` is the asking chat; the host stops only its runs (and its asides'). */
  async batchStop(id: string, chat: string): Promise<void> {
    await this.call(`/batches/${encodeURIComponent(id)}/stop?chat=${encodeURIComponent(chat)}`, { method: "POST" });
  }

  async usage(): Promise<Usage> {
    return (await this.call("/usage")).json();
  }

  /** Wave O: the cache chip's rates for `model` on this host — `null` with
   *  no figure (the `cache_rates` feature). */
  async cacheRates(model: string): Promise<CacheRatesWire | null> {
    return (await this.call(`/cache-rates?model=${encodeURIComponent(model)}`)).json();
  }

  // ---- item 763 H8: the phone's Home screen (`homeFirst.ts`) ----

  /** Today's spend for Home's own runs (the parent's `/home/today`);
   *  null when this host has no such route yet — the header then goes
   *  without the percent, never an error. */
  async homeToday(): Promise<HomeTodayWire | null> {
    try {
      return (await this.call("/home/today")).json();
    } catch (e) {
      if (e instanceof ApiError && (e.status === 404 || e.status === 501)) return null;
      throw e;
    }
  }

  /** Item 763 H5: Home's Start cards; an older host has none. */
  async homeRoutes(): Promise<RoutesReply> {
    try {
      return (await this.call("/home/routes")).json();
    } catch (e) {
      if (e instanceof ApiError && (e.status === 404 || e.status === 501)) return { cards: [], held: [], started: [] };
      throw e;
    }
  }

  /** His tap on a Start card: the prompt as he left it, his pick on a cold card. */
  async homeRouteStart(id: string, prompt: string | null, pick: RoutePick | null): Promise<HomeRoute> {
    return (await this.call(`/home/routes/${encodeURIComponent(id)}/start`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ prompt, pick }) })).json();
  }

  async homeRouteDismiss(id: string): Promise<HomeRoute> {
    return (await this.call(`/home/routes/${encodeURIComponent(id)}/dismiss`, { method: "POST" })).json();
  }

  async homeFeed(): Promise<HomeFeedWire> {
    return (await this.call("/home/feed")).json();
  }

  async homeSeen(): Promise<{ seen_at: string }> {
    return (await this.call("/home/seen", { method: "POST" })).json();
  }

  async homeScan(): Promise<{ scan: HomeScanWire | null }> {
    return (await this.call("/home/scan")).json();
  }

  /** Item 995: `proposals` — pending proposals, in the Mac pill's one number (absent from an older host). */
  async homeHeld(): Promise<{ blockers: HeldBlockerWire[]; proposals?: number }> {
    return (await this.call("/home/held")).json();
  }

  /** Item 808: Messages, Contacts, Reminders and the Calendar app as the
   *  Mac reads them now; null when this host has no such route yet. */
  async homeSources(): Promise<HomeSource[] | null> {
    try {
      return (await this.call("/home/sources")).json();
    } catch (e) {
      if (e instanceof ApiError && (e.status === 404 || e.status === 501)) return null;
      throw e;
    }
  }

  /** Item 845: the tasks on Home's stage, oldest first; an older host has none (empty, quietly). */
  async homeTasks(): Promise<HomeTask[]> {
    try {
      const v = await (await this.call("/home/tasks")).json();
      return Array.isArray(v) ? v : [];
    } catch (e) {
      if (e instanceof ApiError && (e.status === 404 || e.status === 501)) return [];
      throw e;
    }
  }

  /** Item 872: Home's steps — the last turns of Home's chat, its messages only (`GET /home/steps`); none when the
   *  host has no Home chat or an older host has no route. Reading it never marks Home's chat seen. */
  async homeSteps(): Promise<SessionEvent[]> {
    try {
      const v = await (await this.call("/home/steps")).json();
      return Array.isArray(v) ? v : [];
    } catch (e) {
      if (e instanceof ApiError && (e.status === 404 || e.status === 501)) return [];
      throw e;
    }
  }

  /** Item 845: one click of his on a task view, for Home's next look (kind B). The Mac only. */
  async homeTaskEvent(task: string, view: string, line: string): Promise<void> {
    await this.call("/home/tasks/event", { method: "POST", body: JSON.stringify({ task, view, line }) });
  }

  /** Item 845 (846 §7 step 3): the phone's view in focus, sent just before his Tell Home message. The Mac only. */
  async homeStageFocus(view: string, task: string): Promise<void> {
    await this.call("/home/tasks/focus", { method: "POST", body: JSON.stringify({ view, task }) });
  }

  /** Item 845: his × on a task's tab — the tab goes; the work is not stopped. The Mac only. */
  async homeTaskClose(id: string): Promise<void> {
    await this.call(`/home/tasks/${encodeURIComponent(id)}/close`, { method: "POST" });
  }

  /** Item 808: ask the Mac for a source — Settings → Home opens there at
   *  its row; the macOS dialog waits for his press on the Mac. */
  async homeSourceAsk(id: SourceId): Promise<{ said: string }> {
    return (await this.call(`/home/sources/${id}/ask`, { method: "POST" })).json();
  }

  /** Item 993f: the accounts Home reaches, as the Mac's last check left them (nothing is run). */
  async refReach(): Promise<HomeReach> {
    return (await this.call("/home/ref/reach")).json();
  }

  /** Item 993f: an email's own headers, read on the Mac (the read-only `get_message`): who a mail really goes to. */
  async refRead(item: RefActItem): Promise<RefHeads> {
    return (await this.call("/home/ref/read", { method: "POST", body: JSON.stringify({ item }) })).json();
  }

  /** Item 993f: his press on the sheet's confirm — the Mac's one-time tap for exactly this action (for a mail, the
   *  start of its hold). Nothing is sent by this. */
  async refTap(item: RefActItem, act: RefWireAct, key: string): Promise<{ tap: string; challenge: string; hold_ms: number }> {
    return (await this.call("/home/ref/tap", { method: "POST", body: JSON.stringify({ item, act, key }) })).json();
  }

  /** Item 993g: where this phone's key stands on the Mac (allowed to send, waiting for his Allow there, or neither). */
  async refKey(publicKey: string): Promise<PhoneStanding> {
    return (await this.call("/home/ref/key", { method: "POST", body: JSON.stringify({ public: publicKey }) })).json();
  }

  /** Item 993g: this phone asks to be allowed to send. The Mac shows the ask; the code comes back here only, and he
   *  types it on the Mac beside Allow. */
  async refEnroll(publicKey: string, name: string): Promise<PhoneStanding> {
    return (await this.call("/home/ref/enroll", { method: "POST", body: JSON.stringify({ public: publicKey, name }) })).json();
  }

  /** Item 993f: the tap let go — the Mac runs exactly the action it was minted for, once. Never retried. */
  async refAct(tap: string, item: RefActItem, act: RefWireAct, sig: string): Promise<RefActReceipt> {
    return (await this.call("/home/ref/act", { method: "POST", body: JSON.stringify({ tap, item, act, sig }) })).json();
  }

  /** Item 993f: his Undo — the tap goes (lost, it expires unspent on the Mac). */
  async refUndo(tap: string): Promise<void> {
    await this.call("/home/ref/undo", { method: "POST", body: JSON.stringify({ tap }) });
  }

  /** Item 993f: the "may have gone" lock the Mac keeps for both screens, and whether a send is on its way. */
  async refLock(key: string, mark?: string | null): Promise<{ maybe: string | null; going: boolean; held: boolean }> {
    return (await this.call("/home/ref/lock", { method: "POST", body: JSON.stringify({ key, mark: mark ?? null }) })).json();
  }

  /** Review 2026-11-27 (finding 3): a one-time challenge for this allowed phone's "I checked". */
  async refChecking(key: string, phone: string): Promise<{ challenge: string }> {
    return (await this.call("/home/ref/checking", { method: "POST", body: JSON.stringify({ key, phone }) })).json();
  }

  /** Item 993f: he checked Gmail's Sent; the lock goes on the Mac too — only with this allowed phone's signature over
   *  the item and the Mac's challenge (the token alone clears nothing). */
  async refChecked(key: string, phone: string, challenge: string, sig: string): Promise<void> {
    await this.call("/home/ref/checked", { method: "POST", body: JSON.stringify({ key, phone, challenge, sig }) });
  }

  /** Item 741: the last note of every chat he has not opened since. */
  async pushFeed(): Promise<{ rows: PushFeedWire[] }> {
    return (await this.call("/push/feed")).json();
  }

  // ---- item 746: recurring jobs (`jobs.ts`, `JobsSheet.svelte`) ----

  async jobs(): Promise<JobsReply> {
    return (await this.call("/jobs")).json();
  }

  /** A 400 is the host's sentence for a schedule it cannot read. */
  async jobNew(req: NewJob): Promise<Job> {
    return (await this.call("/jobs", { method: "POST", body: JSON.stringify(req) })).json();
  }

  async jobPatch(id: string, patch: JobPatch): Promise<Job> {
    return (await this.call(`/jobs/${encodeURIComponent(id)}`, { method: "POST", body: JSON.stringify(patch) })).json();
  }

  async jobRun(id: string): Promise<Job> {
    return (await this.call(`/jobs/${encodeURIComponent(id)}/run`, { method: "POST" })).json();
  }

  async jobDelete(id: string): Promise<void> {
    await this.call(`/jobs/${encodeURIComponent(id)}`, { method: "DELETE" });
  }

  // ---- wave 2B's patch note (246w2-patch-p2b-to-p2c, ~4:15 AM) ----

  /** A chat's Context page (design §4 `context`): the view, its layers,
   *  any held layer change. `project` as `act`'s. */
  async context(chat: string, project: string | null = null): Promise<ContextReply> {
    const q = project ? `?project=${encodeURIComponent(project)}` : "";
    return (await this.call(`/chats/${encodeURIComponent(chat)}/context${q}`)).json();
  }

  /** Remove (`remove: true`) or restore the items at these log indexes;
   *  the reply is the view after. */
  async editContext(chat: string, targets: number[], remove: boolean, project: string | null = null): Promise<WireView> {
    const q = project ? `?project=${encodeURIComponent(project)}` : "";
    const r = await this.call(`/chats/${encodeURIComponent(chat)}/context${q}`, { method: "POST", body: JSON.stringify({ targets, remove }) });
    return r.json();
  }

  /** A layer switch, a layer's own text (`null`: the file again), or a
   *  held change's choice; the reply is the context after. */
  async layers(chat: string, change: LayerChange, project: string | null = null): Promise<ContextReply> {
    const q = project ? `?project=${encodeURIComponent(project)}` : "";
    const r = await this.call(`/chats/${encodeURIComponent(chat)}/layers${q}`, { method: "POST", body: JSON.stringify(change) });
    return r.json();
  }

  // ---- wave 2C ----

  // `project` (item 300 B1): the project on the phone's screen ("unfiled"
  // for No project); the host's open project only when it is not given.
  async notes(scope: NoteScope, project?: string | null): Promise<NoteRow[]> {
    const p = project ? `&project=${encodeURIComponent(project)}` : "";
    return (await this.call(`/notes?scope=${encodeURIComponent(scope)}${p}`)).json();
  }

  async readNote(scope: NoteScope, name: string, project?: string | null): Promise<string> {
    const v = (await (await this.call(notePath(scope, name, project))).json()) as { text?: unknown };
    return typeof v?.text === "string" ? v.text : "";
  }

  async writeNote(scope: NoteScope, name: string, text: string, project?: string | null): Promise<void> {
    await this.call(notePath(scope, name, project), { method: "PUT", body: JSON.stringify({ text }) });
  }

  /** To the Mac's trash, never gone (the listener's `note_delete`). */
  async deleteNote(scope: NoteScope, name: string, project?: string | null): Promise<void> {
    await this.call(notePath(scope, name, project), { method: "DELETE" });
  }

  /** Item 1353: `from` asks for a part of the search (its answer's `next` is where the next part starts). */
  async search(q: string, scope: SearchScope, signal?: AbortSignal, from?: number): Promise<SearchResult> {
    const part = from === undefined ? "" : `&from=${from}`;
    const r = (await (await this.call(`/search?q=${encodeURIComponent(q)}&scope=${scope}${part}`, { signal })).json()) as SearchResult;
    // Item 515: a passage in a note for the CLI reads as the file names.
    return r && Array.isArray(r.groups) ? { ...r, groups: r.groups.map((g) => ({ ...g, rows: g.rows.map((h) => ({ ...h, ...cleanPassage(h) })) })) } : r;
  }

  /** Start the Mac's dream or capture pass (wave 5): 202 `{status:"started"}`; a 409 is why not
   *  ("a dream is already running"); a 501 is a host without it (the away server). */
  async pass(kind: "dream" | "capture"): Promise<void> {
    await this.call(`/${kind}`, { method: "POST" });
  }

  /** A new project by name in the Mac's projects folder (no folder
   *  picker from the phone, blocker 666). */
  async newProject(name: string, instructions: string | null): Promise<ProjectRow> {
    const body: Record<string, unknown> = { name };
    if (instructions && instructions.trim()) body.instructions = instructions;
    return (await this.call("/projects", { method: "POST", body: JSON.stringify(body) })).json();
  }

  /** Ask an aside on `chat` (no `thread`: as the Mac's composer does, the
   *  newest answered card continues, else a new one opens). 202 with the
   *  exchange's number; the answer streams as `aside-event`s. */
  async aside(chat: string, text: string, project: string | null = null, thread: number | null = null, addUpdates = false): Promise<AsideStarted> {
    const q = project ? `?project=${encodeURIComponent(project)}` : "";
    const body: Record<string, unknown> = { text };
    if (thread !== null) body.thread = thread;
    // Item 1265: his "add main chat updates" tick on this message (sent only when on).
    if (addUpdates) body.add_updates = true;
    const r = await this.call(`/chats/${encodeURIComponent(chat)}/aside${q}`, { method: "POST", body: JSON.stringify(body) });
    const v = (await r.json()) as Partial<AsideStarted>;
    return { chat: typeof v.chat === "string" ? v.chat : chat, thread: typeof v.thread === "number" ? v.thread : null, seq: typeof v.seq === "number" ? v.seq : null };
  }

  /** Item 1297c: the aside limit card's Continue — the Mac sends the pause's continue message into thread `thread`'s
   *  own session (its `continueAsideAfterLimit`, item 1290), never his question again. 202 with the new exchange's
   *  number; `seq: null` when the window has not reset yet and the Mac holds it for the reset. */
  async continueAside(chat: string, thread: number, project: string | null = null): Promise<AsideStarted> {
    const q = project ? `?project=${encodeURIComponent(project)}` : "";
    const r = await this.call(`/chats/${encodeURIComponent(chat)}/aside${q}`, { method: "POST", body: JSON.stringify({ text: "", thread, continue_limit: true }) });
    const v = (await r.json()) as Partial<AsideStarted>;
    return { chat: typeof v.chat === "string" ? v.chat : chat, thread: typeof v.thread === "number" ? v.thread : null, seq: typeof v.seq === "number" ? v.seq : null };
  }

  /** Stop a running exchange (the Mac's × on its card); 409 when it is
   *  no longer answering. */
  async stopAside(chat: string, seq: number): Promise<void> {
    await this.call(`/chats/${encodeURIComponent(chat)}/aside/cancel`, { method: "POST", body: JSON.stringify({ seq }) });
  }

  async asides(chat: string): Promise<(AsideThread | AsideRow)[]> {
    return (await this.call(`/chats/${encodeURIComponent(chat)}/asides`)).json();
  }

  /** Item 1292: what the chat's next message (`aside: "next"`: the aside question's) tells it changed beside it —
   *  rows from the Mac's window; refused where no window holds them (the Mac app closed). */
  async pendingChanges(chat: string, project: string | null, aside: "next" | null = null): Promise<PendingChanges> {
    const body: Record<string, unknown> = { project };
    if (aside) body.aside = aside;
    return (await this.call(`/chats/${encodeURIComponent(chat)}/pending-changes`, { method: "POST", body: JSON.stringify(body) })).json();
  }

  /** Item 1292: his × on one pending change. */
  async dropChange(chat: string, row: PendingChangeRow): Promise<void> {
    await this.call(`/chats/${encodeURIComponent(chat)}/pending-changes/drop`, {
      method: "POST",
      body: JSON.stringify({ recipient: row.recipient, kind: row.kind, note: row.id, path: row.path }),
    });
  }

  /** `project`: the chat's own (item 300, A13/A29) — the host never
   *  guesses it from whichever project it has active. */
  async rename(chat: string, title: string, project: string | null = null): Promise<void> {
    const body: Record<string, unknown> = { title };
    if (project) body.project = project;
    await this.call(`/chats/${encodeURIComponent(chat)}/rename`, { method: "POST", body: JSON.stringify(body) });
  }

  /** Rename a project (row A4, the project page's ⋯); the name in the
   *  list only — the folder is not renamed. */
  async renameProject(id: string, name: string): Promise<ProjectRow> {
    return (await this.call(`/projects/${encodeURIComponent(id)}/rename`, { method: "POST", body: JSON.stringify({ name }) })).json();
  }

  /** Forget a project (row A4): off the list; its folder and chats stay. */
  async forgetProject(id: string): Promise<void> {
    await this.call(`/projects/${encodeURIComponent(id)}/forget`, { method: "POST" });
  }

  /** Open `chat` in the Mac's window; `project` as `rename`'s. */
  async open(chat: string, project: string | null = null): Promise<void> {
    await this.call(`/chats/${encodeURIComponent(chat)}/open`, { method: "POST", ...(project ? { body: JSON.stringify({ project }) } : {}) });
  }

  /** A chat's log — in `project` when it is not the one open on the Mac. */
  async transcript(id: string, project: string | null = null): Promise<SessionEvent[]> {
    const base = project ? `/projects/${encodeURIComponent(project)}` : "";
    return (await this.call(`${base}/chats/${encodeURIComponent(id)}/transcript`)).json();
  }

  /** 202: the turn runs on the Mac — or, `"queued"`, waits behind the one
   *  running in that chat and goes when it ends (backlog 132). A 409 is
   *  the desktop's sentence for not taking it, and the text is ours to
   *  keep. Item 1172: `chat` is the chat the message went into when
   *  that is not the one named — Away's copy of a Mac chat — else null. */
  async send(chat: string | null, text: string, extras: SendExtras = {}): Promise<SendReply> {
    const path = chat ? `/chats/${encodeURIComponent(chat)}/send` : "/send";
    const init: RequestInit = { method: "POST", body: JSON.stringify(sendBody(text, extras)) };
    if (extras.deadlineMs) init.signal = deadlineSignal(extras.deadlineMs);
    const r = await this.call(path, init);
    return sendReply(await r.text(), chat);
  }

  /** Item 800: the saved message prompts `/name` offers in the boxes —
   *  name and body, in Settings' order. Read only: the Mac edits them. */
  async savedPrompts(): Promise<{ name: string; body: string }[]> {
    const r = (await (await this.call("/saved-prompts")).json()) as { prompts?: { name: string; body: string }[] };
    return Array.isArray(r.prompts) ? r.prompts : [];
  }

  /** Item 743: the approval rules in force — every chat's, and `chat`'s
   *  when one is named (`project` as `act`'s). */
  async rules(chat: string | null, project: string | null = null): Promise<RulesListing> {
    return (await this.call(`/rules${rulesQuery(chat, project)}`)).json();
  }

  /** One change to the rules; the reply is the listing after it. A 409's
   *  text is the host's sentence for why not. */
  async editRules(chat: string | null, project: string | null, edit: RuleEdit): Promise<RulesListing> {
    return (await this.call(`/rules${rulesQuery(chat, project)}`, { method: "POST", body: JSON.stringify(edit) })).json();
  }

  async approve(req: {
    id: string;
    name: string;
    /** `later` is "Not now — carry on" (item 743), where the host has the `later` feature. */
    decision: "allow" | "always" | "deny" | "later";
    reason?: string;
    answer?: unknown;
    then?: "ask" | "auto";
  }): Promise<void> {
    await this.call("/approve", { method: "POST", body: JSON.stringify(req) });
  }

  /** Keep a secret typed on the phone's `request_secret` card (item 766) on
   *  this host, before the card's Allow. The body goes nowhere else. */
  /** Item 1217: copy a value already stored (from Bitwarden) to the file under ~/.config/ the model named. */
  async keepSecret(chat: string, name: string, path: string): Promise<void> {
    await this.call("/secret/keep", { method: "POST", body: JSON.stringify({ chat, name, path }) });
  }

  async storeSecret(chat: string, name: string, value: string, keepAt: string | null = null): Promise<void> {
    // Item 1217: `keep_at` — the host also copies it there for good.
    const body = keepAt ? { chat, name, value, keep_at: keepAt } : { chat, name, value };
    await this.call("/secret", { method: "POST", body: JSON.stringify(body) });
  }

  /** Item 766 part 2: whether this host can read from Bitwarden. */
  async bitwardenReady(): Promise<BwReady> {
    const r = await this.call("/bitwarden/ready");
    return ((await r.json()) as { ready: BwReady }).ready;
  }

  /** Vault items matching `query` on this host: names and field names only. */
  async bitwardenSearch(query: string): Promise<BwItem[]> {
    const r = await this.call("/bitwarden/search", { method: "POST", body: JSON.stringify({ query }) });
    return ((await r.json()) as { items: BwItem[] }).items;
  }

  /** Read one item's field into the chat's private file on this host. */
  async bitwardenStore(chat: string, name: string, itemId: string, field: string, alwaysFor: string | null): Promise<void> {
    await this.call("/bitwarden/store", {
      method: "POST",
      body: JSON.stringify({ chat, name, item_id: itemId, field, always_for: alwaysFor }),
    });
  }

  /** Stop `chat`'s turn — the chat this page shows, which need not be the
   *  one on the Mac's screen (backlog 159, A3) — or the Mac's open chat's
   *  when `null`. */
  async cancel(chat: string | null = null): Promise<void> {
    const path = chat ? `/chats/${encodeURIComponent(chat)}/cancel` : "/cancel";
    await this.call(path, { method: "POST" });
  }

  /**
   * The event stream, read with `fetch` rather than `EventSource` because
   * the latter cannot send a header and the token must not go in the URL.
   * Resolves when the stream ends (the listener went off, or the network
   * dropped); the caller reconnects.
   */
  async events(onEvent: (name: string, data: string) => void, signal?: AbortSignal, onBytes?: () => void): Promise<void> {
    const r = await this.call("/events", { headers: { Accept: "text/event-stream" }, signal });
    if (!r.body) throw new Unreachable("no stream body", this.base);
    const reader = r.body.getReader();
    const decoder = new TextDecoder();
    const parser = new SseParser();
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      // Item 1042: any bytes, the 15 s heartbeat comment included, are the stream alive.
      onBytes?.();
      for (const ev of parser.push(decoder.decode(value, { stream: true }))) onEvent(ev.name, ev.data);
    }
  }
}

// ---- the stream's parser -------------------------------------------------

export interface SseEvent {
  name: string;
  data: string;
}

/**
 * Server-sent events, the wire format only: `event:` and `data:` lines,
 * a blank line ends one event, `:` lines are comments (the keep-alive).
 * Several `data:` lines join with newlines, as the spec says.
 */
export class SseParser {
  private buf = "";

  push(chunk: string): SseEvent[] {
    this.buf += chunk;
    const out: SseEvent[] = [];
    for (;;) {
      const at = this.buf.search(/\r?\n\r?\n/);
      if (at < 0) break;
      const block = this.buf.slice(0, at);
      this.buf = this.buf.slice(at).replace(/^\r?\n\r?\n/, "");
      let name = "message";
      const data: string[] = [];
      for (const line of block.split(/\r?\n/)) {
        if (!line || line.startsWith(":")) continue;
        const colon = line.indexOf(":");
        const field = colon < 0 ? line : line.slice(0, colon);
        let value = colon < 0 ? "" : line.slice(colon + 1);
        if (value.startsWith(" ")) value = value.slice(1);
        if (field === "event") name = value;
        else if (field === "data") data.push(value);
      }
      if (data.length > 0 || name !== "message") out.push({ name, data: data.join("\n") });
    }
    return out;
  }
}

// ---- the live turn --------------------------------------------------------

export interface ToolRow {
  id: string;
  name: string;
  /** One line of the call's input: a command, a path, a query. */
  summary: string;
  /** `null` while running; then whether it succeeded. */
  ok: boolean | null;
  /** Rows of a subagent's own turn, under the `Agent` call that spawned it. */
  children: ToolRow[];
  /** Where the call lives in the log (a transcript row's, not a live
   *  turn's): the reply event and its block, for the per-block menu. */
  index?: number;
  block?: number;
  /** Out of the context (`elide` with this block, or the whole reply). */
  removed?: boolean;
  /** A subagent's recorded narrative under its `Agent` call (300 A1): the
   *  `<subagent parent=…>` block's body, one line per call and result. */
  steps?: string;
  /** A live turn's call: how much of the reply's text came before it, so
   *  the card sits between the words around it (300 A2). */
  textAt?: number;
  /** Item 1308: a Google Sheets connector call's result (`gsOut`), for the sheet card. */
  gsOut?: string;
  /** The file a `send_file` call sent (backlog 343): its chip. */
  sent?: SentFile;
  /** A file-editing call's input (item 742: the reply's Changes row), kept
   *  only for the calls `editDiffOf` reads; `turnChanges.ts` turns it into
   *  a diff when the row is drawn. */
  input?: unknown;
  /** Item 1285: a live call's input and the head of its result, for what the reply waits on (`phoneBgWait`): a
   *  background command and whether a later call came back to it. An input past 4000 characters is kept as its
   *  JSON's head. */
  waitIn?: unknown;
  waitOut?: string | null;
}

/** The files a reply's calls sent, in order (backlog 343). */
export function sentOf(tools: ToolRow[]): SentFile[] {
  const out: SentFile[] = [];
  for (const t of tools) if (t.sent && !out.some((o) => o.id === t.sent!.id)) out.push(t.sent);
  return out;
}

/** A `send_file` result's file, for a row that just got its result. */
function sentFrom(name: string, content: string, isError: boolean): SentFile | undefined {
  return !isError && isSendFile(name) ? (parseSentFile(content) ?? undefined) : undefined;
}

/** The reply as it streams: text so far and the calls made, in order. */
export interface LiveTurn {
  text: string;
  tools: ToolRow[];
  /** The model compacted mid-turn; the transcript re-reads at the end. */
  compacted: boolean;
  /** The CLI retrying a failed call (item 474, the Mac's line of items
   *  440 + 441): one line, updated per try, gone at the first word or call;
   *  "stopping" once Stop was pressed here (`retryLine.ts`). */
  retry?: RetrySegment | null;
  /** Item 1311: his messages the running turn took (`message_delivered`), each where the model read it — drawn in the
   *  live reply as the Mac draws them (~~not drawn until the turn's end re-read~~). */
  joined?: JoinedRow[];
}

/** Stop pressed here while the CLI retried (item 474): the line says
 *  "stopping" and later tries leave it, as on the Mac. */
export function retryStopping(live: LiveTurn | null): LiveTurn | null {
  if (!live?.retry || live.retry.stopping) return live;
  return { ...live, retry: { ...live.retry, stopping: true } };
}

export function emptyTurn(): LiveTurn {
  return { text: "", tools: [], compacted: false };
}

/** One line of a tool call's input, the way the desktop's row reads it. */
export function toolSummary(name: string, input: unknown): string {
  if (input === null || typeof input !== "object") return "";
  const o = input as Record<string, unknown>;
  const pick = (...keys: string[]) => {
    for (const k of keys) {
      const v = o[k];
      if (typeof v === "string" && v.trim()) return v.trim();
    }
    return "";
  };
  let s = "";
  switch (name) {
    case "Bash":
      s = pick("command");
      break;
    case "Read":
    case "Write":
    case "Edit":
    case "MultiEdit":
    case "NotebookEdit":
      s = pick("file_path", "path", "notebook_path");
      break;
    case "Grep":
    case "Glob":
      s = pick("pattern");
      break;
    case "WebFetch":
      s = pick("url");
      break;
    case "WebSearch":
      s = pick("query");
      break;
    case "Agent":
    case "Task":
      s = pick("description", "prompt");
      break;
    default:
      s = pick("command", "path", "file_path", "pattern", "query", "url", "description", "prompt");
  }
  s = s.replace(/\s+/g, " ");
  return s.length > 120 ? s.slice(0, 117) + "…" : s;
}

/** Item 742: the tools whose input is a diff (`editDiffOf`'s names). */
const EDIT_TOOLS = new Set(["Edit", "MultiEdit", "Write", "edit_file", "write_file"]);

/** `{ input }` for a file-editing call, else nothing — spread into a row. */
export function editInput(name: string, input: unknown): { input?: unknown } {
  // Item 1308: a Google Sheets connector call's input too — its spreadsheet, range and the cells it wrote, for the
  // sheet card (`gsheetsOf`). `turnChanges` reads only the edit tools' inputs.
  return EDIT_TOOLS.has(name) || sheetsVerb(name) ? { input } : {};
}

/** Item 1308: the longest Sheets result kept on a row (a `get_values` read; the card shows up to 2,000 rows). */
const GS_OUT_MAX = 400_000;
/** A Sheets connector call's result, kept for the sheet card; nothing for any other tool. */
function gsOut(name: string, content: string, isError: boolean): { gsOut?: string } {
  return !isError && sheetsVerb(name) ? { gsOut: content.slice(0, GS_OUT_MAX) } : {};
}

/** Item 1308: the Google Sheets a reply's calls wrote or read, each a sheet card (`googleSheet.ts`). */
export function gsheetsOf(tools: ToolRow[]): GoogleSheet[] {
  return googleSheetsOfCalls(
    tools.map((t) => ({ name: t.name, input: t.input, result: t.ok === null ? null : { content: t.gsOut ?? "", is_error: t.ok === false } })),
  );
}

/** A copy of the call rows to change one in. Not `structuredClone`: the page keeps the live turn in `$state`, a
 *  proxy, which structured clone refuses (DataCloneError) — so a call's result never landed on the live row and it
 *  showed running until the turn's end re-read it (found by item 1285's phone harness). */
function cloneRows(rows: readonly ToolRow[]): ToolRow[] {
  return rows.map((r) => ({ ...r, children: cloneRows(r.children) }));
}

/** Item 1285: a call's input as kept for `phoneBgWait` — whole when small, else its JSON's head (an id it names is
 *  still found in it). */
function waitInput(input: unknown): unknown {
  const j = JSON.stringify(input ?? null) ?? "null";
  return j.length <= 4000 ? input : { head: j.slice(0, 4000) };
}

function findTool(rows: ToolRow[], id: string): ToolRow | null {
  for (const r of rows) {
    if (r.id === id) return r;
    const c = findTool(r.children, id);
    if (c) return c;
  }
  return null;
}

/**
 * Fold one `turn-event` into the live turn. Returns a new object so a
 * Svelte state assignment sees the change. Events the phone does not draw
 * (thinking, usage, the CLI's init line, the prompt suggestion) leave it
 * as it was.
 */
export function foldTurnEvent(live: LiveTurn, ev: TurnEvent): LiveTurn {
  switch (ev.type) {
    case "text_delta":
      return { ...live, retry: null, text: live.text + ev.text };
    case "tool_call":
      return {
        ...live,
        retry: null,
        tools: [...live.tools, { id: ev.id, name: ev.name, summary: toolSummary(ev.name, ev.input), ok: null, children: [], textAt: live.text.length, ...editInput(ev.name, ev.input), waitIn: waitInput(ev.input) }],
      };
    case "tool_result": {
      const tools = cloneRows(live.tools);
      const row = findTool(tools, ev.tool_use_id);
      if (row) {
        row.ok = !ev.is_error;
        row.waitOut = ev.is_error ? null : ev.content.slice(0, 400);
        const sent = sentFrom(row.name, ev.content, ev.is_error);
        if (sent) row.sent = sent;
        Object.assign(row, gsOut(row.name, ev.content, ev.is_error));
      }
      return { ...live, retry: null, tools };
    }
    case "tool_denied": {
      const tools = cloneRows(live.tools);
      const row = findTool(tools, ev.tool_use_id);
      if (row) row.ok = false;
      return { ...live, retry: null, tools };
    }
    case "retry": {
      // Item 474: the Mac's rules (`applyRetry`) — replaced in place, and a
      // line already "stopping" is left alone.
      const segs: { kind: string }[] = live.retry ? [{ ...live.retry }] : [];
      if (!applyRetry(segs, ev)) return live;
      return { ...live, retry: segs[0] as unknown as RetrySegment };
    }
    case "compacted":
      return { ...live, compacted: true };
    case "message_delivered":
      // Item 1311: his message, taken mid-reply — where the model read it (after the words and calls so far).
      if (typeof ev.text !== "string" || !ev.text.trim()) return live;
      return { ...live, joined: [...(live.joined ?? []), { text: ev.text, textAt: live.text.length, tools: live.tools.length }] };
    case "subagent": {
      const tools = cloneRows(live.tools);
      const parent = findTool(tools, ev.parent_tool_use_id);
      if (!parent) return live;
      const inner = foldTurnEvent({ text: "", tools: parent.children, compacted: false }, ev.event);
      parent.children = inner.tools;
      return { ...live, tools };
    }
    default:
      return live;
  }
}

// ---- the transcript ---------------------------------------------------------

/** One text block of a reply as the phone draws it: where it lives in the
 *  log (the event and its block, which the per-block menu acts on), what
 *  it says now, and whether it is out of the context. */
export interface TextPart {
  index: number;
  block: number;
  text: string;
  removed: boolean;
  edited: boolean;
}

/** One piece of a reply in the order it happened (300 A2): its words and
 *  its calls interleave as the Mac draws them, a run of calls one box. */
export type Seg = { kind: "text"; part: TextPart } | { kind: "tools"; tools: ToolRow[] };

/** Append `seg` to `seq`, a run of calls joining the run before it. */
function pushSeg(seq: Seg[], seg: Seg): void {
  const last = seq[seq.length - 1];
  if (seg.kind === "tools" && last?.kind === "tools") last.tools.push(...seg.tools);
  else seq.push(seg.kind === "tools" ? { kind: "tools", tools: [...seg.tools] } : seg);
}

/** The live turn in order (300 A2): text up to each call, the call, the
 *  rest — each call's `textAt` says where it came. */
export function liveSegments(live: LiveTurn): ({ kind: "text"; text: string } | { kind: "tools"; tools: ToolRow[] })[] {
  const out: ({ kind: "text"; text: string } | { kind: "tools"; tools: ToolRow[] })[] = [];
  let at = 0;
  for (const t of live.tools) {
    const cut = Math.min(Math.max(t.textAt ?? at, at), live.text.length);
    const words = live.text.slice(at, cut);
    if (words.trim()) out.push({ kind: "text", text: words });
    at = cut;
    const last = out[out.length - 1];
    if (last?.kind === "tools") last.tools.push(t);
    else out.push({ kind: "tools", tools: [t] });
  }
  const rest = live.text.slice(at);
  if (rest.trim()) out.push({ kind: "text", text: rest });
  return out;
}

export type Row =
  | {
      kind: "user";
      text: string;
      at: string;
      /** The event's index in the log — what an action names. */
      index: number;
      removed: boolean;
      edited: boolean;
      /** Photos sent with it. */
      images: number;
      /** Item 1352 issue 4: the photos themselves (the log keeps their bytes), for thumbnails in his bubble. */
      pics?: ImageInput[];
      /** Item 515: his words, the note for the CLI taken out (`text` keeps
       *  it, for an edit to put back). */
      said: string;
      /** The files the note names (and documents sent with it), by name. */
      files: string[];
    }
  | {
      kind: "assistant";
      model: string;
      /** The text still in the context, joined. */
      text: string;
      tools: ToolRow[];
      at: string;
      /** Every reply event this row joins, in order. */
      indexes: number[];
      parts: TextPart[];
      /** Every event of the row is out of the context. */
      removed: boolean;
      /** Its words and calls in the order they happened (300 A2). */
      seq: Seg[];
    }
  | { kind: "note"; text: string; at: string };

/**
 * The edit and removal markers over the live events — the desktop's
 * `editTexts`, `blockEdits`, `elideFlags` and `blockElisions` (edit.ts),
 * restated here because edit.ts pulls in the desktop's state module,
 * which the phone's bundle must not carry. Same rules: live markers only,
 * the last word on an index wins; an `edit` of a reply with no `block`
 * names its first text block (or one past the last when it has none).
 */
export interface Markers {
  userText: Map<number, string>;
  blockText: Map<number, Map<number, string>>;
  removed: Set<number>;
  blocksGone: Map<number, Set<number>>;
}

export function markers(events: SessionEvent[], live = liveFlags(events)): Markers {
  const m: Markers = { userText: new Map(), blockText: new Map(), removed: new Set(), blocksGone: new Map() };
  events.forEach((e, i) => {
    if (!live[i]) return;
    if (e.event === "edit") {
      const t = events[e.target];
      if (t?.event === "user_message") m.userText.set(e.target, e.text);
      else if (t?.event === "assistant_message") {
        let block = e.block;
        if (block == null) {
          const first = t.blocks.findIndex((b) => b.type === "text");
          block = first >= 0 ? first : t.blocks.length;
        }
        const map = m.blockText.get(e.target) ?? new Map<number, string>();
        map.set(block, e.text);
        m.blockText.set(e.target, map);
      }
    } else if (e.event === "elide" || e.event === "unelide") {
      const on = e.event === "elide";
      if (e.block != null) {
        const t = e.targets[0];
        if (t == null) return;
        const set = m.blocksGone.get(t) ?? new Set<number>();
        if (on) set.add(e.block);
        else set.delete(e.block);
        m.blocksGone.set(t, set);
      } else {
        for (const t of e.targets) {
          if (on) m.removed.add(t);
          else m.removed.delete(t);
        }
      }
    }
  });
  return m;
}

/**
 * Which events are live after the log's rewind markers: a `rewind` at
 * index `i` with `to` supersedes `[to, i)`; an `unrewind` of `i` lifts it.
 * The desktop's `liveFlags` in full; this is its shape without the elide
 * and edit markers, which the phone draws through.
 */
export function liveFlags(events: SessionEvent[]): boolean[] {
  const live = events.map(() => true);
  const rewinds: { at: number; to: number }[] = [];
  events.forEach((e, i) => {
    if (e.event === "rewind") {
      rewinds.push({ at: i, to: e.to });
      for (let k = e.to; k < i; k++) live[k] = false;
      live[i] = false;
    } else if (e.event === "unrewind") {
      const r = rewinds.find((x) => x.at === e.of);
      if (r) for (let k = r.to; k < r.at; k++) live[k] = true;
      live[i] = false;
    }
  });
  return live;
}

/** The transcript as the phone draws it: one row per turn, tool calls as
 *  lines under the reply that made them, results matched by id. */
export function transcriptRows(events: SessionEvent[], skip?: ReadonlySet<number>): Row[] {
  const live = liveFlags(events);
  const mk = markers(events, live);
  const rows: Row[] = [];
  const byTool = new Map<string, ToolRow>();
  events.forEach((e, i) => {
    if (!live[i]) return;
    // Item 1316 (1): entries a running turn's live reply already draws (`remote/midTurnRead.ts` `drawnLive`) are not
    // drawn from the log too; every other row keeps the full log's indexes.
    if (skip?.has(i)) return;
    switch (e.event) {
      case "user_message": {
        const edit = mk.userText.get(i);
        rows.push({
          kind: "user",
          text: edit ?? e.text,
          at: e.at,
          index: i,
          removed: mk.removed.has(i),
          edited: edit !== undefined,
          images: e.images?.length ?? 0,
          pics: e.images ?? [],
          said: splitAttachNote(edit ?? e.text).said,
          files: [...(e.documents ?? []).map((d) => d.name), ...splitAttachNote(edit ?? e.text).files.map((f) => f.name)],
        });
        break;
      }
      case "assistant_message": {
        const parts: TextPart[] = [];
        const tools: ToolRow[] = [];
        const seq: Seg[] = [];
        const edits = mk.blockText.get(i);
        const gone = mk.blocksGone.get(i);
        const whole = mk.removed.has(i);
        // A council turn's seat answers and record (`<council-seat …>`,
        // `<council>`) fold on the Mac; the phone drew them as raw text and
        // JSON (246 wave 2 page walk). They leave the reply; a note row
        // after it says how many seats answered.
        let seats = 0;
        e.blocks.forEach((b, n) => {
          const sub = b.type === "text" && !whole ? parseSubagentBlock(b.text) : null;
          if (b.type === "text" && isCouncilBlock(b.text)) {
            if (b.text.startsWith("<council-seat ")) seats += 1;
          } else if (sub) {
            // A subagent's steps fold under the Agent call that spawned it
            // (300 A1; the desktop's Transcript does the same): never prose.
            const parent = byTool.get(sub.parent);
            if (parent) parent.steps = parent.steps ? `${parent.steps}\n${sub.body}` : sub.body;
            else {
              const row: ToolRow = { id: `sub:${i}.${n}`, name: "Agent", summary: "a subagent's steps", ok: true, children: [], index: i, block: n, removed: !!gone?.has(n), steps: sub.body };
              tools.push(row);
              pushSeg(seq, { kind: "tools", tools: [row] });
            }
          } else if (b.type === "text") {
            const edit = edits?.get(n);
            const part: TextPart = { index: i, block: n, text: edit ?? b.text, removed: whole || !!gone?.has(n), edited: edit !== undefined };
            parts.push(part);
            pushSeg(seq, { kind: "text", part });
          } else if (b.type === "tool_use") {
            const row: ToolRow = {
              id: b.id,
              name: b.name,
              summary: toolSummary(b.name, b.input),
              ok: null,
              children: [],
              index: i,
              block: n,
              removed: whole || !!gone?.has(n),
              ...editInput(b.name, b.input),
            };
            tools.push(row);
            pushSeg(seq, { kind: "tools", tools: [row] });
            byTool.set(b.id, row);
          }
        });
        // An edit that names one past the last block adds text to a reply
        // that had none (`blockEdits`' rule).
        const extra = edits?.get(e.blocks.length);
        if (extra !== undefined) {
          const part: TextPart = { index: i, block: e.blocks.length, text: extra, removed: whole, edited: true };
          parts.push(part);
          pushSeg(seq, { kind: "text", part });
        }
        const said = parts.filter((p) => !p.removed && p.text).map((p) => p.text);
        // Consecutive replies with no user turn between draw as one (the
        // desktop's backlog 121): the blocks join the row above.
        const last = rows[rows.length - 1];
        if (last && last.kind === "assistant") {
          last.text = [last.text, ...said].filter(Boolean).join("\n\n");
          last.tools.push(...tools);
          last.parts.push(...parts);
          for (const s of seq) pushSeg(last.seq, s);
          last.indexes.push(i);
          last.removed = last.removed && whole;
          last.at = e.at;
        } else {
          rows.push({ kind: "assistant", model: e.model, text: said.join("\n\n"), tools, at: e.at, indexes: [i], parts, removed: whole, seq });
        }
        if (seats > 0) rows.push({ kind: "note", text: `council — ${seats} ${seats === 1 ? "seat" : "seats"} answered; their answers fold on the Mac`, at: e.at });
        break;
      }
      case "tool_result": {
        const row = byTool.get(e.tool_use_id);
        if (row) {
          row.ok = !e.is_error;
          const sent = sentFrom(row.name, e.content, !!e.is_error);
          if (sent) row.sent = sent;
          Object.assign(row, gsOut(row.name, e.content, !!e.is_error));
        }
        break;
      }
      case "compaction":
        rows.push({ kind: "note", text: "compacted — earlier turns are summarised for the model", at: e.at });
        break;
      default:
        break;
    }
  });
  return rows;
}

// ---- the message menu (wave 1) ------------------------------------------------

/** The next live user message after `index`, or the log's length — where
 *  a rewind or a fork "after this reply" lands. */
export function nextUserIndex(events: SessionEvent[], index: number): number {
  const live = liveFlags(events);
  for (let i = index + 1; i < events.length; i++) if (live[i] && events[i].event === "user_message") return i;
  return events.length;
}

/**
 * Where "Rewind here" and "Fork here" point for a row, on the desktop's
 * terms (`rewind_to` and `fork_session` both take a user turn's index):
 * on his message, that message — a rewind drops it and everything after,
 * back into the box; a fork starts a chat that ends just before it. On a
 * reply, the next message of his — the reply is kept, what follows goes.
 * `null` where there is nothing after to drop (the last reply).
 */
export function rowTarget(events: SessionEvent[], row: Row): { rewind: number | null; fork: number | null } {
  if (row.kind === "user") return { rewind: row.index, fork: row.index };
  if (row.kind === "assistant") {
    const after = nextUserIndex(events, row.indexes[row.indexes.length - 1]);
    return { rewind: after < events.length ? after : null, fork: after };
  }
  return { rewind: null, fork: null };
}

/** The actions a whole row's Remove or Restore sends: one per event the
 *  row joins — a joined reply is several events. */
export function rowRemoval(row: Row, restore: boolean): ChatAction[] {
  const op = restore ? "restore" : "remove";
  if (row.kind === "user") return [{ op, index: row.index }];
  if (row.kind === "assistant") return row.indexes.map((index) => ({ op, index }));
  return [];
}

/**
 * An action with its aim from `events`, the list its index was read from
 * (backlog 364): edit, remove and restore name a message or a reply; rewind
 * and fork his message only. Unchanged when the turn has no aim there.
 */
export function aimAction(events: readonly SessionEvent[], a: ChatAction): ChatAction {
  switch (a.op) {
    case "edit":
    case "remove":
    case "restore":
    case "remove_block":
    case "restore_block": {
      const aim = aimOf(events, a.index);
      return aim ? { ...a, ...aim } : a;
    }
    case "rewind":
    case "fork": {
      const aim = aimOf(events, a.op === "rewind" ? a.to : a.upto);
      return aim && aim.nth === undefined ? { ...a, at: aim.at } : a;
    }
    default:
      return a;
  }
}

/** The edit a menu's Save or Send makes; `block` for a reply's text block. */
export function editAction(index: number, text: string, mode: EditMode, block: number | null = null): ChatAction {
  return { op: "edit", index, text, mode, block };
}

// ---- photos (wave 1) -----------------------------------------------------------

/** The long edge a photo is scaled to before it is sent: the size the
 *  model reads at full detail, and a body the listener takes (an iPhone
 *  photo is 3–5 MB, base64 a third more). */
export const PHOTO_EDGE = 1568;

/** The size a `w` × `h` photo is drawn at: at most `edge` on the long side,
 *  never scaled up, whole pixels. */
export function fitSize(w: number, h: number, edge = PHOTO_EDGE): { w: number; h: number } {
  if (w <= 0 || h <= 0) return { w: 0, h: 0 };
  const k = Math.min(1, edge / Math.max(w, h));
  return { w: Math.max(1, Math.round(w * k)), h: Math.max(1, Math.round(h * k)) };
}

/** `data:image/jpeg;base64,AAAA` → the wire's `ImageInput`. */
export function imageFromDataUrl(url: string): ImageInput | null {
  const m = /^data:(image\/[a-z0-9.+-]+);base64,(.+)$/i.exec(url);
  return m ? { media_type: m[1].toLowerCase(), data: m[2] } : null;
}

// ---- usage (wave 1) -------------------------------------------------------------

/** The drawer's plan line: "5-hour 42% · resets 4:10 AM · week 61%". */
export function usageLine(u: Usage | null): string {
  const p = u?.plan;
  if (!p) return "";
  const parts: string[] = [];
  if (p.five_hour != null) {
    parts.push(`5-hour ${Math.round(p.five_hour)}%`);
    const at = p.five_hour_resets_at ? new Date(p.five_hour_resets_at) : null;
    if (at && !Number.isNaN(at.getTime())) parts.push(`resets ${at.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" })}`);
  }
  if (p.seven_day != null) parts.push(`week ${Math.round(p.seven_day)}%`);
  if (parts.length > 0 && p.stale) parts.push("an old reading");
  return parts.join(" · ");
}

/** How long since `at` (unix ms or an ISO time), for the running sheet:
 *  "just now", "4 min", "2 h 5 min"; "" when unknown. */
export function sinceText(at: number | string | null, now = new Date()): string {
  if (at == null) return "";
  const t = typeof at === "number" ? at : new Date(at).getTime();
  if (Number.isNaN(t)) return "";
  const mins = Math.floor((now.getTime() - t) / 60000);
  if (mins < 1) return "just now";
  if (mins < 60) return `${mins} min`;
  const h = Math.floor(mins / 60);
  return mins % 60 ? `${h} h ${mins % 60} min` : `${h} h`;
}

// ---- the queue ------------------------------------------------------------

/** A message typed while the Mac was unreachable or busy, waiting. */
export interface Queued {
  id: string;
  chat: string | null;
  text: string;
  at: string;
  /** The chat's project when the Mac had another open (blocker 665). */
  project?: string | null;
  /** The host whose chat it is (wave 3); absent (held before wave 3) is
   *  the Mac's. It is only ever sent to that host. */
  host?: "mac" | "away";
  /** The nonce its first try carried (wave 4 C1), so the held copy's
   *  send is recognised if that try reached the host after all. Absent
   *  (held before wave 4): the id stands in. */
  nonce?: string;
  /** Item 300 (A30): the host refused it — the plain sentence why. It
   *  waits for his Retry and is not tried again on its own. */
  failed?: string;
}

export function loadQueue(): Queued[] {
  try {
    const raw = localStorage.getItem(QUEUE_KEY);
    if (!raw) return [];
    const v: unknown = JSON.parse(raw);
    if (!Array.isArray(v)) return [];
    return v.filter(
      (q): q is Queued =>
        q !== null &&
        typeof q === "object" &&
        typeof (q as Queued).id === "string" &&
        typeof (q as Queued).text === "string" &&
        (q as Queued).text.trim() !== "",
    );
  } catch {
    return [];
  }
}

export function saveQueue(queue: Queued[]): void {
  try {
    if (queue.length === 0) localStorage.removeItem(QUEUE_KEY);
    else localStorage.setItem(QUEUE_KEY, JSON.stringify(queue));
  } catch {
    // Storage off: the queue lives for this page load only.
  }
}

let seq = 0;
export function newQueued(
  chat: string | null,
  text: string,
  now = new Date(),
  project: string | null = null,
  host: "mac" | "away" | null = null,
  nonce: string | null = null,
): Queued {
  seq += 1;
  const q: Queued = { id: `${now.getTime().toString(36)}-${seq}`, chat, text, at: now.toISOString() };
  if (project) q.project = project;
  if (host) q.host = host;
  q.nonce = nonce ?? newNonce();
  return q;
}

// ---- the cards --------------------------------------------------------------

/** The card a prompt draws, by the tool the CLI paused on. */
export function cardKind(req: ApprovalRequest): "question" | "plan" | "playwright" | "stuck" | "secret" | "drive" | "call" {
  if (req.name === "AskUserQuestion") return "question";
  // Item 872 step 5: Home asks him to take the page — only the Mac can.
  if (isDriveRequest(req.name)) return "drive";
  // Item 766: the chat asks for a secret — typed on the card, never in the chat.
  if (isSecretRequest(req.name)) return "secret";
  // Item 784: the runaway guard paused a run — Continue or Stop.
  if (isStuck(req.name)) return "stuck";
  // Playwright, Claude's own browser (backlog 367): the desktop's card,
  // here too — the phone renders questions, so it renders this.
  if (isPlaywright(req.name)) return "playwright";
  if (req.name === "ExitPlanMode") return "plan";
  return "call";
}

/**
 * The question form's answer: the input plus `answers`, question text →
 * the chosen labels joined with ", " and "Other" as typed — the shape
 * `ApprovalPrompt.svelte`'s `answerQuestions` sends.
 */
export function questionAnswer(
  input: unknown,
  picks: Record<number, string[]>,
  others: Record<number, string>,
  notes: Record<number, Record<string, string>> = {},
): unknown {
  const qs = (input as { questions?: { question: string }[] } | null)?.questions ?? [];
  const answers: Record<string, string> = {};
  qs.forEach((q, i) => {
    // Item 712: a picked option carries his comment, `Label (note: …)`, as the desktop's `withNote`.
    const chosen = (picks[i] ?? []).map((l) => {
      const n = (notes[i]?.[l] ?? "").replace(/\s+/g, " ").trim();
      return n ? `${l} (note: ${n})` : l;
    });
    const other = (others[i] ?? "").trim();
    if (other) chosen.push(other);
    answers[q.question] = chosen.join(", ");
  });
  return { ...(input as object), answers };
}

/** The plan card's "keep planning" reason, the desktop's own words. */
export const KEEP_PLANNING = "keep planning: the user wants changes to the plan";

/** Item 1042: a stream that has said nothing this long is dead — the host
 *  sends a comment every 15 s, so this is two missed heartbeats and slack.
 *  iOS can freeze the page with its stream open and never end it. */
export const STREAM_SILENT_MS = 40_000;

/** Item 1042: whether the event stream needs opening again — none is open,
 *  or the open one has been silent past `STREAM_SILENT_MS`. */
export function streamDead(open: boolean, lastBytesAt: number, now: number): boolean {
  return !open || now - lastBytesAt > STREAM_SILENT_MS;
}

/** The reconnect wait after `n` failures: 1 s, 2 s, 4 s, … capped at 15 s. */
export function backoffMs(n: number): number {
  return Math.min(15000, 1000 * 2 ** Math.max(0, Math.min(n, 4)));
}

/** Item 1172: a send's 202 — its status, and the chat it went into when
 *  the host put it into another (`{"status":"sent","chat":"<copy id>"}`:
 *  Away's copy of a Mac chat). `chat` is null when the body names none, or
 *  names the chat the send was for. */
export interface SendReply {
  status: "sent" | "queued";
  chat: string | null;
}

export function sendReply(body: string, sentTo: string | null = null): SendReply {
  let chat: string | null = null;
  try {
    const v = JSON.parse(body) as { chat?: unknown };
    if (v && typeof v.chat === "string" && v.chat !== "" && v.chat !== sentTo) chat = v.chat;
  } catch {
    // No body, or not JSON: the chat sent to.
  }
  return { status: parseSendReply(body), chat };
}

/** The 202's body: `{"status":"queued"}` or `{"status":"sent"}`; a bare or
 *  unreadable body (a listener from before backlog 132) reads as sent. */
export function parseSendReply(body: string): "sent" | "queued" {
  try {
    const v = JSON.parse(body) as { status?: unknown };
    return v && v.status === "queued" ? "queued" : "sent";
  } catch {
    return "sent";
  }
}

// ---- drafts (item 246; practices §7) ----------------------------------------

/**
 * The composer's text per chat, kept in localStorage as he types, so a
 * reload, a tab the phone evicted, or a switch to another chat never loses
 * it, and a draft typed for one chat is never sent to another. The key is
 * the chat's id, or `new:<project>` for a chat not yet started.
 */
export function draftKey(chat: string | null, project: string | null): string {
  return chat ?? `new:${project ?? ""}`;
}

function readDrafts(): Record<string, string> {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(DRAFTS_KEY) ?? "{}");
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, string>) : {};
  } catch {
    return {};
  }
}

export function loadDraft(key: string): string {
  const v = readDrafts()[key];
  return typeof v === "string" ? v : "";
}

/** An empty text removes the key rather than keeping a blank. */
export function saveDraft(key: string, text: string): boolean {
  const all = readDrafts();
  const words = text.trim() !== "";
  if (words) all[key] = text;
  else delete all[key];
  try {
    if (Object.keys(all).length === 0) localStorage.removeItem(DRAFTS_KEY);
    else localStorage.setItem(DRAFTS_KEY, JSON.stringify(all));
    return keptDraft(`chat:${key}`, true, words);
  } catch {
    // Storage off: the draft lives in the page's state only.
    return keptDraft(`chat:${key}`, false, words);
  }
}

/** A time for a row or a message, 12-hour: "4:05 PM" today, "Yesterday",
 *  a weekday within the week, else "Sep 21". */
export function shortWhen(iso: string, now = new Date()): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  if (d.toDateString() === now.toDateString()) return d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
  const y = new Date(now);
  y.setDate(now.getDate() - 1);
  if (d.toDateString() === y.toDateString()) return "Yesterday";
  const days = (now.getTime() - d.getTime()) / 86400000;
  if (days < 7 && days > 0) return d.toLocaleDateString("en-US", { weekday: "long" });
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

// ---- wave 3 B2: the missing buttons, the limit card, speak the reply --------

/** A clock time for him, 12-hour (practices §4): "3:10 AM"; another day's
 *  gets its date ("Oct 1, 3:10 AM"). */
export function clock12(ms: number, nowMs: number = Date.now()): string {
  const d = new Date(ms);
  const hm = d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
  return d.toDateString() === new Date(nowMs).toDateString() ? hm : `${d.toLocaleDateString("en-US", { month: "short", day: "numeric" })}, ${hm}`;
}

/** `limit_pause.resets_at` as unix ms, whatever form it came in; null
 *  when unknown or unreadable. Under 10^12 is seconds (the CLI's number). */
export function resetMs(at: number | string | null | undefined): number | null {
  if (at == null || at === "") return null;
  if (typeof at === "number") return Number.isFinite(at) && at > 0 ? (at < 1e12 ? at * 1000 : at) : null;
  const n = Number(at);
  if (Number.isFinite(n) && /^\d+(\.\d+)?$/.test(at.trim())) return resetMs(n);
  const t = Date.parse(at);
  return Number.isNaN(t) ? null : t;
}

/** Item 1294c: the wire's pause as the Mac's card reads it (`lib/limit`'s `LimitPause`). The ring fills from the
 *  Mac's own pause time; only from a host before `paused_at` does it fall back to `seenAt` (when this page first
 *  saw the pause). */
export function phoneLimitPause(p: LimitPauseWire, seenAt: number): import("../lib/limit").LimitPause {
  return {
    session: p.chat,
    resetsAtMs: resetMs(p.resets_at),
    window: p.window ?? null,
    text: p.text ?? "",
    subagents: Array.isArray(p.subagents) ? p.subagents.filter((x): x is string => typeof x === "string") : [],
    agents: Array.isArray(p.agents) ? stoppedAgentsOf(p.agents) : [],
    hitAtMs: resetMs(p.paused_at) ?? seenAt,
    ...(resetMs(p.moved_from) != null ? { movedFromMs: resetMs(p.moved_from) } : {}),
  };
}

/** The full review's nit 5: the words an aside's limit Continue sends, as the phone shows them before the Mac's own
 *  start arrives — the Mac's `resumeMessage` of the same pause, stopped agents' ids included. */
export function asideContinueWords(p: LimitPauseWire): string {
  return resumeMessage(phoneLimitPause(p, 0));
}

/** The margin after the reset before a resume may go — the desktop's
 *  `RESUME_MARGIN_MS` (limit.ts): the clocks are two. */
export const RESUME_MARGIN_MS = 30_000;

/** The limit card on the phone (item 164): what it says and what its
 *  button says. `early`: the window has not reset yet, so Resume asks
 *  the host to schedule the continue for the reset — the page never
 *  sends anything sooner itself. */
export interface LimitCard {
  label: string;
  button: string;
  early: boolean;
  /** When the resume will go (the reset), ms; null when unknown. */
  at: number | null;
}

export function limitCard(p: LimitPauseWire, nowMs: number = Date.now()): LimitCard {
  const which = p.window === "seven_day" ? "weekly" : p.window === "five_hour" ? "5-hour" : "usage";
  const at = resetMs(p.resets_at);
  if (at == null) return { label: `Paused by the ${which} limit`, button: "Continue", early: false, at: null };
  const early = at + RESUME_MARGIN_MS > nowMs;
  const when = clock12(at, nowMs);
  return early
    ? { label: `Paused by the ${which} limit · continues at ${when}`, button: `Continue at ${when}`, early, at }
    : { label: `Paused by the ${which} limit · the window has reset`, button: "Continue", early, at };
}

/** What Resume sends: always the host's own resume, which schedules it
 *  for the reset when early (never a plain message from the page). */
export function resumeAction(): ChatAction {
  return { op: "resume_limit" };
}

/** The chat actions wave B adds buttons for. On the Mac `act` carries
 *  every op; serve names each op it serves in `features` (B1: "truthfully
 *  absent" until it does), so a missing name there greys the button. */
export type ExtraOp = "compact" | "checkpoint" | "budget" | "resume_limit";

export function canOp(state: RemoteState, op: ExtraOp): boolean {
  if (!hasFeature(state, "act")) return false;
  return state.host !== "serve" || hasFeature(state, op);
}

/** The budget hook's ledger as `/api/running.budget` carries it (the
 *  desktop's `TurnBudget`); only the fields the phone reads. */
export interface BudgetLedger {
  budget_pct: number;
  stop_at: number;
  start_pct: number | null;
  latest_pct: number | null;
  resets_at: number | null;
  pending_since_ms?: number | null;
  holds?: number[];
}

/** A call is held at the stop line for his answer — the desktop's
 *  `heldNow` (budget.ts): the pending mark, and a hold not yet past. */
export function budgetHeld(b: unknown, nowMs: number = Date.now()): BudgetLedger | null {
  if (!b || typeof b !== "object") return null;
  const l = b as BudgetLedger;
  if (!l.pending_since_ms) return null;
  const holds = Array.isArray(l.holds) ? l.holds : [];
  return holds.length === 0 || holds.some((d) => d > nowMs) ? l : null;
}

/** The Mac's stop card in words, 12-hour (backlog 189). */
export function budgetCard(l: BudgetLedger, nowMs: number = Date.now()): { title: string; detail: string } {
  const spent = l.start_pct != null && l.latest_pct != null ? Math.max(0, l.latest_pct - l.start_pct) : null;
  const detail = [
    l.latest_pct == null ? "" : `the window is at ${l.latest_pct}%`,
    spent == null ? "" : `this message has spent ${spent}% of its ${l.budget_pct}%`,
    l.resets_at ? `it resets at ${clock12(l.resets_at * 1000, nowMs)}` : "",
  ]
    .filter(Boolean)
    .join(" · ");
  return { title: `Stopped at ${l.stop_at}% of the 5-hour window`, detail };
}

/** The budget card's three answers, as the Mac's card sends them. */
export function budgetAction(decision: "continue" | "wrap" | "stop"): ChatAction {
  return { op: "budget", decision, text: null };
}

export function checkpointAction(index: number): ChatAction {
  return { op: "checkpoint", index };
}

/** What a code block becomes when spoken — `split.rs`'s `CODE_ON_SCREEN`. */
export const CODE_ON_SCREEN = "I've put the code on screen.";

/** The text "Speak it" reads aloud: the last reply's prose as it stands in
 *  the context (removed parts left out, edits in), every fenced code block
 *  replaced by `CODE_ON_SCREEN` — once per reply, as `split.rs` does.
 *  Null when the chat ends without a reply to speak (his message last). */
export function speakText(events: SessionEvent[]): string | null {
  const rows = transcriptRows(events);
  let last: Row | null = null;
  for (let i = rows.length - 1; i >= 0; i--) {
    const r = rows[i];
    if (r.kind === "note") continue;
    last = r;
    break;
  }
  if (!last || last.kind !== "assistant") return null;
  const raw = last.parts
    .filter((p) => !p.removed && p.text)
    .map((p) => p.text)
    .join("\n\n");
  const out: string[] = [];
  let fence = false;
  let saidCode = false;
  for (const line of raw.split("\n")) {
    if (/^\s*(```|~~~)/.test(line)) {
      if (!fence && !saidCode) {
        out.push(CODE_ON_SCREEN);
        saidCode = true;
      }
      fence = !fence;
      continue;
    }
    if (!fence) out.push(line);
  }
  const text = out.join("\n").replace(/\n{3,}/g, "\n\n").trim();
  return text ? text : null;
}

/** `claude-opus-5-5` → `opus 5.5` (the desktop's `shortModel`). */
export function shortModel(m: string | undefined | null): string {
  if (!m) return "";
  const x = /^claude-([a-z]+)-(\d+)-(\d+)/.exec(m);
  return x ? `${x[1]} ${x[2]}.${x[3]}` : m;
}

/**
 * Item 1014: the composer's model pill. `shortModel`'s "haiku 5.5"; `tight` (Aside and Stop share its 390-pt row
 * while a turn runs — measured: 99 px left for it) keeps the family alone, "haiku", so it is never cut to
 * "claude-hai". The Model sheet and the pill's label keep the whole name.
 */
export function pillText(model: string, tight: boolean): string {
  const s = shortModel(model);
  return tight ? s.replace(/ \d+(?:\.\d+)*$/, "").split(/[\s/]/)[0] : s;
}

/** The line under a reply (as the Mac's model header and footer say it):
 *  "opus 5.5 · 1.2k tokens · $0.04". The figure is what the reply added
 *  to the context (`turnSizes`), else its output; the cost when recorded.
 *  "" for a reply with nothing recorded. */
export function replyLine(events: SessionEvent[], row: Row, sizes: (TurnSize | null)[]): string {
  if (row.kind !== "assistant") return "";
  let tokens = 0;
  let sized = false;
  let out = 0;
  let cost: number | null = null;
  for (const i of row.indexes) {
    const e = events[i];
    if (!e || e.event !== "assistant_message") continue;
    const s = sizes[i];
    if (s) {
      tokens += s.tokens;
      sized = true;
    }
    out += e.usage?.output_tokens ?? 0;
    if (typeof e.cost === "number") cost = (cost ?? 0) + e.cost;
  }
  // Blocker 2694: the turn's helpers — their dollars in the cost, their count after it.
  const helpers = helpersAfter(events, Math.max(...row.indexes));
  const all = withHelpers(cost, helpers);
  const parts = [shortModel(row.model)];
  if (sized) parts.push(`${fmtTokens(tokens)} tokens`);
  else if (out > 0) parts.push(`${out.toLocaleString("en-US")} out`);
  if (all != null) parts.push(all > 0 && all < 0.01 ? `$${all.toFixed(4)}` : `$${all.toFixed(2)}`);
  const n = helperSum(helpers)?.runs ?? 0;
  if (n > 0) parts.push(`${n} helper${n === 1 ? "" : "s"}`);
  return parts.filter(Boolean).join(" · ");
}

/** Item 1331: the note under a phone reply on how it ended — the Mac footer's own words (`footerStopNote`):
 *  "cut off · <why>", "stopped · <error>", the classifier's line, "stopped before a reply". Read from the reply's
 *  last recorded stop reason; null for a normal end, a reply still running, and Nightloom's stand-in (its text
 *  already says why, as on the Mac). */
export function replyStop(events: SessionEvent[], row: Row): string | null {
  if (row.kind !== "assistant") return null;
  let reason: string | null | undefined;
  const texts: string[] = [];
  for (const i of row.indexes) {
    const e = events[i];
    if (!e || e.event !== "assistant_message") continue;
    reason = e.stop_reason;
    for (const b of e.blocks ?? []) if (b.type === "text" && typeof b.text === "string") texts.push(b.text);
  }
  return footerStopNote(reason, isStandIn(texts, reason));
}

/** Every event's size (`tokens.ts`), for `replyLine`. */
export function replySizes(events: SessionEvent[]): (TurnSize | null)[] {
  return turnSizes(events, liveFlags(events));
}

/** The log index "Checkpoint here" names for a message (the Mac's
 *  `setCheckpoint(index)`: a fork starts after the exchange it belongs
 *  to): his message's own index, a reply's last event. Null on a note. */
export function rowCheckpoint(row: Row): number | null {
  if (row.kind === "user") return row.index;
  if (row.kind === "assistant") return row.indexes.length > 0 ? row.indexes[row.indexes.length - 1] : null;
  return null;
}
