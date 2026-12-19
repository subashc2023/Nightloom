/**
 * The phone page's handlers in the Mac's window (item 246, wave 1, agent
 * 1B; before it, nightshift backlog 091 Shape B and 132).
 *
 * Everything the phone does to a chat reaches this window as an event from
 * `remote.rs` and runs through the same state function a click here runs —
 * `saveEdit`, `removeTurn`, `rewindTo`, `deleteSession`, `applyDraft` … —
 * so the transcript, the undo stack, the drafts and the sidebar see a phone
 * action exactly as his own. The window answers each call through
 * `remote_done(id, ok, json)` (the general form of `remote_sent`): the
 * reply, or the sentence the phone is shown as a 409.
 *
 * A chat that is not the open one is opened first — in its own project
 * when that is not the open one (`remote.rs` looks the project up) —
 * refused with a sentence while a turn runs in the chat on screen, unless
 * the action is in that same chat (blocker 665's default). Actions that
 * are refused mid-turn on the Mac are refused mid-turn here too, in words.
 *
 * How a refusal is told from success: the state functions report a
 * refusal as a toast (or `app.error`) and leave the log as it was, so a
 * call that changed no log and raised a toast is a refusal, and the
 * toast's words are the phone's sentence.
 */
import { dropPendingChange, hearsOthers, pendingRows, type PendingRow } from "./asideNotes.svelte";
import { asideRecipient } from "./sharedChanges";
import { activeCompact, compactBlock, compactClick, compactShown, compacting, hasAgentSession, undoCompact } from "./compactCc.svelte";
import { contextOf as usageContext } from "./warmWrap";
import { invoke } from "@tauri-apps/api/core";
import { actCap, isCodex, isGemini, isOtherCli, offReason } from "./engineCaps";
import { chatChoice } from "./state/connection.svelte";
import { syncPromptLayers } from "./state/layers.svelte";
import { briefHere } from "./listenHere";
import { emit, listen } from "@tauri-apps/api/event";
import { layout } from "./layout.svelte";
import * as api from "./api";
import { reloadOpen } from "./state/sessions.svelte";
import { pastOf } from "./asideHistory.svelte";
import { phoneAsideCut, phoneAsideEnd, phoneAsideFigures, phoneAsideLimit, type PhoneAsideEnd } from "./asidePhone"; // Items 1201 + 1228: an aside's end (and its calls), for the phone
// Item 1297c: the phone aside's limit card — Continue as the Mac's card does it (item 1290).
import { asideResumeClick, asideResumeOf, continueAsideAfterLimit, resumes } from "./state/resumes.svelte";
import { resumeDelayMs } from "./limit";
import { storeSegs } from "./asides"; // Item 1201: an aside's calls, for the phone's rows
import {
  app,
  applyDraft,
  askAside,
  asideAsking,
  composerAsideThread,
  asidesOf,
  dismissAside,
  followUpAside,
  type Aside,
  type AsideTurn,
  cancelTurn,
  chatKind,
  chatMode,
  chooseLayerVersion,
  compactSession,
  continueChat,
  councilFor,
  deleteSession,
  editContextItems,
  forgetProject,
  liveChats,
  openChatSubagents,
  openSession,
  promptLayersOff,
  refreshNotes,
  refreshProjects,
  refreshSessions,
  remoteNewChat,
  remoteSend,
  removeBlock,
  removeTurn,
  renameProject,
  resolveApproval,
  restoreBlock,
  restoreTurn,
  resumeAfterLimit,
  rewindTo,
  adoptOpen,
  runCapture,
  runDream,
  saveEdit,
  saveReplyEdit,
  setCheckpoint,
  setCouncilFor,
  setPromptLayer,
  setPromptLayerText,
  switchAside,
  switchChatKind,
  useEngine,
  useProject,
  chatRuns,
  sendInChat,
  runCliInChat,
} from "./state.svelte";
import { EDITABLE_LAYERS } from "./types";
import { MAX_SEATS, MIN_SEATS, type CouncilPrefs, type CouncilRequest } from "./council";
import type { ApprovalDecision, ChatKind, DocumentInput, EditableLayer, ImageInput, LayerChoice, PromptLayer, SessionEvent, StoppedAgent } from "./types";
import type { SubagentLimits } from "./catalog";
import { modelList } from "./modelList.svelte";
import { indexOfAim, type Aim } from "./aim";
import { dismissAsk, reopenAsk } from "./askDismiss.svelte";
import { replacesInPlace } from "./inPlaceEdit";
import { floorForModel } from "./autoCompact";
import { ASIDE_COMPACTING, ASIDE_CONTINUE_COMPACTING, asideCompactHolds, compactHolds } from "./compactHold.svelte";

// ---- the wire shapes (design §4; 1A's `remote/api.rs` is the contract) ----

/** Backlog 364: the phone's aim at the turn it names (`aim.ts`), from its
 *  own list; absent from an older phone, which goes bare as before. */
export interface ActAim {
  at?: string | null;
  nth?: number | null;
}

/** One message action, tagged by `op` (serde `tag = "op"`, snake_case). */
export type ChatAction =
  | ({ op: "edit"; index: number; text: string; mode: "save" | "send"; block?: number | null } & ActAim)
  | ({ op: "remove"; index: number } & ActAim)
  | ({ op: "restore"; index: number } & ActAim)
  | ({ op: "remove_block"; index: number; block: number } & ActAim)
  | ({ op: "restore_block"; index: number; block: number } & ActAim)
  | { op: "rewind"; to: number; at?: string | null }
  | { op: "unrewind"; of: number }
  | { op: "fork"; upto: number; at?: string | null }
  | { op: "continue" }
  | { op: "compact" }
  // Item 1063: Undo the live compaction (the Mac's "Continue from the full chat instead").
  | { op: "uncompact" }
  // Item 1063: "Never auto-compact this chat" — set with `never`, read without it (the reply's note is
  // "never" or "auto", then the floor in tokens when Rust gives it: "auto 150000").
  | { op: "auto_compact_never"; never?: boolean | null }
  // Item 1271: the busy-stretch card — read (no `answer`: the note is the card as JSON, or "none"), accept or dismiss.
  | { op: "busy_swap"; answer?: "accept" | "dismiss" | null }
  | { op: "delete" }
  | { op: "undelete" }
  | { op: "kind"; kind: string }
  | { op: "resume_limit" }
  | { op: "budget"; decision: string; text?: string | null }
  | { op: "checkpoint"; index: number }
  // Item 1032: the phone's X on a chat's question (and its Show) — the Mac's dismissal, told with his next message.
  | { op: "dismiss_ask"; question: string; options?: string[] }
  | { op: "reopen_ask" };

/** The chat now showing (a fork's new id) and its log; `note` when the
 *  action did something other than change the log now (wave 5: a resume
 *  scheduled, an edit's send queued). */
export interface ActReply {
  chat: string | null;
  events: SessionEvent[];
  note?: string;
}

/** What the rail shows the phone (blocker 666: no keys, no folders). */
export interface RemoteRail {
  engine: "provider" | "claude-code" | "codex" | "gemini";
  provider: string;
  model: string;
  /** The Claude Code picker's models (item 272, `model-list.json`). */
  models: string[];
  effort: string;
  fallback: string;
  thinking: string;
  limits: SubagentLimits;
  approval: boolean;
  ask: boolean;
  plan: boolean;
  subagents_auto: boolean;
  fork_mode: boolean;
  council: CouncilPrefs;
  connected: boolean;
  connecting: boolean;
  /** A change made while a turn runs waits for it (backlog 214). */
  deferred: boolean;
  error: string | null;
}

/** A rail change from the phone; absent fields are left as they are. */
export interface RailPatch {
  engine?: "provider" | "claude-code";
  model?: string;
  effort?: string;
  fallback?: string;
  thinking?: string;
  limits?: Partial<SubagentLimits>;
  ask?: boolean;
  plan?: boolean;
  subagents_auto?: boolean;
  fork_mode?: boolean;
  council?: CouncilPrefs;
}

export type LayerChange =
  | { off: PromptLayer[] }
  | { kind: EditableLayer; text: string | null }
  | { kind: PromptLayer; choice: LayerChoice };

export const EFFORTS = ["", "low", "medium", "high", "xhigh", "max"] as const;

// ---- answering ----

/** The window's answer to call `id`. Never throws: a window that cannot
 *  reach Rust leaves the phone to its timeout. */
export function done(id: number, ok: boolean, json: unknown): void {
  void invoke("remote_done", { id, ok, json: json ?? null }).catch(() => {});
}

/** Run `work` and answer `id` with its value, or with its error's words. */
export async function answer(id: number, work: () => Promise<unknown>): Promise<void> {
  try {
    done(id, true, await work());
  } catch (e) {
    done(id, false, sentence(e));
  }
}

function sentence(e: unknown): string {
  const s = e instanceof Error ? e.message : String(e);
  return s.replace(/^Error: /, "");
}

const newestToast = (): number => app.toasts.at(-1)?.id ?? 0;

/** The words of the first toast raised since `mark`, if any. */
function toastSince(mark: number): string | null {
  return app.toasts.find((t) => t.id > mark)?.text ?? null;
}

/**
 * Run a state function that reports a refusal as a toast or `app.error`
 * and leaves the log alone. `false` from it, or no change to the log, is a
 * refusal; its toast (or the error) is the sentence.
 */
async function attempt(what: string, run: () => Promise<unknown>, changed?: () => boolean): Promise<void> {
  const before = app.events;
  const error = app.error;
  const mark = newestToast();
  const out = await run();
  const ok = out !== false && (changed ? changed() : app.events !== before);
  if (!ok) {
    const why = toastSince(mark) ?? (app.error !== error ? app.error : null);
    throw new Error(why ?? `the Mac did not ${what}`);
  }
}

const RUNNING_HERE = "this chat is running a turn on the Mac — try again when it ends";

/** Said when the phone stopped waiting before the window started (132 (d)). */
export const GAVE_UP = "the phone stopped waiting before the Mac began, so nothing was started — send it again";

/**
 * Just before a turn starts for the phone's call `id`: is the phone still
 * waiting (backlog 132 (d), `remote_claim`)? After its deadline it was
 * told the Mac did not answer and may send again — a turn started now
 * would be a second one. No id (a call from before wave 5), or a backend
 * without the command, keeps today's behaviour: yes.
 */
export async function claim(id: number | undefined): Promise<boolean> {
  if (id == null) return true;
  try {
    return (await invoke<boolean>("remote_claim", { id })) !== false;
  } catch {
    return true;
  }
}

async function mustClaim(id: number | undefined): Promise<void> {
  if (!(await claim(id))) throw new Error(GAVE_UP);
}

/** A clock time for him: 12-hour, "3:42 PM". */
export function clock(ms: number): string {
  return new Date(ms).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit", hour12: true });
}

/**
 * Make `chat` the open chat, in `project` when the chat lives there
 * (blocker 665's default: the window follows the phone). Refused while a
 * turn runs in the chat on screen: leaving it is not the phone's call.
 */
export async function ensureChat(chat: string, project: string | null): Promise<void> {
  const here = chat === app.activeSessionId && (!project || project === app.project?.id);
  if (here) return;
  if (app.busy) throw new Error("the Mac is running a turn in the chat on its screen — try again when it ends, or act in that chat");
  if (project && project !== app.project?.id) {
    await useProject(project);
    if (app.project?.id !== project) throw new Error("the Mac could not open that chat's project");
  }
  await openSession(chat);
  if (app.activeSessionId !== chat) {
    throw new Error(app.error ? `the Mac could not open that chat: ${app.error}` : "the Mac could not open that chat");
  }
}

const reply = (): ActReply => ({ chat: app.activeSessionId, events: app.events });
/** The reply for `chat` without opening it: its log when it is open. */
const replyOf = (chat: string): ActReply => (chat === app.activeSessionId ? reply() : { chat, events: [] });

/** Backlog 364: the phone's aim, or `null` (an older phone sent none, so
 *  its index goes bare, as before) — never the Mac's own list's, whose
 *  index is not the phone's. */
export function phoneAim(a: ActAim): Aim | null {
  if (!a.at) return null;
  return a.nth == null ? { at: a.at } : { at: a.at, nth: a.nth };
}

/** A fork is now the open chat: as `sendEdit` does it, without the send. */
function takeFork(res: { events: SessionEvent[]; session: string }): void {
  app.events = res.events;
  switchAside(res.session); // the fork starts with no asides (backlog 203)
  app.activeSessionId = res.session;
  app.error = null;
  app.agentTurn = null;
  void refreshSessions();
}

/** One `ChatAction` on `chat`, as the Mac's own button runs it. `id` is
 *  the phone's call, claimed (132 (d)) before anything that starts a turn
 *  or cannot be taken back by the phone's retry: a fork, a delete, a send. */
/** Item 1120: whether `chat` (null: a New chat) is on the `codex` engine —
 *  its recorded choice, else what is connected or on the rail. */
export function chatOnCodex(chat: string | null): boolean {
  const own = chat ? chatChoice.choices.chats[chat]?.engine : undefined;
  return isCodex(own ?? app.connection?.engine ?? app.draft.engine);
}

/** Item 1125: whether `chat` (null: a New chat) is on the `gemini` engine, read as `chatOnCodex` reads it. */
export function chatOnGemini(chat: string | null): boolean {
  const own = chat ? chatChoice.choices.chats[chat]?.engine : undefined;
  return isGemini(own ?? app.connection?.engine ?? app.draft.engine);
}

/** How long the phone's call waits for the chat's own engine to connect on the Mac (item 1121 wave 2 (d)). */
export const SETTLE_MS = 15_000;

/**
 * Item 1121 wave 2 (d): the open chat's own engine, connected, before the phone's send or action runs in it.
 * Opening a chat reconnects to its engine only from an effect (`syncPromptLayers`), so a phone send into a
 * ChatGPT chat while the Mac showed a Claude chat (or the other way) would go to the engine still connected —
 * `send()` routes by `app.connection.engine`. Runs that sync now and waits for it, up to `wait`. Nothing is
 * waited for while a turn runs (the reconnect waits for its end; the message queues) or with no engine at all
 * (the caller says "no engine is connected").
 */
export async function settleEngine(wait = SETTLE_MS): Promise<void> {
  const shown = () => !chatChoice.ready || chatChoice.shownFor === app.activeSessionId;
  const settled = () => !app.connecting && shown() && (!app.connection || app.connection.engine === app.draft.engine);
  if (app.busy || (settled() && app.connection)) return;
  await syncPromptLayers();
  const until = Date.now() + wait;
  while (app.connecting && Date.now() < until) await new Promise((r) => setTimeout(r, 100));
  if (app.connecting) throw new Error("the Mac is still connecting this chat — try again in a moment");
  if (app.connection && app.connection.engine !== app.draft.engine) {
    throw new Error(app.connectError ? `the Mac could not connect this chat: ${app.connectError}` : "the Mac could not connect this chat's engine");
  }
}

/** The cap a phone action needs (`actCap`), with Edit's Save and a reply block's edit read as `saveEdit`. */
function capOf(action: ChatAction): ReturnType<typeof actCap> {
  if (action.op === "edit" && (action.block != null || action.mode === "save")) return "saveEdit";
  return actCap(action.op);
}

export async function runAct(chat: string, project: string | null, action: ChatAction, id?: number): Promise<ActReply> {
  // Item 1120: a ChatGPT chat's log is a record of Codex's own thread, so
  // every op that rewrites the log was refused from the phone. ~~Item 1121:
  // the phone's half is wave 2.~~ Item 1121 wave 2 (d): the phone runs what
  // the Mac runs; what the Mac refuses on ChatGPT is refused with its line.
  const cap = capOf(action);
  // Item 1125: and on Gemini what the Mac greys there (compaction, the helpers' fork).
  const off = cap && chatOnCodex(chat) ? offReason("codex", cap) : cap && chatOnGemini(chat) ? offReason("gemini", cap) : null;
  if (off) throw new Error(off);
  // By id, no open needed: the delete and its undo work on the list, and
  // a budget answer on the running turn's own chat.
  switch (action.op) {
    case "delete": {
      await mustClaim(id);
      const mark = newestToast();
      await deleteSession(chat);
      const why = toastSince(mark);
      if (why) throw new Error(why);
      return { chat, events: [] };
    }
    case "undelete": {
      const full = await api.restoreSession(chat);
      await refreshSessions();
      return { chat: full, events: [] };
    }
    case "budget": {
      const d = action.decision;
      if (d !== "continue" && d !== "stop" && d !== "wrap") throw new Error(`no budget answer ${d}`);
      await api.budgetOverride(chat, d, action.text ?? undefined);
      return chat === app.activeSessionId ? reply() : { chat, events: [] };
    }
    case "resume_limit": {
      // 132 (b): refused when nothing in this chat is paused, and never
      // toggled off from the phone (a second press on the Mac cancels).
      const p = app.limitPause;
      if (!p || p.session !== chat) throw new Error("nothing in this chat is paused by the usage limit");
      if (app.limitResumeAt != null) {
        return { ...replyOf(chat), note: `already scheduled for ${clock(app.limitResumeAt)}` };
      }
      break;
    }
    // Item 1032: by id, no open (nothing on his screen moves); the log is not changed.
    case "dismiss_ask":
      dismissAsk(chat, { question: action.question, options: action.options ?? [] }, -1);
      return { chat, events: [] };
    case "reopen_ask":
      reopenAsk(chat);
      return { chat, events: [] };
    // Item 1271: by id, no open — the card is Rust's; an accept swaps the chat as the Mac's click does (the Mac's
    // window re-reads it on the `claude-compact` event).
    case "busy_swap": {
      if (action.answer === "accept") return { chat, events: [], note: await api.busySwapAccept(chat, null, "phone") };
      if (action.answer === "dismiss") {
        await api.busySwapDismiss(chat, null, "phone");
        return { chat, events: [], note: "none" };
      }
      const offer = await api.busySwapOffer(chat, null);
      return { chat, events: [], note: offer ? JSON.stringify(offer) : "none" };
    }
    // Item 1063: by id, no open — a per-chat setting kept in Rust; the log is not changed.
    case "auto_compact_never": {
      const r = action.never == null ? await api.autoCompactChat(chat, project) : await api.autoCompactChatSet(chat, project, action.never);
      // The floor rides along for the phone's words ("never 150000"); left off when Rust cannot say.
      // Vet row 17 iii: the Settings switch as a third word, "off" only ("auto 150000 off"; "-" holds the floor's place).
      const d = await api.autoCompactDefault().catch(() => null);
      // 1064: the floor is the chat's model's ("never" for Sonnet); an older Mac sends the default's number.
      const f = d ? floorForModel((r as { model?: string | null }).model, { floor: d.floor, fable: d.fable_floor, sonnetNever: d.sonnet_never }) : null;
      const floor = f === "never" ? "never" : f;
      const off = d?.on === false ? ` ${floor ?? "-"} off` : "";
      return { chat, events: [], note: `${r.never ? "never" : "auto"}${off || (floor ? ` ${floor}` : "")}` };
    }
  }
  await ensureChat(chat, project);
  // Everything below is refused mid-turn on the Mac (the running turn
  // would record its reply after the change landed); the resume is the
  // one that belongs to a paused turn.
  if (app.busy && action.op !== "resume_limit") throw new Error(RUNNING_HERE);
  // Item 1121 wave 2 (d): the chat's own engine (a ChatGPT chat's Codex) is the one connected.
  if (action.op === "edit" || action.op === "compact" || action.op === "continue") await settleEngine();
  switch (action.op) {
    case "edit": {
      if (action.block != null) {
        if (action.mode === "send") throw new Error("a reply's block is saved, not sent");
        await attempt("save the edit", () =>
          saveReplyEdit(action.index, [{ block: action.block!, text: action.text }], phoneAim(action)),
        );
        return reply();
      }
      if (action.mode === "save") {
        await attempt("save the edit", () => saveEdit(action.index, action.text, null, phoneAim(action)));
        return reply();
      }
      // Edit and send: fork before the turn, open the fork, send into it —
      // `sendEdit`'s steps, with the send the phone's (untyped) one so the
      // answer comes back now and not at the turn's end.
      if (!app.connection) throw new Error("no engine is connected on the Mac — connect one there first");
      await mustClaim(id);
      // Item 1117: nothing shown after the message (stopped before any
      // output) — replaced in place, as the Mac's own Send does: a rewind
      // to before it, then the send in this chat. The phone's index is its
      // own list's: found here by its send time, never guessed.
      const here = action.at ? indexOfAim(app.events, { at: action.at }, action.index) : action.index;
      if (here !== null && replacesInPlace(app.events, here)) {
        await adoptOpen(() => (action.at ? api.rewind(action.index, action.at) : api.rewind(action.index)));
        const sent = await remoteSend(null, action.text);
        return sent === "queued" ? { ...reply(), note: "queued — it goes when the Mac's running turn ends" } : reply();
      }
      const res = action.at
        ? await api.editMessage(action.index, action.text, "send", null, action.at)
        : await api.editMessage(action.index, action.text, "send");
      takeFork(res);
      // 132 (c): a queued send is said, so the phone draws no live turn.
      const out = await remoteSend(null, action.text);
      return out === "queued" ? { ...reply(), note: "queued — it goes when the Mac's running turn ends" } : reply();
    }
    case "remove":
      await attempt("remove it", () => removeTurn(action.index, phoneAim(action)));
      return reply();
    case "restore":
      await attempt("restore it", () => restoreTurn(action.index, phoneAim(action)));
      return reply();
    case "remove_block":
      await attempt("remove it", () => removeBlock(action.index, action.block, false, phoneAim(action)));
      return reply();
    case "restore_block":
      await attempt("restore it", () => restoreBlock(action.index, action.block, phoneAim(action)));
      return reply();
    case "rewind":
      await attempt("rewind", () => rewindTo(action.to, action.at ?? false));
      return reply();
    case "unrewind":
      // Adopted only while that chat is still on screen (535f, 534-1).
      await adoptOpen(() => api.unrewind(action.of));
      return reply();
    case "fork":
      await mustClaim(id);
      takeFork(action.at ? await api.forkSession(action.upto, action.at) : await api.forkSession(action.upto));
      return reply();
    case "continue": {
      const from = app.activeSessionId;
      await attempt("continue the chat", () => continueChat(), () => app.activeSessionId !== from);
      return reply();
    }
    case "compact":
      if (!app.connection) throw new Error("no engine is connected on the Mac — connect one there first");
      // Item 1058: a Claude Code chat gets his Compact (ledger + record); the API engine its own.
      // Item 1121 wave 2 (d): a ChatGPT chat the same command (Codex compacts on OpenAI's server).
      if (app.connection.engine === "claude-code" || isCodex(app.connection.engine)) {
        const facts = { chat, engine: app.connection.engine, mode: chatMode(app.events), busy: app.busy, hasSession: hasAgentSession(app.events) };
        const why = compactBlock(facts, compacting[chat]);
        if (!compactShown({ chat, engine: app.connection.engine, mode: chatMode(app.events) })) {
          throw new Error("Compact is off in incognito chats and in chats that keep no log");
        }
        if (why) throw new Error(why.replace("\n", " "));
        let failed: string | null = null;
        // Item 1362: the Mac's one click path — a running reply arms "compact when it ends"; armed, it cancels.
        const did = await compactClick(
          facts,
          project,
          (t) => (failed = t.startsWith("Compact did not happen") ? t : null),
          // Item 1283: checked after the read, a refused one asked again.
          async () => void (await reloadOpen(chat)),
          "phone",
          isCodex(app.connection.engine),
        );
        if (failed) throw new Error(failed);
        // Item 1362: the phone's words follow what the Mac did (remote/compactPhone1362.ts).
        return did === "armed" || did === "cancelled" ? { ...reply(), note: did } : reply();
      }
      await attempt("compact the chat", () => compactSession());
      return reply();
    case "uncompact": {
      // Item 1063: the phone's Undo — the Mac's own path; refused when no compaction is live.
      if (!activeCompact(app.events)) throw new Error("this chat is not on a compaction — nothing to undo");
      let refused: string | null = null;
      const ok = await undoCompact(
        chat,
        project,
        (t) => (refused = t.startsWith("Not undone") ? t : null),
        // Item 1283: checked after the read, a refused one asked again.
        async () => void (await reloadOpen(chat)),
      );
      if (!ok) throw new Error(refused ?? "the Mac did not undo the compaction");
      return reply();
    }
    case "kind": {
      const kind = action.kind as ChatKind;
      if (kind !== "build" && kind !== "chat") throw new Error(`no chat kind ${action.kind}`);
      if (chatKind(app.events) === kind) return reply();
      if (app.connecting) throw new Error("the Mac is connecting — try again in a moment");
      await attempt("switch the chat's kind", () => switchChatKind(kind), () => chatKind(app.events) === kind);
      return reply();
    }
    case "resume_limit": {
      const p = app.limitPause;
      const mark = newestToast();
      resumeAfterLimit();
      if (app.limitResumeAt != null) {
        return { ...reply(), note: `scheduled for ${clock(app.limitResumeAt)}, 30 s after the window resets` };
      }
      // Sent at once — or refused by the Mac with a toast, the pause kept.
      if (app.limitPause === p && p) throw new Error(toastSince(mark) ?? "the Mac did not resume the chat");
      return { ...reply(), note: "resumed" };
    }
    case "checkpoint": {
      const mark = newestToast();
      const before = app.checkpoint;
      await setCheckpoint(action.index);
      if (app.checkpoint === before) throw new Error(toastSince(mark) ?? "the Mac did not set the checkpoint");
      return reply();
    }
  }
  throw new Error(`no chat action ${(action as { op: string }).op}`);
}

/** The Context page's reads for the open chat. `layers.sources` (wave 2,
 *  2B's patch note) is each editable layer's file text — what the Mac's
 *  editor opens with when the chat has no text of its own — so the
 *  phone's editor never seeds from the segment as sent, which is wrapped
 *  and would be saved back double-wrapped. Inside `layers` because the
 *  service passes that through as JSON; a top-level field would drop. */
async function contextOf(): Promise<{ view: unknown; layers: unknown; pending: unknown }> {
  const [view, layers, pending, ...files] = await Promise.all([
    api.contextView(),
    api.promptLayers(),
    api.promptPending().catch(() => null),
    ...EDITABLE_LAYERS.map((k) => api.promptLayerFile(k).catch(() => null)),
  ]);
  const sources = Object.fromEntries(EDITABLE_LAYERS.map((k, i) => [k, files[i] ?? null]));
  return { view, layers: { ...(layers as object), sources }, pending };
}

export async function runContext(chat: string, project: string | null): Promise<unknown> {
  await ensureChat(chat, project);
  return contextOf();
}

export async function runEditContext(chat: string, project: string | null, targets: number[], remove: boolean): Promise<unknown> {
  await ensureChat(chat, project);
  if (app.busy) throw new Error(RUNNING_HERE);
  const mark = newestToast();
  const res = await editContextItems(targets, remove);
  if (!res) throw new Error(toastSince(mark) ?? "the Mac did not change the context");
  return res.view;
}

export async function runLayers(chat: string, project: string | null, change: LayerChange): Promise<unknown> {
  await ensureChat(chat, project);
  if (app.busy || app.connecting) throw new Error(RUNNING_HERE);
  if ("off" in change) {
    // One switch at a time, as the popover flips them.
    const want = new Set(change.off);
    const now = new Set(promptLayersOff(app.events));
    for (const l of new Set([...want, ...now])) {
      if (want.has(l) !== now.has(l)) await setPromptLayer(l, !want.has(l));
    }
  } else if ("choice" in change) {
    await chooseLayerVersion(change.kind, change.choice);
  } else {
    const mark = newestToast();
    if (!(await setPromptLayerText(change.kind, change.text))) {
      throw new Error(toastSince(mark) ?? "the Mac did not change the layer");
    }
  }
  return contextOf();
}

// ---- the rail ----

export function railOf(): RemoteRail {
  const d = app.draft;
  return {
    engine: d.engine,
    provider: d.provider,
    model: d.engine === "claude-code" ? d.agentModel : d.engine === "codex" ? d.codexModel : d.engine === "gemini" ? d.geminiModel : d.model,
    models: [...modelList.models],
    effort: d.agentEffort,
    fallback: d.agentFallback,
    thinking: d.thinkingMode,
    limits: d.agentLimits,
    approval: d.approval,
    ask: d.agentAsk,
    plan: d.agentPlan,
    subagents_auto: d.agentSubagentsAuto,
    fork_mode: d.agentForkMode,
    council: councilFor(app.activeSessionId),
    connected: app.connection !== null,
    connecting: app.connecting,
    deferred: app.busy,
    error: app.connectError,
  };
}

/** Check a patch before any of it lands, so a bad field changes nothing. */
export function checkRail(p: RailPatch): void {
  // Item 1120: a ChatGPT chat is Mac-only — the phone neither moves a chat
  // to that engine nor changes one that is on it.
  if ((p.engine as string | undefined) === "codex" || isCodex(app.draft.engine)) throw new Error("ChatGPT chats are set on the Mac");
  // Item 1125: likewise a Gemini chat.
  if ((p.engine as string | undefined) === "gemini" || isGemini(app.draft.engine)) throw new Error("Gemini chats are set on the Mac");
  if (p.engine !== undefined && p.engine !== "claude-code" && p.engine !== "provider") throw new Error(`no engine ${p.engine}`);
  if (p.effort !== undefined && !(EFFORTS as readonly string[]).includes(p.effort)) throw new Error(`no effort level ${p.effort}`);
  if (p.model !== undefined && !p.model.trim()) throw new Error("a model must be named");
  if (p.council !== undefined) {
    const n = p.council.seats?.length ?? 0;
    if (n < MIN_SEATS || n > MAX_SEATS) throw new Error(`a council has ${MIN_SEATS} to ${MAX_SEATS} seats`);
  }
  if (p.limits) {
    for (const [k, v] of Object.entries(p.limits)) {
      if (k === "off" || k === "model") continue;
      if (typeof v !== "number" || !Number.isFinite(v) || v < 0) throw new Error(`the limit ${k} must be a number from 0`);
    }
  }
}

/**
 * Merge `p` into the rail and connect once, as the Mac's rail does — a
 * change made while a turn runs is kept and connected when it ends
 * (`applyDraft` defers it, backlog 214), and `deferred` says so.
 */
export async function runSetRail(p: RailPatch): Promise<RemoteRail> {
  checkRail(p);
  if (p.engine !== undefined && p.engine !== app.draft.engine) await useEngine(p.engine);
  const d = app.draft;
  let touched = false;
  const set = <K extends keyof typeof d>(k: K, v: (typeof d)[K] | undefined) => {
    if (v === undefined || d[k] === v) return;
    d[k] = v;
    touched = true;
  };
  if (p.model !== undefined) {
    if (d.engine === "claude-code") set("agentModel", p.model.trim());
    else set("model", p.model.trim());
  }
  set("agentEffort", p.effort);
  set("agentFallback", p.fallback);
  set("thinkingMode", p.thinking);
  set("agentAsk", p.plan === true ? true : p.ask);
  set("agentPlan", p.ask === false ? false : p.plan);
  set("agentSubagentsAuto", p.subagents_auto);
  set("agentForkMode", p.fork_mode);
  if (p.limits) {
    const next = { ...d.agentLimits, ...p.limits, off: { ...d.agentLimits.off, ...(p.limits.off ?? {}) } } as SubagentLimits;
    if (JSON.stringify(next) !== JSON.stringify(d.agentLimits)) {
      d.agentLimits = next;
      touched = true;
    }
  }
  if (p.council) setCouncilFor(app.activeSessionId, { seats: p.council.seats, mode: p.council.mode });
  if (touched) await applyDraft();
  return railOf();
}

// ---- running, projects ----

export function runningNow(): unknown {
  return {
    chats: liveChats().map((c) => ({
      chat: c.session,
      title: c.name,
      on_screen: c.onScreen,
      since: c.startedAt,
      waiting: c.waiting,
    })),
    subagents: openChatSubagents(),
    budget: app.turnBudget,
    // Wave 2 (2A): the service's `Running` has these slots.
    asides: asidesRunning(),
    dream: app.dreaming ? { running: true } : null,
    capture: app.capturing ? { running: true } : null,
    // Item 741 (763 H8): each running chat's context, for the phone's Home.
    contexts: Object.fromEntries(liveChats().flatMap((c) => (c.session && c.usage ? [[c.session, usageContext(c.usage)]] : []))),
  };
}

// ---- dream and capture (wave 5) ----

export type PassKind = "dream" | "capture";

/** A `pass-event` for the phone's stream: started, then done or failed
 *  with the toast the Mac showed. */
export interface PassEvent {
  kind: PassKind;
  state: "started" | "done" | "failed";
  text: string | null;
}

/**
 * The Mac's Dream or Capture button, from the phone: refused while either
 * runs (they share one lock), else started — the answer comes at once —
 * and its end goes out as a `pass-event` with the Mac's own toast.
 */
export async function runPass(kind: PassKind): Promise<{ status: "started" }> {
  if (kind !== "dream" && kind !== "capture") throw new Error(`no pass ${String(kind)}`);
  if (app.dreaming) throw new Error("a dream is already running");
  if (app.capturing) throw new Error("a capture is already running");
  const mark = newestToast();
  const run = kind === "dream" ? runDream() : runCapture();
  void emit("pass-event", { kind, state: "started", text: null } satisfies PassEvent).catch(() => {});
  void run.then(() => {
    const text = toastSince(mark);
    const failed = !!text && /^(dream|capture) failed/.test(text);
    void emit("pass-event", { kind, state: failed ? "failed" : "done", text } satisfies PassEvent).catch(() => {});
  });
  return { status: "started" };
}

// ---- what the window says of itself (wave 5) ----

/** `/api/state`'s `limit_pause` (the service's `LimitPause`, Unix seconds). */
export interface LimitPauseWire {
  chat: string | null;
  resets_at: number | null;
  window: string | null;
  text: string;
  subagents: string[];
  resume_at: number | null;
  /** Item 1294c: when the limit stopped the turn — the phone's ring fills from it. */
  paused_at: number | null;
  /** Item 1294c: every child that had not returned, with its agent id — so the phone's card shows what Resume sends. */
  agents: StoppedAgent[];
  /** Item 1294 (w-fr-mac's `LimitCard.sends`): the exact message Continue sends — the chat's resume entry's text (a
   *  continue-later's own continue message), which the phone cannot know otherwise. Absent with no entry. */
  sends?: string;
  /** Item 1363: a continue-later whose time a later reply moved — the time it said before (Unix seconds). Absent: never moved. */
  moved_from?: number;
}

/** The window's palette and pause as `remote.rs` keeps them. */
export function windowState(): { palette: string | null; look: "filament" | "classic"; limit_pause: LimitPauseWire | null } {
  const p = app.limitPause;
  const secs = (ms: number | null | undefined) => (ms == null ? null : Math.floor(ms / 1000));
  return {
    palette: app.palette ?? null,
    // Item 1066: the Mac's look (Settings → Appearance → Layout) — the phone follows it.
    look: layout.value === "classic" ? "classic" : "filament",
    limit_pause: p
      ? {
          chat: p.session,
          resets_at: secs(p.resetsAtMs),
          window: p.window,
          text: p.text,
          subagents: p.subagents,
          resume_at: secs(app.limitResumeAt),
          paused_at: secs(p.hitAtMs),
          agents: p.agents,
          ...(p.movedFromMs != null ? { moved_from: secs(p.movedFromMs) as number } : {}),
          ...(resumes[p.session ?? ""]?.text ? { sends: resumes[p.session ?? ""]!.text } : {}),
        }
      : null,
  };
}

let lastWindowState = "";
let windowFeed: ReturnType<typeof setInterval> | null = null;

/** Tell `remote.rs` the palette, the look (1066) and the pause when any changed. */
export function sendWindowState(): void {
  const now = JSON.stringify(windowState());
  if (now === lastWindowState) return;
  lastWindowState = now;
  void emit("remote-window-state", JSON.parse(now)).catch(() => {
    lastWindowState = "";
  });
}

/** Every second, cheaply: a JSON compare, an event only on a change. */
export function startWindowStateFeed(everyMs = 1000): void {
  if (windowFeed !== null) return;
  lastWindowState = "";
  sendWindowState();
  windowFeed = setInterval(sendWindowState, everyMs);
}

export function stopWindowStateFeed(): void {
  if (windowFeed !== null) clearInterval(windowFeed);
  windowFeed = null;
  lastWindowState = "";
}

/** `pid` is the project's id (`id` is the call's, on the wire). */
export type ProjectOp =
  | { op: "new"; name: string; instructions?: string | null }
  | { op: "open"; pid: string }
  | { op: "rename"; pid: string; name: string }
  | { op: "forget"; pid: string };

/** A project change from the phone, through the Mac's own functions. The
 *  new-project form's draft on the Mac is not touched. */
export async function runProject(p: ProjectOp): Promise<unknown> {
  const mark = newestToast();
  switch (p.op) {
    case "new": {
      if (!p.name.trim()) throw new Error("a project needs a name");
      const project = await api.newProject(p.name.trim(), null, p.instructions ?? "");
      await refreshProjects();
      return project;
    }
    case "open":
      await useProject(p.pid);
      if (app.project?.id !== p.pid) throw new Error(toastSince(mark) ?? "the Mac could not open that project");
      return app.project;
    case "rename": {
      if (!p.name.trim()) throw new Error("a project needs a name");
      await renameProject(p.pid, p.name.trim());
      const why = toastSince(mark);
      if (why) throw new Error(why);
      return app.projects.find((x) => x.id === p.pid) ?? null;
    }
    case "forget": {
      await forgetProject(p.pid);
      if (app.projects.some((x) => x.id === p.pid)) throw new Error(toastSince(mark) ?? "the Mac did not forget that project");
      return null;
    }
  }
}

// ---- asides (item 246, wave 2, 2A) ----
// The wire shapes are 2C's (`246w2-patch-2c-to-2a.md`), with the thread
// added so the phone can follow up in one: `246w2-patch-p2a-to-p2c.md`.

/** `remote-aside`'s body: a question (`POST …/aside`), or a stop of the
 *  exchange numbered `cancel` (`POST …/aside/cancel {seq}`). */
export type AsideOp =
  | { text: string; thread?: number | null; continue_limit?: boolean }
  | { cancel: number };

/** The 202's body: the chat, the thread asked in, and the exchange's
 *  number, which its `aside-event`s carry (`null` for a stop). */
export interface AsideStarted {
  chat: string;
  thread: number;
  seq: number | null;
}

/** `aside-event`'s payload on the phone's stream. `delta` is relayed by
 *  `remote.rs` from the backend's `aside-delta` (no `chat`: the backend
 *  does not know it); `done` and `error` are told from here when an
 *  exchange the phone asked ends. */
export type AsideEvent = { kind: "delta"; seq: number; text: string } | PhoneAsideEnd;

/** One exchange as `GET /api/chats/{id}/asides` lists it, newest last:
 *  the closed threads' (Past) first, then the open cards'. */
export interface AsideRow {
  thread: number | null;
  key: string | null;
  open: boolean;
  name: string | null;
  quote: string | null;
  seq: number | null;
  question: string;
  answer: string;
  error: string | null;
  cancelled: boolean;
  asking: boolean;
  /** When a Past thread was closed (ISO); null for an open card. */
  at: string | null;
  /** Item 1201: the answer's thinking and calls, in the store's shape (`storeSegs`), for the phone's rows. */
  segs?: unknown[];
  /** Item 1297c: the answer's figures (`phoneAsideFigures`), for the phone's reply line. */
  model?: string;
  usage?: { input_tokens: number; output_tokens: number; cache_read_tokens?: number };
  added?: number;
  context?: number;
  helpers?: import("./helperSpend").HelperRun[];
  /** Full review should-fix 2: the open thread's last exchange the usage limit stopped — its pause, with when the Mac
   *  continues it (`resume_at`). */
  limit?: import("./asidePhone").PhoneAsideLimit;
  /** Item 1320: cut off before its result, and why — the phone's "cut off · <why>" under it after a reload too. */
  cut_off?: string;
}

const stillAsking = (t: AsideTurn): boolean => t.answer === null && t.error === null && !t.cancelled;

function newestSeq(list: readonly Aside[]): number {
  let n = 0;
  for (const a of list) for (const t of a.turns) n = Math.max(n, t.seq);
  return n;
}

/** The exchange a call just opened: the one numbered past `before`. */
function openedSince(list: readonly Aside[], before: number): { thread: Aside; turn: AsideTurn } | null {
  for (const thread of list) {
    for (const turn of thread.turns) if (turn.seq > before) return { thread, turn };
  }
  return null;
}

/**
 * Item 786: the open chat's cache expiry as the desktop reckons it — the
 * reply, keep-warm pings and asides' reads (`cacheState`) — for the phone,
 * whose header reads only the log's reply. Rides the relayed `aside-event`
 * as `{kind: "cache", chat, warm_until}` (no `seq`, so a phone page from
 * before ignores it). Sent when it changes, per chat.
 */
const toldCache = new Map<string, number | null>();
export function tellPhoneCache(chat: string | null, warmUntil: number | null): void {
  if (!chat || toldCache.get(chat) === warmUntil) return;
  toldCache.set(chat, warmUntil);
  void emit("aside-event", { kind: "cache", chat, warm_until: warmUntil }).catch(() => {});
}

function emitAsideEvent(e: AsideEvent): void {
  void emit("aside-event", e).catch(() => {});
}

/** How exchange `seq` of `chat`'s thread `thread` ended, as the card shows
 *  it; a thread closed meanwhile reads as cancelled with nothing. */
function endOf(chat: string, thread: number, seq: number): AsideEvent {
  const t = asidesOf(chat)
    .find((a) => a.id === thread)
    ?.turns.find((u) => u.seq === seq);
  // Item 1228: one reading for the phone's asides and the Mac's own (`asidePhone.ts`). Item 1297c: with when the
  // thread's own entry continues it after a limit, so the phone's card says "Set for …".
  const a = asidesOf(chat).find((x) => x.id === thread);
  return phoneAsideEnd(chat, thread, seq, t ?? null, asideGoesAt(a ?? null, t ?? null));
}

/** When the Mac continues a limit-stopped exchange by itself (ms): the thread's entry (item 1287), else the Mac card's
 *  early Continue (`limitAskAt`); null when nothing is set — what the phone's card says "Set for …" from. */
function asideGoesAt(a: Aside | null, t: AsideTurn | null): number | null {
  return (a ? asideResumeOf(a)?.at : null) ?? t?.limitAskAt ?? null;
}

/**
 * An aside from the phone, through the Mac's own functions: a question
 * with no thread is what the composer's aside does (`askAside`: it follows
 * up the newest answered composer thread, else opens a card); a named
 * thread is its card's reply box (`followUpAside`), or its question box
 * when it is a passage's draft; a cancel is the card's × while it asks
 * (`dismissAside`: what had arrived stays, marked). The aside forks the
 * open chat, so a question opens `chat` first (blocker 665's rule); a
 * cancel opens nothing. Answers as soon as the exchange exists; its
 * deltas and its end go out as `aside-event`s.
 */
export async function runAsideOp(
  chat: string,
  project: string | null,
  op: AsideOp,
  tell: (e: AsideEvent) => void = emitAsideEvent,
): Promise<AsideStarted> {
  if ("cancel" in op) {
    const a = asidesOf(chat).find((x) => x.turns.some((t) => t.seq === op.cancel));
    if (!a) throw new Error("that aside is not open on the Mac");
    const t = asideAsking(a);
    if (!t || t.seq !== op.cancel) throw new Error("that aside is not answering");
    dismissAside(a);
    return { chat, thread: a.id, seq: null };
  }
  if (op.continue_limit) return continueAsideOp(chat, project, op.thread ?? null, tell);
  const text = (op.text ?? "").trim();
  if (!text) throw new Error("an aside needs a question");
  await ensureChat(chat, project);
  // Item 1121 wave 2 (d): a ChatGPT chat's asides run as the Mac's do (a fork of its Codex thread).
  await settleEngine();
  // Item 1125: and a Gemini chat's (a seeded side session).
  if (app.connection?.engine !== "claude-code" && !isOtherCli(app.connection?.engine)) {
    throw new Error("an aside runs on the Claude Code engine — switch the Mac to it first");
  }
  const here = app.activeSessionId ?? chat;
  const before = newestSeq(app.asides);
  let pending: Promise<void>;
  // Item 1299: a pinned aside being compacted takes nothing until it lands (the send would abort it); the phone
  // keeps his words. Item 1299b: the same for the thread a question with no thread named continues.
  const compactingAside = (a: Aside) => !!a.uid && compactHolds(here, a.uid);
  if (op.thread !== undefined && op.thread !== null) {
    const a = app.asides.find((x) => x.id === op.thread);
    if (!a) throw new Error("that aside is not open on the Mac");
    if (asideAsking(a)) throw new Error("that aside is still answering — wait for it, or stop it");
    if (compactingAside(a)) throw new Error(ASIDE_COMPACTING);
    pending = a.draft ? askAside(text, a.quote, a) : followUpAside(text, a);
  } else {
    // `askAside`'s own choice (`composerAsideThread`), read here with no wait between it and the ask.
    const on = composerAsideThread();
    if (on && compactingAside(on)) throw new Error(ASIDE_COMPACTING);
    pending = askAside(text);
  }
  // Each of those numbers its exchange before its first wait.
  const opened = openedSince(app.asides, before);
  if (!opened) {
    await pending;
    throw new Error("the Mac did not ask the aside");
  }
  const thread = opened.thread.id;
  const seq = opened.turn.seq;
  const end = () => tell(endOf(here, thread, seq));
  void pending.then(end, end);
  return { chat: here, thread, seq };
}

/**
 * Item 1297c: the phone aside's limit card's Continue — the Mac's own (item 1290, `continueAsideAfterLimit`): the
 * pause's continue message as thread `thread`'s next message, in its own session; never his question again. Before
 * the window resets it is held for the reset instead (the thread's entry, item 1287 — what Continue early does on the
 * Mac's card too), answered with `seq: null`.
 */
async function continueAsideOp(chat: string, project: string | null, thread: number | null, tell: (e: AsideEvent) => void): Promise<AsideStarted> {
  if (thread === null) throw new Error("Continue needs the aside's thread");
  await ensureChat(chat, project);
  await settleEngine();
  if (app.connection?.engine !== "claude-code") throw new Error("an aside continues on the Claude Code engine — switch the Mac to it first");
  const here = app.activeSessionId ?? chat;
  const a = app.asides.find((x) => x.id === thread);
  if (!a) throw new Error("that aside is not open on the Mac");
  if (asideAsking(a)) throw new Error("that aside is answering already");
  const last = a.turns[a.turns.length - 1];
  const p = last?.limit;
  if (!p) throw new Error("the usage limit did not stop that aside's last answer");
  if (resumeDelayMs(p) > 0) {
    // Early: held for the reset, as the thread's own entry (Cancel on the Mac's card takes it back).
    if (asideResumeOf(a)?.at == null) asideResumeClick(a);
    return { chat: here, thread: a.id, seq: null };
  }
  // The full review's should-fix 1 (the 1299 rule): never into a compaction being written — the phone is told why.
  if (asideCompactHolds(here, a)) throw new Error(ASIDE_CONTINUE_COMPACTING);
  const before = newestSeq(app.asides);
  const pending = continueAsideAfterLimit(a, p);
  const opened = openedSince(app.asides, before);
  if (!opened) {
    await pending;
    throw new Error("the Mac did not continue the aside");
  }
  const seq = opened.turn.seq;
  const end = () => tell(endOf(here, opened.thread.id, seq));
  void pending.then(end, end);
  return { chat: here, thread: opened.thread.id, seq };
}

/** Item 1201: a row's kept segments (none for a text-only answer). */
function rowSegs(segments: Parameters<typeof storeSegs>[0], answer: string | null): { segs?: unknown[] } {
  const kept = answer === null ? null : storeSegs(segments, answer);
  return kept && kept.length > 0 ? { segs: kept } : {};
}

/** `chat`'s aside exchanges for the phone, newest last: the closed
 *  threads' under Past, then the open cards' (or a stashed chat's) —
 *  read-only, no chat opened. Drafts are the Mac's question boxes and
 *  stay there. */
export function asideRows(chat: string): AsideRow[] {
  const past: AsideRow[] = [...pastOf(chat)]
    .sort((x, y) => x.closedAt - y.closedAt)
    .flatMap((p) =>
      p.thread.turns.map((t) => ({
        thread: null,
        key: p.key,
        open: false,
        name: p.thread.name ?? null,
        quote: p.thread.quote?.text ?? null,
        seq: null,
        question: t.question,
        answer: t.answer,
        error: t.error,
        cancelled: t.cancelled,
        asking: false,
        at: new Date(p.closedAt).toISOString(),
        // A closed thread's turns are stored ones: their kept segments are already `segs`.
        ...(t.segs && t.segs.length > 0 ? { segs: t.segs } : {}),
        // Item 1216f (blocker 2694 on the phone's Past): its line's model, tokens, own cost and helpers, as an open
        // card's — not its context, which is the open thread's dial alone (a closed thread asks nothing next).
        ...phoneAsideFigures({ ...t, context: undefined }),
        ...phoneAsideCut(t),
      })),
    );
  const open: AsideRow[] = asidesOf(chat)
    .filter((a) => !a.draft)
    .flatMap((a) =>
      a.turns.map((t, i) => ({
        thread: a.id,
        key: null,
        open: true,
        name: a.name ?? null,
        quote: a.quote?.text ?? null,
        seq: t.seq,
        question: t.question,
        answer: t.answer ?? t.partial,
        error: t.error,
        cancelled: t.cancelled,
        asking: i === a.turns.length - 1 && stillAsking(t),
        at: null,
        ...(t.answer === null ? {} : rowSegs(t.segments, t.answer)),
        // Item 1297c: its figures, for the reply line under it on the phone.
        ...phoneAsideFigures(t),
        // Item 1320: cut off before its result, and why.
        ...phoneAsideCut(t),
        // Full review should-fix 2: the thread's limit pause and when the Mac continues it, so the phone's limit card
        // (with Continue) is back after a reload, not only from the live end event.
        ...(i === a.turns.length - 1 && t.limit && !t.cancelled && !stillAsking(t) ? { limit: phoneAsideLimit(t.limit, asideGoesAt(a, t)) } : {}),
      })),
    );
  return [...past, ...open];
}

/** Every exchange still asking, in any chat this window holds. */
function asidesRunning(): { chat: string; thread: number; seq: number; question: string }[] {
  const ids = new Set<string>(app.sessions.map((s) => s.id));
  if (app.activeSessionId) ids.add(app.activeSessionId);
  const out: { chat: string; thread: number; seq: number; question: string }[] = [];
  for (const chat of ids) {
    for (const a of asidesOf(chat)) {
      const t = asideAsking(a);
      if (t) out.push({ chat, thread: a.id, seq: t.seq, question: t.question });
    }
  }
  return out;
}

// ---- sending ----

export interface RemoteSendPayload {
  id: number;
  chat: string | null;
  text: string;
  new?: boolean;
  project?: string | null;
  images?: ImageInput[];
  documents?: DocumentInput[];
  council?: CouncilRequest | null;
  /** Said aloud in voice mode (wave 3): the turn runs "for the ear". */
  spoken?: boolean;
}

/**
 * A message from the phone. Text alone goes through `remoteSend` /
 * `remoteNewChat` as before; `project` opens that project first; a
 * message with a photo, a document or a council goes through `send` with
 * them, as the composer sends them — refused rather than queued while the
 * chat runs a turn, since the Mac's queue holds text (the phone keeps it).
 */
/** Item 1292: the phone's ask for a chat's pending changes; `aside: "next"`
 *  asks for the thread a phone question would continue (`startAside`'s rule:
 *  the newest answered composer thread). */
export interface PendingReq {
  project?: string | null;
  aside?: "next" | null;
}

/** The rows, and whether the chat hears other chats' changes at all. For
 *  "next" with no thread to continue: none (a new thread's first question
 *  carries what the chat itself has not heard; its strip is the chat's). */
/** `project` is the chat's own, looked up by the host from where the chat
 *  lives (review should-fix, 2026-12-15) — never the phone's `req.project`. */
export function phonePending(chat: string, req: PendingReq | null, project: string | null): { rows: PendingRow[]; sharing: boolean } {
  const sharing = hearsOthers(chat);
  if (req?.aside !== "next") return { rows: pendingRows(chat, project), sharing };
  const on = [...asidesOf(chat)].reverse().find((a) => a.quote === null && !a.draft && a.turns.some((t) => t.partial.trim())) ?? null;
  if (!on?.uid) return { rows: [], sharing };
  return { rows: pendingRows(chat, project, { uid: on.uid, since: on.turns[0]?.startedAt ?? 0 }), sharing };
}

/** Item 1292 review: his × from the phone. The recipient must be the URL's
 *  chat or one of its own aside threads (`aside:<uid>`), never another
 *  chat's; a 775 note ("own") is keyed by the chat itself. */
export function phoneDrop(chat: string, req: { recipient?: unknown; kind?: unknown; note?: unknown; path?: unknown } | null): void {
  const r = req ?? {};
  if (typeof r.recipient !== "string" || typeof r.note !== "string" || typeof r.path !== "string") throw new Error("no change named");
  const kind = r.kind === "own" ? "own" : "shared";
  const recipient = r.recipient;
  const ok =
    recipient === chat ||
    (kind === "shared" && asidesOf(chat).some((a) => !!a.uid && asideRecipient(a.uid) === recipient));
  if (!ok) throw new Error("that change is not this chat's");
  dropPendingChange(recipient, kind, r.note, r.path);
}

export async function runSend(p: RemoteSendPayload): Promise<"sent" | "queued"> {
  // ~~Item 1120 (contract): a ChatGPT chat is Mac-only; the phone shows its
  // transcript and a send is refused in one line, before anything opens.~~
  // Item 1121 wave 2 (d): a ChatGPT chat is sent as a Claude one is — the
  // chat opened, its own engine connected (`settleEngine`), then `send`,
  // which calls `send_codex`. Away alone refuses (it has no ChatGPT sign-in).
  if (p.new) {
    await mustClaim(p.id);
    return remoteNewChat(p.project ?? null, p.text, () => settleEngine());
  }
  if (p.project && p.project !== app.project?.id && p.chat) {
    await ensureChat(p.chat, p.project);
  }
  // The chat is open: still wanted? (132 (d) — a late window starts no
  // second turn the phone's retry would also start.)
  await mustClaim(p.id);
  const images = p.images ?? [];
  const documents = p.documents ?? [];
  const council = p.council ?? null;
  // Item 1121 wave 2 (d): the chat's council runs on a ChatGPT chat too (piece (c): ChatGPT seats, the chat
  // chairs). Checked once the chat's own engine is connected (`ready`, inside `remoteSend`).
  const ready = async () => {
    await settleEngine();
    if (council && app.connection && app.connection.engine !== "claude-code" && !isCodex(app.connection.engine)) {
      throw new Error("a council runs on the Claude Code engine — switch the Mac to it first");
    }
  };
  // Through `remoteSend` with its files (1B's patch note 1): the turn is
  // not his typed input, and a busy chat refuses rather than queues.
  return remoteSend(p.chat, p.text, images, documents, council, p.spoken === true, ready);
}

// ---- a recurring job's run (item 746) ----

/** How long a refusal "before anything was sent" may take to arrive. */
const JOB_REFUSAL_MS = 2500;

/**
 * A job's run: its message into its own chat, off screen (`sendInChat`,
 * backlog 535) — the chat and project on his screen do not change, unlike
 * a phone's send, which opens the chat it names. The backend made the chat
 * and kept its agent's spec, held to the job's read-only policy, before
 * this (`jobs.rs`). Answers once the turn is on its way; a refusal before
 * anything was sent is thrown, and the job tries again in a minute.
 */
export async function runJob(p: {
  id?: number;
  chat: string;
  project: string | null;
  text: string;
  engine?: string | null;
}): Promise<{ status: "sent" }> {
  // Item 1177: a ChatGPT or Gemini job runs on its own engine, whatever the rail is on.
  const cli = p.engine === "codex" || p.engine === "gemini" ? p.engine : null;
  if (!cli && app.connection?.engine !== "claude-code") throw new Error("jobs run on the Claude Code engine — connect it on the Mac");
  if (chatRuns(p.chat)) throw new Error("its chat is still running a turn");
  if (cli) {
    await mustClaim(p.id);
    const name = app.projects.find((x) => x.id === p.project)?.name ?? null;
    return new Promise((resolve, reject) => {
      let settled = false;
      const timer = setTimeout(() => {
        if (settled) return;
        settled = true;
        resolve({ status: "sent" });
      }, JOB_REFUSAL_MS);
      void runCliInChat(p.chat, cli, p.text, { id: p.project, name }, (why) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        reject(new Error(why || "the Mac could not start the run"));
      });
    });
  }
  await api.canSendInChat(p.chat, p.project);
  await mustClaim(p.id);
  const name = app.projects.find((x) => x.id === p.project)?.name ?? null;
  return new Promise((resolve, reject) => {
    let settled = false;
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      resolve({ status: "sent" });
    }, JOB_REFUSAL_MS);
    sendInChat(p.chat, { id: p.project, name }, p.text, [], (why) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      reject(new Error(why || "the Mac could not start the run"));
    });
  });
}

// ---- the listeners ----

type Chatted = { id: number; chat: string; project?: string | null };

/** Register every phone handler on the window. Called once from `init`. */
export async function installRemoteHandlers(): Promise<void> {
  // A message: what became of it goes back through `remote_sent` (132).
  await listen<RemoteSendPayload>("remote-send", (e) => {
    const { id } = e.payload;
    runSend(e.payload).then(
      (outcome) => void api.remoteSent(id, outcome === "queued", null).catch(() => {}),
      (err: unknown) => void api.remoteSent(id, false, sentence(err)).catch(() => {}),
    );
  });
  await listen<{
    id: string;
    name: string;
    decision: ApprovalDecision;
    reason?: string | null;
    answer?: unknown;
    then?: "ask" | "auto" | null;
  }>("remote-approve", (e) => {
    const { id, name, decision, reason, answer: ans, then } = e.payload;
    void resolveApproval(id, name, decision, reason ?? undefined, ans ?? undefined, then ?? undefined);
  });
  // The phone names the chat it shows (backlog 159, A3); `null` is the
  // chat on screen.
  await listen<{ chat?: string | null } | null>("remote-cancel", (e) => void cancelTurn(e.payload?.chat ?? null));
  // 132 (a): the open is answered — opened, or why not (blocker 665's
  // rule: never away from a chat running on the Mac's screen).
  await listen<Chatted>("remote-open", (e) => {
    const { id, chat, project } = e.payload;
    void answer(id, async () => {
      await ensureChat(chat, project ?? null);
      return { chat: app.activeSessionId };
    });
  });
  await listen("remote-renamed", () => void refreshSessions());
  // Item 746: a recurring job's run, off screen in its own chat.
  await listen<{ id: number; chat: string; project?: string | null; text: string; engine?: string | null }>("remote-job", (e) => {
    const { id, chat, project, text, engine } = e.payload;
    void answer(id, () => runJob({ id, chat, project: project ?? null, text, engine: engine ?? null }));
  });
  // Item 246, wave 1: every answered call.
  await listen<Chatted & { action: ChatAction }>("remote-act", (e) => {
    const { id, chat, project, action } = e.payload;
    void answer(id, () => runAct(chat, project ?? null, action, id));
  });
  await listen<Chatted>("remote-context", (e) => {
    const { id, chat, project } = e.payload;
    void answer(id, () => runContext(chat, project ?? null));
  });
  await listen<Chatted & { targets: number[]; remove: boolean }>("remote-edit-context", (e) => {
    const { id, chat, project, targets, remove } = e.payload;
    void answer(id, () => runEditContext(chat, project ?? null, targets, remove));
  });
  await listen<Chatted & { change: LayerChange }>("remote-layers", (e) => {
    const { id, chat, project, change } = e.payload;
    void answer(id, () => runLayers(chat, project ?? null, change));
  });
  await listen<{ id: number; patch: RailPatch | null }>("remote-rail", (e) => {
    const { id, patch } = e.payload;
    void answer(id, async () => (patch ? runSetRail(patch) : railOf()));
  });
  await listen<{ id: number }>("remote-running", (e) => void answer(e.payload.id, async () => runningNow()));
  // Item 801: the phone's Brief, on this window's agent binary.
  await listen<{ id: number; text: string }>("remote-brief", (e) => void answer(e.payload.id, () => briefHere(e.payload.text)));
  // Item 993f: a card action from the phone's sheet runs in Rust; the window only names the rail's agent binary and
  // safe mode (as the Mac card's own action takes them, `refActApp.ts`). Nothing is run here.
  await listen<{ id: number }>("remote-ref-agent", (e) => void answer(e.payload.id, async () => ({ binary: app.draft.agentBinary.trim() || null, safeMode: app.draft.agentSafeMode === true })));
  await listen<ProjectOp & { id: number }>("remote-project", (e) => {
    const { id, ...op } = e.payload;
    void answer(id, () => runProject(op as ProjectOp));
  });
  // A note written or deleted from the phone: the lists re-read. An open
  // note here keeps its editor and its draft.
  await listen("remote-notes-changed", () => void refreshNotes());
  // Wave 2 (2A): an aside asked or stopped, and a chat's threads read.
  await listen<Chatted & { aside: AsideOp }>("remote-aside", (e) => {
    const { id, chat, project, aside } = e.payload;
    void answer(id, () => runAsideOp(chat, project ?? null, aside));
  });
  await listen<{ id: number; chat: string }>("remote-asides", (e) => {
    const { id, chat } = e.payload;
    void answer(id, async () => asideRows(chat));
  });
  // Item 1292: the phone's strip — what the chat's next message (or a thread's next question) tells it changed beside
  // it, and his × on one of them. The rows and the store are this window's (the Mac app closed, the phone has none).
  await listen<{ id: number; chat: string; req: PendingReq | null; project?: string | null }>("remote-pending-changes", (e) => {
    const { id, chat, req, project } = e.payload;
    void answer(id, async () => phonePending(chat, req, project ?? null));
  });
  await listen<{ id: number; chat: string; req: { recipient?: unknown; kind?: unknown; note?: unknown; path?: unknown } | null }>(
    "remote-drop-change",
    (e) => {
      const { id, chat, req } = e.payload;
      void answer(id, async () => {
        phoneDrop(chat, req);
        return {};
      });
    },
  );
  // Wave 5: Dream and Capture from the phone; the palette and the pause
  // for `/api/state`.
  await listen<{ id: number; kind: PassKind }>("remote-pass", (e) => {
    const { id, kind } = e.payload;
    void answer(id, () => runPass(kind));
  });
  startWindowStateFeed();
}
