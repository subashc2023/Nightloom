/**
 * What a transcript draws (item 674, 2026-11-12): `Transcript.svelte` reads
 * its chat through one `TranscriptSource` — the open chat's (`chatSource`),
 * a pane's chat (`paneSource`, read-only), or an aside thread
 * (`AsideTranscript.svelte` builds it from `asideTranscript.ts`). The
 * component itself is the same for all three; what differs is said here,
 * once: where the events and the live turn come from, which per-message
 * actions exist (an absent action is a control not drawn), where folds,
 * scroll place and the Reply quote are kept.
 *
 * A feature added to the transcript therefore reaches every source unless
 * it is guarded by `kind` — and `transcriptFeatures.ts` lists every such
 * guard with its reason, checked by a test.
 */
import type { AsideQuote } from "./asideQuote";
import { app, chatAgentSession, openChatKey, paneChat, resumeAfterLimit, resumes, type Segment } from "./state.svelte";
import { pauseLabel, resetLabel, resumeDelayMs, type LimitPause } from "./limit";
import type { AsideNote } from "./asideTranscript";
import { scrollKey } from "./scroll.svelte";
import { modelIdFor } from "./changeCost";
import { modelSeen } from "./modelSeen.svelte";
import type { ApprovalRequest, Attachment, SessionEvent } from "./types";
import type { TurnSize } from "./tokens";
import type { ReplyUsageView } from "./replyUsage";
import type { Ask } from "./askTag";

export interface TranscriptActions {
  /** Rewind to the user turn at `index`. False: nothing was rewound. */
  rewind?: (index: number) => boolean | void | Promise<boolean | void>;
  /** The edit box's Send: ask `text` (with `chips`) in place of turn
   *  `index`. Absent with `forkEdit` absent: no Edit on his messages. */
  askEdited?: (index: number, text: string, chips: Attachment[]) => boolean | void | Promise<boolean | void>;
  /** Answer the turn that ends in reply `index` again. */
  retry?: (index: number) => void | Promise<void>;
  /** Item 859: send his pick on a reply's question box as his next message here (an aside's follow-up).
   *  The open chat's transcript sends its own; absent: no option sends (a pane). */
  answer?: (text: string) => boolean | void | Promise<boolean | void>;
  /** Item 1056: remove the exchange his message at `index` opens from what later questions carry (an aside's
   *  trash: the chat's "remove from the chat history" on the aside's own thread). Absent: no trash (a pane). */
  removeExchange?: (index: number) => boolean;
  /** Item 1056 (blocker 2392): "Fork helpers from here" on an aside's message — a checkpoint helper the aside
   *  starts later forks from the chat with this aside up to the end of that exchange. Absent: not drawn. */
  forkFrom?: (index: number) => boolean;
}

export interface TranscriptSource {
  kind: "chat" | "pane" | "aside";
  /** `compact`: an aside's card or side panel — no ground, no rail. */
  frame: "full" | "compact";
  /** The chat, for what is the chat's alone (versions, plan use per reply,
   *  keep-warm, the continued-from line); null for an aside. */
  chat: string | null;
  events: SessionEvent[];
  live: { segments: Segment[]; since?: number | null; started?: boolean } | null;
  /** Read by the follow-the-foot effect: changes with every delta. */
  liveVersion: () => unknown;
  approvals: ApprovalRequest[];
  /** The per-message tools are off (a turn runs; a pane, always). */
  locked: boolean;
  /** A turn runs here: an open editor is put away until it ends. */
  busy: boolean;
  /** A pane whose log is not read yet. */
  pending?: boolean;
  scrollKey: string;
  /** Where folds are kept (`keptFolds`): the scope's chat, and a turn's
   *  name in it (`"live"` for the running reply). Null chat: not kept. */
  foldChat: string | null;
  foldTurn?: (turn: number | "live") => string | null;
  /** Whose Run button a reply's shell block is. */
  runFrom: { chat: string | null; aside?: number };
  /** Item 1278b: an aside's batches — its chat and its key (the aside's
   *  `uid`, its folder's name). Absent: none shown (the chat's own come by
   *  `chat`). */
  batchPlace?: { chat: string | null; aside: string };
  /** The send motion's channel (`sendMotion.ts`). */
  channel: "chat" | "aside";
  /** The Reply pill quotes into this draft; undefined: the chat's box. */
  draftKey?: string;
  /** Item 1192: an aside's exchange seq for event `index`, so a picture or file in its bubble opens in the
   *  viewer as the chat's do (read from the aside's turn, not the chat's log). Undefined: the chat's log. */
  attachmentSeq?: (index: number) => number | null;
  /** Whether selected text offers Reply here. */
  reply: boolean;
  /** Claude Code's session, for a tool result's images. */
  cliSession: string | null;
  /** The live reply's model line. Item 903: on Claude Code the model the
   *  CLI's init line named for this turn (null until it does), never the
   *  pick; the API engine's connection model is the one it sends to. */
  liveModel: string | null;
  /** Item 903: the model picked for this turn, as a full id when known —
   *  the header says so when the CLI runs another. */
  livePick?: string | null;
  /** The chat's own actions (fork an edit, save, remove, restore, fork
   *  helpers, versions, attachments as tabs) — the open chat's alone. */
  chatActions: boolean;
  actions: TranscriptActions;
  /** Item 1056: an aside's message whose exchange its helpers fork from now (event index), or null — none picked. */
  forkOwner?: number | null;
  /** An aside's words for the shared editor and tools. */
  words?: {
    rewindTip: string;
    editTip: string;
    sendLabel: string;
    sendTip: string;
    /** Why Send cannot go now, or null. */
    sendBlocked: string | null;
    editLine: string;
    retryTip: string;
  };
  /** Notes under an item (an aside's "stopped here", its error). */
  notes?: Map<number, AsideNote[]>;
  /** Replies with no token figures (a stored aside turn). */
  bare?: Set<number>;
  /** Per event index, the per-turn figure; absent: `turnSizes` of the
   *  events (the chat's and a pane's log). An aside's: `exchangeSizes`. */
  sizes?: (TurnSize | null)[];
  /** Per reply's event index, its share of the plan; absent: the chat's
   *  measured lines (`replyUsage.svelte.ts`, by `chat`). An aside's:
   *  the estimate from its cost (`estimateView`). */
  planUse?: Map<number, ReplyUsageView>;
  /** The messages he sent while an answer runs, drawn as his greyed
   *  bubbles under it (`PendingBubbles`, item 465; an aside's since 674's
   *  follow-up): `key` is the drafts entry whose queue they are. `aside`:
   *  the queue goes when the aside's answer ends — no mid-turn choices,
   *  and `blocked` says why a held one waits (`engine`; ~~`not-open`~~ — item 1274: never whether its chat is open).
   *  Absent: none (a pane). */
  queue?: { key: string; aside?: { busy: boolean; blocked: "engine" | null; joins?: boolean } };
  /** The usage-limit card under the thread (nightshift backlog 164; an
   *  aside's since 674's follow-up): what the plan's limit stopped, when
   *  the window opens, and the one button that goes on then — the chat's
   *  Resume (the turn continues), an aside's Ask again (the question is
   *  asked again in place). Null: no card. */
  limit?: LimitCard | null;
  /** The drop region's key (`data-drop-chat`, item 362; an aside's since
   *  674's follow-up): files dropped on the transcript join this box's
   *  next message — "" the chat's composer, an aside's draft key its box.
   *  Absent: the transcript takes no drop (a pane). */
  dropKey?: string;
  /** A note beside the waiting moon (an aside queued behind a turn). */
  waitNote?: string | null;
  /** Item 1220: an aside's selection pill's Ask aside — a new aside about `quote` (a passage of this aside's own
   *  exchanges) that starts from this aside's context. Absent: the chat's (it opens its own card) or none (a pane). */
  askFrom?: (quote: AsideQuote) => void;
  /** Item 1054: the turn-end question card (TurnAskHost) for a source that is not the open chat — an
   *  aside's. The open chat's card reads the app's own state; absent here: no card. */
  turnAsk?: TurnAskSource;
  /** Item 1192b: the chat whose keep-warm line is drawn under the latest message — an aside's is its chat's (the
   *  aside answers off that cache; its box's switch is the same chat's). Absent: the source's own `chat`. */
  warmChat?: string | null;
  /** Item 1192b: the chat's asides pill (☾ n) over this column, with what a row's click does here — an aside tab
   *  opens that thread's tab. Absent: the chat's own pill, drawn by its AsideLayer. */
  asidesPill?: { onbring: (id: number) => void } | null;
  /** Item 1192d: this aside's uid — its Rewind's Files card (what nothing could put back) is drawn here. Absent: the
   *  chat's own card, drawn in the chat. */
  rewoundAside?: string | null;
  /** Item 1192b: the 85% stop card is drawn here too (an aside tab is a screen he may be on while the chat's call
   *  waits). Absent: the open chat's alone. */
  budgetStop?: boolean;
  /** Item 1297 (#7): Undo on this source's own compaction (a pinned aside's, from its divider and Summary). Absent:
   *  the chat's, by its log (`undoFromDivider`). */
  undoCompact?: (() => void) | null;
  /** Item 1297 (#9): the chat's "not connected" card with Retry (and Open Accounts) is drawn here too — an aside tab
   *  (the card and the side panel sit by the chat, which draws its own). Absent: the chat's alone. */
  connectCard?: boolean;
  /** Item 1192c: the ‹ n/N › of a message asked again in place, for a source whose versions live outside the chat's
   *  log (an aside's exchanges): the place of the message at `index`, and showing version `m`. Absent: the chat's. */
  versionsAt?: (index: number) => { n: number; total: number; show: (m: number) => void } | null;
  /** Item 1192c: the ChatGPT plan-limit line, for a source not the open chat (a ChatGPT chat's aside whose last
   *  exchange that limit stopped). Absent: the chat's own (`codexLimitOf`). */
  planLimit?: string | null;
  /** Item 1192c: an aside's message tools greyed with the chat's reasons on a ChatGPT or Gemini chat (the chat's
   *  `off`): Remove of one exchange (a ChatGPT aside continues its own fork, cut from its end only) and Fork helpers. */
  offWhy?: { remove: string | null; fork: string | null };
}

/** Item 1054 (his words: "why … isnt there an x on the question as soon as it's an Aside"): what an aside
 *  hands the chat's own question card, so the card, its X, "dismissed · show" and Undo are the chat's. */
export interface TurnAskSource {
  /** The key its dismissal is kept under (`asideAskKey`) and its half-typed answer is drawn from. */
  key: string;
  /** The question the thread's last answer ended on, while nothing runs and he has not replied; else null. */
  pending: { ask: Ask; index: number } | null;
  /** Send his answer (and files) as the thread's next message; true when it went. */
  send: (answer: string, files: Attachment[]) => Promise<boolean>;
  /** The line under the card. */
  note: string;
  /** Item 1151: the drafts-store key of the aside's box, where *Add to reply* stages the answer. */
  box?: string;
  /** Item 1205: the thread's last exchange was rewound (or removed) since its question — `pending` is null, and
   *  the reply's box draws its card closed, saying so (the transcript's `data-ask-rewound`). */
  rewound?: boolean;
}

export interface LimitCard {
  pause: LimitPause;
  /** The chip's line (`pauseLabel`). */
  label: string;
  /** Pressed early: the line saying when it goes, with Cancel; else null. */
  scheduled: string | null;
  /** The button's words and tip, and whether it can go now. */
  button: string;
  tip: string;
  can: boolean;
  go: () => void;
  cancel: () => void;
  /** Fullreview (mac-ui #1): the exact message Continue sends (the resume entry's text — a continue-later's is the
   *  chat's continue message, not the limit's). Absent: the pause's limit resume message (`resumeMessage`). */
  sends?: string;
}

/** The open chat's limit card: its turn paused, Resume schedules or goes. */
function chatLimit(id: string | null): LimitCard | null {
  const p = app.limitPause;
  if (!p || p.session !== id || app.busy) return null;
  const now = resumeDelayMs(p) === 0;
  return {
    pause: p,
    label: pauseLabel(p),
    scheduled: app.limitResumeAt !== null ? `will continue at ${resetLabel({ resetsAtMs: app.limitResumeAt })}` : null,
    // Item 1294d: one word everywhere — Continue, as the aside's card and the sent "Continue after the limit" card say.
    button: now ? "Continue" : `Continue at ${resetLabel(p)}`,
    tip: now ? "Continue the turn now" : `Continue the turn when the window resets, at ${resetLabel(p)}`,
    can: !!app.connection,
    go: resumeAfterLimit,
    cancel: resumeAfterLimit,
    // Fullreview (mac-ui #1): what `goResume` sends — the entry's text (a continue-later's continue message).
    ...(resumes[p.session ?? ""]?.text ? { sends: resumes[p.session ?? ""]!.text } : {}),
  };
}

/** The open chat. */
export function chatSource(): TranscriptSource {
  const id = app.activeSessionId;
  return {
    kind: "chat",
    frame: "full",
    chat: id,
    events: app.events,
    live: app.live,
    liveVersion: () => app.liveVersion,
    approvals: app.pendingApprovals,
    locked: app.busy,
    busy: app.busy,
    scrollKey: scrollKey(id),
    foldChat: id,
    runFrom: { chat: id },
    channel: "chat",
    reply: true,
    cliSession: chatAgentSession(app.events) ?? app.agentInit?.session_id ?? null,
    liveModel: app.connection?.engine === "claude-code" ? app.turnModel : (app.connection?.model ?? null),
    livePick: app.connection?.engine === "claude-code" ? modelIdFor(app.draft.agentModel, modelSeen.byAlias) : null,
    chatActions: true,
    actions: {},
    queue: { key: openChatKey() },
    limit: chatLimit(id),
    dropKey: "",
  };
}

/** A chat in a pane that is not the open one: read-only (backlog 159). */
export function paneSource(chat: string): TranscriptSource {
  const v = paneChat(chat);
  const events = v?.events ?? NO_EVENTS;
  return {
    kind: "pane",
    frame: "full",
    chat,
    events,
    live: v?.live ?? null,
    liveVersion: () => [app.liveVersion, app.paneVersion],
    approvals: NO_APPROVALS,
    locked: true,
    busy: false,
    pending: v === null,
    scrollKey: scrollKey(chat),
    foldChat: chat,
    runFrom: { chat },
    channel: "chat",
    reply: false,
    cliSession: chatAgentSession(events),
    liveModel: null,
    chatActions: false,
    actions: {},
  };
}

const NO_EVENTS: SessionEvent[] = [];
const NO_APPROVALS: ApprovalRequest[] = [];
