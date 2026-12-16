// Moved out of state.svelte.ts by item 641 (pure move; state.svelte.ts re-exports every name it exported).
import * as api from "../api";
import { listen } from "@tauri-apps/api/event";
import { untrack } from "svelte";
import { isCodex, isGemini, offReason } from "../engineCaps";
import { compactNow } from "../compactCc.svelte";
import { compactHolds } from "../compactHold.svelte";
import { enqueueMessage, moveDraft, nextAttachmentId } from "../drafts.svelte";
import { noteMade, type ChatChoice } from "../chatChoice";
import { LIST_SCOPE } from "../undo";
import type { CouncilRequest } from "../council";
import { settlePlan } from "../browse";
import * as tabs from "../tabs";
import { chipsFromInputs } from "../midTurn";
import { adoptPending, mergeRows, rowsFromLog } from "../subagentRows";
import { fillHelperFigures } from "../helperFigures.svelte";
import { releaseStop } from "../stopState";
import { inViewLane } from "../viewLane";
import { UNFILED_TABS, carryTabsTo } from "../tabsStore";
import type { ChatKind, ChatMode, DocumentInput, ImageInput, SessionEvent } from "../types";
import { switchAside } from "./asides.svelte";
import { leaveNote } from "./notes.svelte";
import { frontOpenChat, dropChatTabs } from "./tabs.svelte";
import { pushUndo } from "./edits.svelte";
import { maybeAutoDream } from "./passes.svelte";
import { readCheckpoint } from "./usage.svelte";
import { refreshProjects, useProject } from "./projects.svelte";
import { clearPendingThread, bindPendingThread, defaultKind, firstTurnChat } from "./threads.svelte";
import { chatChoice, saveChatChoices, adoptChatRules } from "./connection.svelte";
import { canDeleteChat, keepPaneLog, loadPaneLog, refreshPaneLog, providerElsewhere, shownPaneChats } from "./running.svelte";
import { injectIntoTurn, openChatKey } from "./queue.svelte";
import { adoptsRead } from "../turnEndView";
import { tabFlush, tabMark } from "../tabTiming";
import { readOpened } from "../openedLogs";
import { app, sendUntyped, refreshSessions, newSession, park, unpark, detach, attach, stopClock, addToast } from "../state.svelte";

/**
 * Another chat on screen while a turn runs (backlog 159, pass 1): its log
 * read from disk, the running chat parked; the running chat asked for
 * again comes back with its stream.
 *
 * ~~`peek_session`, a reader that opens nothing~~ — since pass 2 step A1
 * (2026-09-24) the backend holds each chat behind its own lock and
 * `open_session` is a focus that answers during the turn, so the chat on
 * screen is the backend's open chat too: the prompt layers, the context
 * page and the other commands of the open chat act on it at once.
 */
async function peekSession(id: string): Promise<void> {
  if (app.background[id]) {
    await attach(id);
    return;
  }
  // The running chat to the background, and the chat opens as it would
  // with nothing running (backlog 159, A2).
  if (id !== app.activeSessionId && detach()) {
    await openSession(id);
    return;
  }
  if (id === app.activeSessionId) {
    if (app.view !== "chat") leaveNote();
    else frontOpenChat();
    app.openNext = "replace";
    return;
  }
  if (app.parked && id === app.parked.session) {
    await unpark();
    return;
  }
  // In the view's lane (item 686): an open asked for earlier answers first.
  const moved = await inViewLane(async () => {
    // The turn ended while it waited: an ordinary open, out of the lane.
    if (!app.busy || app.background[id]) return true;
    try {
      const events = await api.openSession(id);
      park();
      switchAside(id);
      app.activeSessionId = id;
      app.events = events;
      // Its recorded agents, as `openSession` (backlog 160).
      app.subagents = mergeRows(app.subagents, rowsFromLog(events, id));
      void fillHelperFigures(id, events); // Item 1077: their figures, from their transcripts.
      app.error = null;
      app.suggestion = null;
      leaveNote();
    } catch (e) {
      app.error = String(e);
      app.openNext = "replace";
    }
    return false;
  });
  if (moved) await openSession(id);
}

/** New chat on screen while a turn runs: refused only while the running
 *  turn is the pending chat's own first (one pending slot per project
 *  and kind — see `browse.ts`). */
export async function peekNew(mode?: ChatMode, kind?: ChatKind): Promise<void> {
  // As `peekSession` (backlog 159, A2): the running chat to the
  // background, New chat as with nothing running.
  if (detach()) {
    await newSession(mode, kind);
    return;
  }
  const running = app.parked ? app.parked.session : app.activeSessionId;
  if (running === null) {
    if (app.parked) {
      await unpark();
      return;
    }
    addToast("This chat is having its first turn — New chat opens when it ends");
    app.openNext = "replace";
    return;
  }
  // In the view's lane (item 686): an open asked for earlier lands first,
  // never over this New chat.
  const moved = await inViewLane(async () => {
    // The turn ended while it waited: an ordinary New chat, out of the lane.
    if (!app.busy) return true;
    park();
    switchAside(null);
    app.activeSessionId = null;
    clearPendingThread();
    app.events = [];
    app.pendingMode = mode ?? "normal";
    app.pendingKind = kind ?? defaultKind();
    app.error = null;
    app.suggestion = null;
    leaveNote();
    // The backend's open chat is New chat too (backlog 159, A1): it answers
    // during the turn now, and the kind asked for is the one its first
    // message makes. Best-effort: the turn's end re-aligns (`settleTurnView`).
    try {
      await api.newSession(app.pendingMode, app.pendingKind);
    } catch {
      // re-aligned at the turn's end
    }
    return false;
  });
  if (moved) await newSession(mode, kind);
}

/** The chat and project on screen (535f, the review's 534-1), taken
 *  before an await whose answer is "the open chat's events". */
export function viewMark(): { chat: string | null; project: string | null } {
  return { chat: app.activeSessionId, project: app.project?.id ?? null };
}

/** Whether the screen still shows the chat `mark` was taken on. */
export function sameView(mark: { chat: string | null; project: string | null }): boolean {
  return app.activeSessionId === mark.chat && (app.project?.id ?? null) === mark.project;
}

/** `call`'s events adopted as the view only while the chat it was made on
 *  is still on screen (534-1's class: rewind, edit, restore, remove and
 *  their undo/redo; the phone's unrewind): he may open another chat in
 *  the round trip, and that chat's view and size are its own. The change
 *  itself is on disk either way. `true` when adopted. */
export async function adoptOpen(call: () => Promise<SessionEvent[]>): Promise<boolean> {
  const mark = viewMark();
  const events = await call();
  if (!sameView(mark)) return false;
  app.events = events;
  return true;
}

/**
 * The turn's end, for the view (backlog 065, 159): the log re-synced and
 * the pending chat's draft moved to the chat it made — or, when he
 * browsed away, the running chat's record left on disk and the backend
 * re-opened on the chat on screen, so what the composer drains next goes
 * where he is looking. The plan is `settlePlan`'s, which the suite pins.
 */
export async function settleTurnView(
  pendingKey: string | null,
  chat: string | null = null,
  choice: ChatChoice | null = null,
): Promise<void> {
  const parked = app.parked;
  // A pane showing the parked chat reads its reply from its log (piece 5).
  if (parked?.session) refreshPaneLog(parked.session, parked.events);
  app.parked = null;
  // 535f (the review's 534-1): the chat on screen before the read — he
  // may click another in the round trip (busy is already false).
  const mark = viewMark();
  try {
    // The chat the turn ran in, whichever is open now (backlog 159, A1:
    // the backend's open chat follows the screen during the turn) — by
    // its id when known (A2: two turns may have run; "the latest" may be
    // the other's).
    const events = chat ? await api.transcript(false, chat) : await api.transcript(true);
    const first = events[0];
    const made = first && first.event === "session_created" ? first.id : null;
    // Left during the read: treated as browsed — its log stays on disk
    // and the chat he opened keeps its own (`openSession` aligned the
    // backend), but a New chat's draft still follows the chat it made.
    const left = !parked && !sameView(mark);
    const plan = left
      ? {
          adopt: false,
          activeSessionId: undefined,
          moveDraft: made !== null && pendingKey !== null && mark.chat === null ? ([pendingKey, made] as [string, string]) : null,
          realign: null,
        }
      : settlePlan({ parked, viewed: app.activeSessionId, made, pendingKey });
    // A New chat's agents, made before its id was known (backlog 160).
    if (made) adoptPending(app.subagents, made);
    // And the model and engine its first turn ran on (backlog 205), before
    // the view moves to it and the choice is read back.
    if (made && choice) {
      noteMade(chatChoice.choices, made, choice);
      saveChatChoices();
    }
    // And the subagent rules typed in its box (backlog 291).
    if (made) adoptChatRules(made);
    if (plan.moveDraft) moveDraft(plan.moveDraft[0], plan.moveDraft[1]);
    // Item 1184: never a read with fewer entries than are shown — the view
    // stays, and one more read a little later takes over when it is whole.
    const whole = adoptsRead(app.events, events);
    if (plan.adopt && whole) {
      app.events = events;
      landed(chat ?? made);
    }
    if (plan.activeSessionId !== undefined) app.activeSessionId = plan.activeSessionId;
    if (plan.adopt && !whole) void rereadLater(chat ?? made, viewMark());
    if (plan.realign?.kind === "open") app.events = await api.openSession(plan.realign.id);
    else if (plan.realign?.kind === "new") await api.newSession(app.pendingMode, app.pendingKind);
  } catch {
    // keep the locally-built view if re-sync fails — ~~and nothing more~~:
    // item 1282 (2026-12-14, load ~200): the read was refused ("the chat is
    // running a turn", the log's lock held) and never asked again, so the
    // turn's record never reached the screen; his next Send dropped its ghost
    // and the stopped reply, his mid-reply message and its answer vanished.
    // Asked again until it lands, as a short read is (1184).
    if (!parked && sameView(mark)) void rereadLater(chat, mark);
  } finally {
    // Item 615: the open chat now names it (or he left); the stand-in goes.
    firstTurnChat.chat = null;
  }
}

/**
 * Item 1282: the chats whose last turn's record has not reached the screen yet
 * (the turn's-end read was refused or short), each with the token of the
 * re-read that owns it — a newer turn's end takes the chat over. Keyed "" for
 * a New chat's first turn (no id on this side yet).
 */
const unlanded = new Map<string, symbol>();
const unlandedKey = (chat: string | null): string => chat ?? "";

/** Item 1282: the record of `chat`'s last turn is on screen (or another read took over). */
function landed(chat: string | null): void {
  unlanded.delete(unlandedKey(chat));
}

/** Item 1282: whether `chat`'s last turn ended without its record reaching the screen. */
export function recordPending(chat: string | null): boolean {
  return unlanded.has(unlandedKey(chat));
}

/** Item 1282: the re-read's waits — quick first (a lock held a moment after the turn), then every 30 s. */
export const REREAD_WAITS = [500, 1_000, 2_000, 4_000, 8_000, 15_000, 30_000];
/** Item 1282: past this the loop stops; the chat's next open or turn end reads the log whole anyway. */
export const REREAD_FOR_MS = 15 * 60_000;

/** Item 1184: the turn's-end read came back shorter than the screen (read
 *  before the log was flushed): read again, a few times, and adopt the first
 *  read that is whole — only while the same chat is on screen and idle.
 *  ~~A few times: at 1, 3 and 10 s, and never while a turn runs~~ — item 1282:
 *  also after a refused read, and until it lands (`REREAD_FOR_MS`); a turn
 *  running in the chat meanwhile only pauses it (its read is refused until
 *  that turn ends, whose own end re-reads and takes the chat over). */
async function rereadLater(chat: string | null, mark: { chat: string | null; project: string | null }): Promise<void> {
  const key = unlandedKey(chat);
  const mine = Symbol("reread");
  unlanded.set(key, mine);
  const ours = () => unlanded.get(key) === mine;
  let waited = 0;
  for (let n = 0; waited < REREAD_FOR_MS; n++) {
    const wait = REREAD_WAITS[Math.min(n, REREAD_WAITS.length - 1)];
    await new Promise((r) => setTimeout(r, wait));
    waited += wait;
    if (!ours()) return;
    // Another chat on screen: its open read its log whole; this one's is on disk.
    if (!sameView(mark)) return landed(chat);
    if (app.busy) continue;
    try {
      const events = chat ? await api.transcript(false, chat) : await api.transcript(true);
      if (!ours()) return;
      if (!sameView(mark)) return landed(chat);
      if (app.busy) continue;
      if (adoptsRead(app.events, events)) {
        app.events = events;
        return landed(chat);
      }
    } catch {
      // the view stays; the next try may read it
    }
  }
  if (ours()) landed(chat);
}

/**
 * Item 1283: a switch to the tab of the chat already open (from a note, a page, a split pane) while its last turn's
 * record has not reached the screen (`recordPending`: its turn's-end read was refused or short) re-reads it now
 * rather than waiting for the 1282 loop's next try — ~~a tab switch never refreshed a stale view~~. Adopted only while
 * the same chat is on screen and idle, and only when whole (`adoptsRead`).
 */
export async function rereadIfPending(chat: string | null): Promise<void> {
  if (!recordPending(chat) || app.busy) return;
  const mark = viewMark();
  try {
    const events = chat ? await api.transcript(false, chat) : await api.transcript(true);
    if (!sameView(mark) || app.busy || !recordPending(chat)) return;
    if (adoptsRead(app.events, events)) {
      app.events = events;
      landed(chat);
    }
  } catch {
    // the view stays; the 1282 loop asks again
  }
}

/**
 * Item 1283: `chat`'s log re-read after a change to it — a compaction, its Undo — and adopted only while `chat` is
 * still on screen when the read comes back (534-1's class: checked after the await, not before). A refused read (a
 * turn runs in the chat) or a failed one never throws to the caller — ~~it threw, and `compactNow` said "Compact did
 * not happen" after a compaction that had happened~~ — and is asked again in the background at `REREAD_WAITS`, up to
 * `REREAD_FOR_MS`, until it lands or another chat is on screen. Resolves with whether the first read was adopted.
 */
export async function reloadOpen(chat: string, own: { busy?: boolean } = {}): Promise<boolean> {
  if (await reloadOnce(chat, own.busy === true)) return true;
  if (app.activeSessionId === chat) void reloadLater(chat);
  return false;
}

/** Review 2026-12-15 (should-fix C): how long `reloadOpen` keeps asking — ~~15 min, as the turn's-end loop~~: a
 *  compaction's reload that is still refused after 2 min is left to the chat's next open or turn end. */
export const RELOAD_FOR_MS = 2 * 60_000;

/** One read of `chat` for `reloadOpen`: adopted when the chat is still on screen; `false` when refused or left.
 *  Review 2026-12-15 (should-fix C): never while a send or turn runs on screen (`app.busy` — set at his Send, before
 *  the backend's turn takes its mark), checked before and after the read: adopting then hid his just-sent message.
 *  `ownBusy`: the caller's own busy (the provider `compactSession`), which is no send. */
async function reloadOnce(chat: string, ownBusy = false): Promise<boolean> {
  if (app.activeSessionId !== chat) return false;
  if (app.busy && !ownBusy) return false;
  const mark = viewMark();
  try {
    const events = await api.transcript(false, chat);
    if (!sameView(mark)) return false;
    if (app.busy && !ownBusy) return false;
    app.events = events;
    landed(chat);
    return true;
  } catch {
    return false;
  }
}

/** `reloadOpen`'s background re-reads: the 1282 loop's waits, up to `RELOAD_FOR_MS`; another chat on screen ends it
 *  (its open read its log), and so does a send there (that turn's end reads the log whole). */
async function reloadLater(chat: string): Promise<void> {
  let waited = 0;
  for (let n = 0; waited < RELOAD_FOR_MS; n++) {
    const wait = REREAD_WAITS[Math.min(n, REREAD_WAITS.length - 1)];
    await new Promise((r) => setTimeout(r, wait));
    waited += wait;
    if (app.activeSessionId !== chat || app.busy) return;
    if (await reloadOnce(chat)) return;
  }
}

/** For the tests: forget every pending re-read. */
export function forgetUnlanded(): void {
  unlanded.clear();
}

export async function openSession(id: string): Promise<void> {
  if (app.background[id]) {
    await attach(id);
    return;
  }
  if (app.busy) {
    await peekSession(id);
    return;
  }
  // A ⌘-click's "open in a new tab" (`app.openNext`, backlog 099) is
  // consumed by the tab reflection, which runs only when the open changes
  // the view or the chat. Opening the chat already in front changes
  // neither, and a failed open changes nothing — so the modifier would
  // stay armed and the *next* plain click would open a tab (review E,
  // 2026-09-17). Both paths hand it back here; `newTab` does the same.
  // In the view's lane (item 686): what the screen is when its turn comes.
  const moved = await inViewLane(async () => {
    // A turn started, or this chat went to the background, while it waited.
    if (app.busy || app.background[id]) return true;
    await openNow(id);
    return false;
  });
  if (moved) await openSession(id);
}

/** `openSession`'s own work, in the view's lane. */
async function openNow(id: string): Promise<void> {
  const inFront = id === app.activeSessionId && app.view === "chat";
  // The chat being left, for the other pane when it shows it (piece 5).
  const leaving = app.activeSessionId;
  const leavingEvents = app.events;
  tabMark("lane"); // item 1186: the view's lane let this open run
  try {
    const events = await readOpened(id); // item 1186: an unchanged log is not sent again
    tabMark("read"); // item 1186
    app.events = events;
    // The aside thread stays with the chat being left and the opened
    // chat's comes back (backlog 130).
    switchAside(id);
    app.activeSessionId = id;
    if (leaving && leaving !== id) keepPaneLog(leaving, leavingEvents);
    app.error = null;
    // The chat's checkpoint, for the transcript's marker (backlog 104).
    void readCheckpoint(id);
    // The plan window and estimate belong to the chat you just left.
    app.agentTurn = null;
    app.agentInit = null;
    // ~~`app.subagents = []`~~ (backlog 160): the rows stay, keyed by
    // chat, and this chat's recorded agents join them from its log.
    app.subagents = mergeRows(app.subagents, rowsFromLog(app.events, id));
    void fillHelperFigures(id, app.events); // Item 1077: their figures, from their transcripts.
    app.suggestion = null;
    leaveNote();
    // Backlog 297: in front as the open chat, but maybe behind a tab that
    // changes nothing global (a thread's) — its tab comes forward.
    if (inFront) frontOpenChat();
    if (inFront) app.openNext = "replace";
    tabMark("set"); // item 1186: the globals are set; Svelte draws them next
    tabFlush("drawn"); // bench only: Svelte's drawing of them, measured
  } catch (e) {
    app.error = String(e);
    app.openNext = "replace";
  }
}

/** Compact the active session: earlier turns collapse into a summary. */
export async function compactSession(): Promise<void> {
  if (!app.connection || app.busy) return;
  // Item 1121: a ChatGPT chat compacts as a Claude chat does — his Compact (`compactNow`, the same
  // command; Codex compacts on OpenAI's server). This API-engine path never runs on it.
  // Item 1125: never on a Gemini chat (Rust refuses it too) — the one line says why.
  if (isGemini(app.connection.engine)) return addToast(offReason("gemini", "compact")!);
  if (isCodex(app.connection.engine)) {
    const chat = app.activeSessionId;
    if (!chat) return addToast("Nothing to compact yet — send a message first");
    await compactNow(chat, app.project?.id ?? null, (t) => addToast(t), async () => void (await reloadOpen(chat)), "mac", "click", true);
    return;
  }
  releaseStop(stopClock);
  // Item 1283: the chat compacted, for its reload after the await.
  const compacted = app.activeSessionId;
  app.busy = true;
  app.error = null;
  try {
    const res = await api.compact();
    if (res.interrupted) {
      addToast("compaction cancelled — session unchanged");
    } else {
      addToast("session compacted");
      if (compacted) await reloadOpen(compacted, { busy: true }); // its own busy, no send
      else app.events = await api.transcript();
      void maybeAutoDream();
    }
  } catch (e) {
    app.error = String(e);
  } finally {
    app.busy = false;
    void refreshSessions();
  }
}

export async function deleteSession(id: string): Promise<void> {
  // ~~`if (app.busy) return;`~~ — A4: a running chat is refused in words,
  // another chat is deleted while a turn runs (the backend refuses only the
  // running one, since A1).
  if (!canDeleteChat(id)) {
    addToast("That chat is running a turn — delete it when the turn ends");
    return;
  }
  let full: string;
  try {
    full = await api.deleteSession(id, app.activeSessionId);
    if (id === app.activeSessionId || full === app.activeSessionId) {
      switchAside(null); // its asides stay its own (backlog 203), for the undo
      app.activeSessionId = null;
      clearPendingThread();
      app.events = [];
    }
    dropChatTabs(full);
  } catch (e) {
    addToast(String(e));
    await refreshSessions();
    return;
  }
  await refreshSessions();
  // A delete is a move to the trash, so its undo is the move back — and,
  // when nothing is open, the chat reopened, since that is where the user
  // was. On the list's stack: after the delete there is no chat to hold it.
  pushUndo(LIST_SCOPE, {
    label: "delete",
    undo: async () => {
      await api.restoreSession(full);
      await refreshSessions();
      if (app.activeSessionId === null) await openSession(full);
    },
    redo: async () => {
      await api.deleteSession(full, app.activeSessionId);
      if (full === app.activeSessionId) {
        switchAside(null);
        app.activeSessionId = null;
        clearPendingThread();
        app.events = [];
      }
      await refreshSessions();
    },
  });
}

/**
 * *Move to project…* (nightshift backlog 370): the chat leaves this
 * project's list for project `to`'s (null: the unfiled chats), while the
 * app runs. Refused in words while its turn runs, like a delete. Its id
 * does not change, so its draft and queued rows (keyed by the id, backlog
 * 375) go with it untouched; its chat tab goes to the other project's
 * stored workspace (`carryTabsTo`), the rest of its tabs close here.
 * No undo: the chat is no longer in this list to move back from — it is
 * moved back from the other project's list the same way.
 */
export async function moveSession(id: string, to: string | null): Promise<boolean> {
  if (!canDeleteChat(id)) {
    addToast("That chat is running a turn — move it when the turn ends");
    return false;
  }
  const carried = tabs
    .allTabs(app.tabs)
    .filter((t) => t.content.kind === "chat" && t.content.session === id)
    .map((t) => t.content);
  let full: string;
  try {
    full = await api.moveSession(id, to);
  } catch (e) {
    addToast(String(e));
    await refreshSessions();
    return false;
  }
  if (id === app.activeSessionId || full === app.activeSessionId) {
    switchAside(null);
    app.activeSessionId = null;
    clearPendingThread();
    app.events = [];
  }
  dropChatTabs(full);
  if (typeof localStorage !== "undefined") carryTabsTo(localStorage, to ?? UNFILED_TABS, carried);
  await refreshSessions();
  const where = to === null ? "No project (unfiled chats)" : (app.projects.find((p) => p.id === to)?.name ?? "the other project");
  addToast(`Moved to ${where}`);
  void refreshProjects();
  return true;
}

/**
 * A message from the phone (backlog 091): for the open chat, or for one
 * that is opened first. `openSession` refuses while a turn runs (blocker
 * 182) and can fail; either way the chat asked for is not the one open,
 * and the words must be held under *its* key — before review E
 * (2026-09-17) they were queued under the open chat's and went into it
 * at that turn's end. ~~Held this way they show in the asked-for chat's
 * queue when it is opened, and go with its next send or *Send next*.~~
 * Since backlog 132 (2026-09-17) the phone is told instead: the answer
 * is `"sent"` (the turn starts), `"queued"` (the open chat is running a
 * turn; the message is in its composer queue and goes when that turn
 * ends), or a thrown sentence — the chat asked for could not be opened
 * (busy in another chat, a bad id), or no engine is connected — and the
 * listener turns that into a 409, so the phone keeps the text in its own
 * queue and tries again when the Mac is idle. Nothing is held here for a
 * chat that is not open: that queue drained only when he opened the chat
 * and pressed Send next, which the phone could not see.
 */
export async function remoteSend(
  chat: string | null,
  text: string,
  images: ImageInput[] = [],
  documents: DocumentInput[] = [],
  council: CouncilRequest | null = null,
  spoken = false,
  /** Item 1121 wave 2 (d): run once the chat is open and nothing runs in it, before the send — the phone's
   *  wait for the chat's own engine (`settleEngine`); a throw refuses the send, the phone keeps the text. */
  ready?: () => Promise<void>,
): Promise<"sent" | "queued"> {
  if (chat && chat !== app.activeSessionId) {
    if (app.busy) throw new Error("the desktop is busy in another chat — held on the phone until it is free");
    await openSession(chat);
    if (chat !== app.activeSessionId) {
      throw new Error(app.error ? `the desktop could not open that chat: ${app.error}` : "the desktop could not open that chat");
    }
  }
  // Item 1299: a compaction being written for the chat holds the phone's message in the Mac's queue as it holds his own.
  const compactHeld = !app.busy && compactHolds(app.activeSessionId);
  if (app.busy || providerElsewhere() || compactHeld) {
    // ~~The Mac's queue holds `Attachment`s, not the phone's `ImageInput`s:
    // a message with files or a council stays on the phone until the turn ends.~~
    // Backlog 339: into the running turn at its next step, as a typed
    // one goes — files too, as queue chips. A council, or files while the
    // engine is busy in another chat, still wait on the phone.
    const chips = chipsFromInputs(images, documents, nextAttachmentId);
    if (council !== null || (chips.length > 0 && !compactHeld && (!app.busy || app.parked)))
      throw new Error("this chat is running a turn on the Mac — the message and its files are held on the phone until it ends");
    const key = openChatKey();
    const row = enqueueMessage(key, text, chips, [], compactHeld);
    if (app.busy && !app.parked) void injectIntoTurn(key, row);
    return "queued";
  }
  if (ready) await ready();
  if (!app.connection) throw new Error("no engine is connected on the desktop — connect one there first");
  // The Mac's new-chat screen in a thread (item 510): bound before the phone
  // hears the message was taken, so a refusal leaves it held there.
  if (!(await bindPendingThread())) throw new Error(app.error ?? "the desktop could not bind the new chat's thread");
  // Answered before the turn, not after: `send` resolves at the turn's
  // end, and the phone is waiting to hear the message was taken. A queued
  // message (above) goes later as a typed one — spoken or not, the words
  // are kept; only the "for the ear" note is lost.
  void sendUntyped(text, images, documents, council, spoken);
  return "sent";
}

/**
 * A new chat from the phone (item 246): in `project` when it names one
 * that is not open (the window switches to it, as the project menu does),
 * then the New chat state, then the message — which creates the log, as a
 * first message typed here does. Refused, never queued, while a turn runs:
 * leaving the running chat's project mid-turn is not the phone's call.
 */
export async function remoteNewChat(
  project: string | null,
  text: string,
  /** Item 1121 wave 2 (d): as `remoteSend`'s — the New chat's engine (the rail's, ChatGPT included) connected. */
  ready?: () => Promise<void>,
): Promise<"sent" | "queued"> {
  if (app.busy) throw new Error("the desktop is running a turn — start the new chat when it ends");
  if (project && project !== app.project?.id) {
    await useProject(project);
    if (app.project?.id !== project) throw new Error("the desktop could not open that project");
  }
  await newSession();
  if (app.activeSessionId !== null) throw new Error(app.error ? `the desktop could not start a chat: ${app.error}` : "the desktop could not start a chat");
  if (ready) await ready();
  if (!app.connection) throw new Error("no engine is connected on the desktop — connect one there first");
  void sendUntyped(text);
  return "sent";
}

/** Item 1174b review fix 5: replaced chats the window could not re-read
 *  then (a turn ran here); re-read when the turn ends. */
const staleReplaced = new Set<string>();

/**
 * Item 1174b: a sync pass swapped the phone's newer version of these chats
 * in over the Mac's untouched copies (the backend re-read each held one in
 * place). The open chat's events are re-read where they stand: the new
 * turns join the end, the rows already drawn stay (scroll kept, no flash),
 * and the composer's draft is untouched (drafts live in the window, never
 * in the log). While a turn runs here it is marked stale and re-read at
 * the turn's end ([`rereadIfStale`]). A pane showing one re-reads its log;
 * a chat shown nowhere is left alone (review fix 6).
 */
export async function rereadReplaced(chats: string[]): Promise<void> {
  for (const id of chats) {
    if (id !== app.activeSessionId) {
      // Opened later, it is read from disk then.
      if (shownPaneChats().has(id)) void loadPaneLog(id);
      continue;
    }
    await inViewLane(async () => {
      if (app.busy || app.background[id] || app.activeSessionId !== id) {
        staleReplaced.add(id);
        return;
      }
      const events = await api.openSession(id);
      if (app.activeSessionId !== id || app.busy) {
        staleReplaced.add(id);
        return;
      }
      staleReplaced.delete(id);
      app.events = events;
      app.subagents = mergeRows(app.subagents, rowsFromLog(events, id));
    });
  }
}

/** Review fix 5: the open chat, replaced while a turn ran here, is re-read
 *  once no turn runs. */
export async function rereadIfStale(): Promise<void> {
  const id = app.activeSessionId;
  if (app.busy || !id || !staleReplaced.has(id)) return;
  await rereadReplaced([id]);
}

if (typeof window !== "undefined") {
  void listen<{ chats: string[] }>("away-replaced", (e) => {
    const chats = Array.isArray(e.payload?.chats) ? e.payload.chats.filter((c): c is string => typeof c === "string") : [];
    if (chats.length > 0) void rereadReplaced(chats).catch(() => {});
  }).catch(() => {});
  $effect.root(() => {
    $effect(() => {
      void app?.busy;
      void app?.activeSessionId;
      untrack(() => void rereadIfStale().catch(() => {}));
    });
  });
}
