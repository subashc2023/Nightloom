// Moved out of state.svelte.ts by item 641 (pure move; state.svelte.ts re-exports every name it exported).
import * as api from "../api";
import { draftKey, clearInjected, queueAfterTurn, ranKey, shiftQueue, requeueFront, type QueuedMessage, markInjected, markSendNow, readDraft, dropQueued, setHurriedTakenHook } from "../drafts.svelte";
import { invoke } from "@tauri-apps/api/core";
import { midTurnWire, sendNowToast, type SendNowResult } from "../midTurn";
import { carriesAlone, FOLLOWS, pendingFor, type ReplyResult } from "../askReply";
import type { Attachment } from "../types";
import { rowsOf } from "../subagentRows";
import { besideAgentsToast, runningAgents } from "../sessionCut";
import { mainNow } from "../interruptLit";
import { app, fg, turnWasStopped, cancelTurn, resolveApproval, addToast } from "../state.svelte";
import { isGemini, isOtherCli } from "../engineCaps";
import { splitChips } from "../attachFiles.svelte";

/** The "still running" asks already toasted (backlog 329), by turn and tasks. */
export const stillRunningAsked = new Set<string>();

/**
 * A message he queued while the chat on screen runs a turn, sent into that
 * turn (nightshift backlog 328): the CLI takes it at the turn's next step,
 * as Claude Code does, instead of holding it for the turn's end. ~~Text only
 * — a row with files waits for the next turn as before (backlog 089).~~
 * Since backlog 339 (2026-10-11) its images and documents go too, as the
 * opening line's content blocks; only a `file` chip, or one still
 * converting, waits for the turn's end (`midTurnWire`). The row stays in
 * the queue, marked, until the turn takes it; one the turn never takes is
 * sent as the next message (`settleInjected`).
 */
export async function injectIntoTurn(key: string, q: { id: number; text: string; attachments: Attachment[] }): Promise<void> {
  // Item 536: every return that leaves the row un-handed says why
  // (`handWhy`), so its bubble and its Send now know — before, each was
  // silent and the row just read "goes when this turn ends".
  const turn = fg;
  if (!turn) return noteHand(key, q.id, "no-turn");
  if (!app.busy) return noteHand(key, q.id, "not-busy");
  if (app.parked) return noteHand(key, q.id, "parked");
  // Only into the row's own chat's turn (375 review): a caller holding a
  // stale key (a composer torn down by a chat or project switch) must not
  // hand another chat's row to the turn on screen.
  if (!turnOwnsKey(turn, key)) return noteHand(key, q.id, "other-chat");
  // A prompt waits on him (item 522): no process runs to take a message,
  // and the turn only goes on by an answer — so the message is the answer.
  // Before the provider check (item 1178): a ChatGPT or Gemini turn is a
  // `provider` turn here, and its question card takes a message the same way.
  if (pendingFor(app.pendingApprovals, app.connection?.engine)) {
    await replyToPending(key, q);
    return;
  }
  // The provider engine has no inbox (item 536): nothing to hand in to.
  if (turn.provider) return noteHand(key, q.id, "provider");
  const wire = midTurnWire(q.attachments);
  if (!wire) return noteHand(key, q.id, "files");
  if (!q.text.trim() && wire.images.length + wire.documents.length === 0) return noteHand(key, q.id, "empty");
  const id = crypto.randomUUID();
  // Marked first: a delivery event can come back before the call does.
  markInjected(key, q.id, { id, turn: turn.key });
  let sent = false;
  let threw = false;
  try {
    sent = await api.injectMessage(turn.key, id, q.text, wire.images, wire.documents);
  } catch {
    sent = false;
    threw = true;
  }
  if (sent) noteHand(key, q.id, null);
  if (!sent && readDraft(key).queue.find((r) => r.id === q.id)?.inject?.id === id) {
    clearInjected(key, q.id);
    noteHand(key, q.id, threw ? "error" : "no-inbox");
    // No process with a stdin runs now — a question waiting on his answer,
    // say (backlog 374): tried again when the turn's next process starts,
    // ~~and only then~~ — item 536: and on the turn's next event and every
    // `RETRY_HAND_MS` while it runs, not at its end.
    const later = injectLater.get(turn.key) ?? [];
    if (!later.some((r) => r.key === key && r.qid === q.id)) later.push({ key, qid: q.id });
    injectLater.set(turn.key, later);
    retryHandSoon(turn.key);
  }
}

/**
 * Why a row sent while a turn runs is not handed to it (item 536), by
 * `handKey(key, qid)`: which return of `injectIntoTurn` fired. `no-inbox`
 * and `error` are retried while the turn runs; the rest cannot be handed
 * in, and their Send now is Stop + send.
 */
export type HandReason = "no-turn" | "not-busy" | "parked" | "other-chat" | "provider" | "files" | "empty" | "no-inbox" | "error";
export const handWhy = $state<Record<string, HandReason>>({});
export function handKey(key: string, qid: number): string {
  return `${key}#${qid}`;
}
function noteHand(key: string, qid: number, r: HandReason | null): void {
  const k = handKey(key, qid);
  if (r === null) delete handWhy[k];
  else if (handWhy[k] !== r) handWhy[k] = r;
}
/** The reason the row is not handed in, if one was recorded (item 536). */
export function handReason(key: string, qid: number): HandReason | null {
  return handWhy[handKey(key, qid)] ?? null;
}

/** How often an un-handed row is tried again while its turn runs (536). */
export const RETRY_HAND_MS = 1500;
const handTimers = new Map<string, ReturnType<typeof setTimeout>>();
/** Try the turn's held-back rows again shortly — once per turn at a time. */
function retryHandSoon(turnKey: string): void {
  if (handTimers.has(turnKey)) return;
  handTimers.set(
    turnKey,
    setTimeout(() => {
      handTimers.delete(turnKey);
      if (fg?.key === turnKey && app.busy && !app.parked) retryInjects(turnKey);
    }, RETRY_HAND_MS),
  );
}
/** A turn event on screen (item 536): rows it could not take yet are
 *  tried again soon, rather than at the turn's end. */
export function nudgeInjects(turnKey: string): void {
  if (injectLater.has(turnKey)) retryHandSoon(turnKey);
}

/**
 * His message in place of an answer (nightshift item 522, 2026-11-09): the
 * prompt waiting in the chat on screen — the model's question, a plan, a
 * permission or browser prompt — is refused with the queued row's words as
 * the reason, so the model reads them in the call's result and the turn
 * goes on (`askReply.ts`). The row stays in the queue, marked, until the
 * turn reports it delivered; a resume that fails leaves it an ordinary
 * held message, and an answer that cannot be given puts the card back.
 * A row with files cannot ride in a reason: the call is refused saying a
 * message follows, and the row is handed to the resumed process whole.
 */
export async function replyToPending(key: string, q: { id: number; text: string; attachments: Attachment[] }): Promise<ReplyResult> {
  const turn = fg;
  if (!turn || !app.busy || app.parked || !turnOwnsKey(turn, key)) return "none";
  const req = pendingFor(app.pendingApprovals, app.connection?.engine);
  if (!req) return "none";
  if (carriesAlone(q)) {
    const id = crypto.randomUUID();
    markInjected(key, q.id, { id, turn: turn.key, reply: true });
    const ok = await resolveApproval(req.id, req.name, "deny", undefined, undefined, undefined, undefined, { text: q.text.trim(), id });
    if (!ok) {
      clearInjected(key, q.id);
      return "failed";
    }
    return "sent";
  }
  // With files: handed in at the resumed process's `init` (as 374's
  // rows). A chip no running turn can take (a file by path, one still
  // converting) leaves the row for the turn's end, which the refusal
  // brings on — the model is told a message follows and to wait for it.
  if (midTurnWire(q.attachments)) {
    const later = injectLater.get(turn.key) ?? [];
    if (!later.some((r) => r.key === key && r.qid === q.id)) later.push({ key, qid: q.id });
    injectLater.set(turn.key, later);
  }
  const ok = await resolveApproval(req.id, req.name, "deny", FOLLOWS, undefined, undefined, undefined, undefined, "replied");
  return ok ? "follows" : "failed";
}

/**
 * Whether a queued row under draft key `key` belongs to `turn`'s chat
 * (nightshift backlog 375, review 2026-10-18): the turn's chat id, or —
 * for a New chat's first turn — its pending key or the chat that key
 * became. Anything else is another chat's message.
 */
export function turnOwnsKey(turn: { chat: string | null; pendingKey?: string | null }, key: string): boolean {
  if (turn.chat !== null && turn.chat === key) return true;
  const p = turn.pendingKey;
  return p != null && (p === key || ranKey(p) === key);
}

/** The open chat's draft key, read from the app now (375). */
export function openChatKey(): string {
  return draftKey(app.activeSessionId, app.project?.id, app.pendingMode, app.pendingThread);
}

/**
 * The row a background send takes from chat `key` (blocker 1467): only
 * when the ended turn owns that key (`turnOwnsKey`, 375) — its own chat's
 * queue, never the open one's. `null`: nothing goes.
 */
export function takeQueuedFor(turn: { chat: string | null; pendingKey?: string | null }, key: string): QueuedMessage | null {
  if (!turnOwnsKey(turn, key)) return null;
  return shiftQueue(key);
}

/**
 * The queued row a drain sends next (nightshift backlog 375): taken from
 * the **open** chat's queue — `send()` goes to the open chat, so the row
 * must come from the same place — never from `composerKey`, which a
 * composer torn down by a chat or project switch holds stale (Svelte
 * 5.56: a derived read after its owner is destroyed returns its last
 * value, `derived_inert`; measured 2026-10-18). An aside's key is its own
 * and stable. After a turn (`from`, the key the turn left from), only when
 * that turn was the open chat's. `null`: nothing goes.
 */
export function takeQueued(composerKey: string, aside: boolean, from?: string): QueuedMessage | null {
  const live = aside ? composerKey : openChatKey();
  if (from !== undefined && queueAfterTurn(from, live) === null) return null;
  return shiftQueue(live);
}

/**
 * Rows the running turn could not take when he queued them, by turn key
 * (backlog 374): no process with a stdin was running — the deferred
 * question's wait, before its resume (which takes messages since 374), or
 * a `/command` turn on argv. Each is tried again at the turn's next
 * `agent_init` (every CLI process, and every command in one, sends one).
 */
export const injectLater = new Map<string, { key: string; qid: number }[]>();

/** Send the turn's held-back rows into it now (374); a row taken back,
 *  sent, or already handed in meanwhile is skipped. */
export function retryInjects(turnKey: string): void {
  const rows = injectLater.get(turnKey);
  if (!rows) return;
  injectLater.delete(turnKey);
  for (const { key, qid } of rows) {
    const q = readDraft(key).queue.find((r) => r.id === qid);
    if (q && !q.inject) void injectIntoTurn(key, q);
  }
}

/**
 * Send now (nightshift backlog 339): a row already sent into the running
 * turn is re-sent with the CLI's `priority: "now"`, which stops the step
 * it is in — a long Bash, say — and delivers it at once, the turn going
 * on (measured on CLI 2.1.296). Without it the row goes at the next step,
 * as before. Returns what he is told.
 */
/**
 * Item 1281 (his "it just waits for ten more seconds"): each Send now's parts, one line in `logs/tab-timing.log` —
 * the CLI's answer to the cancel (Nightloom waits up to 5 s for it), then, once Claude takes the row, click to taken.
 * Measured so the next slow one says where the seconds went.
 */
function timingLine(text: string): void {
  try {
    void invoke("tab_timing", { text: `send-now ${text}` }).catch(() => {});
  } catch {
    // no backend (tests, a harness page)
  }
}
setHurriedTakenHook((key, nowAt) => timingLine(`${key.slice(0, 12)}: taken ${Date.now() - nowAt} ms after the CLI accepted Send now`));

export async function sendNowRow(key: string, qid: number, sayNotRunning = true): Promise<SendNowResult> {
  const inj = readDraft(key).queue.find((r) => r.id === qid)?.inject;
  if (!inj) return "not_running";
  if (inj.after !== undefined) return "delivered";
  if (inj.now) return "sent";
  let r: SendNowResult = "not_running";
  const t0 = performance.now();
  try {
    r = await api.sendNowInjected(inj.turn, inj.id);
  } catch {
    r = "not_running";
  }
  timingLine(`${key.slice(0, 12)}: CLI answered "${r}" in ${Math.round(performance.now() - t0)} ms`);
  if (r === "sent") markSendNow(key, qid);
  // Item 536: a caller that falls back to Stop + send says so itself.
  const toast = r === "not_running" && !sayNotRunning ? null : sendNowToast(r);
  if (toast) addToast(toast);
  return r;
}

/**
 * What *Send now* on a pending row does (item 536 — his "there's
 * literally no option to send now"): `now`, Claude Code's own send now on
 * a row already handed in; `hand`, hand it in first and then that — and
 * Stop + send if the turn cannot take it; `stop`, Stop the turn (the
 * reply so far stays) and send the row at once as the next message — the
 * provider engine, a row with a file chip, any turn with no inbox;
 * `reply`, in place of the answer a prompt waits on (522); `none`, nothing
 * to do (already going, or this row is not the running turn's chat's).
 */
export type SendNowPlan = "now" | "hand" | "stop" | "reply" | "none";
export function sendNowPlan(key: string, qid: number): SendNowPlan {
  const q = readDraft(key).queue.find((r) => r.id === qid);
  if (!q || !app.busy || app.parked) return "none";
  const inj = q.inject;
  if (inj && (inj.reply || inj.now || inj.after !== undefined)) return "none";
  const turn = fg;
  // Never another chat's turn: a Stop here would end a turn that is not
  // this row's, and the row would go nowhere sooner.
  if (!turn || !turnOwnsKey(turn, key)) return "none";
  if (pendingFor(app.pendingApprovals, app.connection?.engine)) return "reply";
  if (inj) return "now";
  if (turn.provider || !midTurnWire(q.attachments)) return "stop";
  const why = handReason(key, qid);
  return why === "provider" || why === "files" || why === "empty" ? "stop" : "hand";
}

/**
 * A Stop pressed for *Send now* (item 536): the row the stopped turn's end
 * sends at once, into its own chat (`key`), whatever the queue's hold
 * after a Stop says. Taken once, by the composer's drain
 * (`takeStopSend`); a row gone by then (taken by the turn, cancelled)
 * sends nothing — never twice.
 */
export const stopSend = $state<{ key: string | null; qid: number | null; at: number }>({ key: null, qid: null, at: 0 });
/** A forced send older than this is stale (he moved on): dropped. */
const STOP_SEND_TTL_MS = 10 * 60 * 1000;
export function stopSendFor(key: string): number | null {
  return stopSend.key === key && stopSend.qid !== null ? stopSend.qid : null;
}
/** The row to send at once in chat `key`, once the turn is over; taken
 *  (cleared) by this call. `null` while a turn runs or for another chat. */
export function takeStopSend(key: string, now = Date.now()): number | null {
  if (app.busy || stopSend.key === null || stopSend.qid === null) return null;
  if (now - stopSend.at > STOP_SEND_TTL_MS) {
    stopSend.key = null;
    stopSend.qid = null;
    return null;
  }
  if (stopSend.key !== key) return null;
  const qid = stopSend.qid;
  stopSend.key = null;
  stopSend.qid = null;
  return qid;
}
/** Row `qid` to the head of chat `key`'s queue, unsent (536); false when
 *  it is not there any more. */
export function frontQueued(key: string, qid: number): boolean {
  const q = readDraft(key).queue.find((r) => r.id === qid);
  if (!q) return false;
  if (q.inject?.after !== undefined) return false;
  dropQueued(key, qid);
  // Item 1314: everything the row carries goes with it (his staged answers, a compaction's hold) — only the
  // hand-in into the turn is dropped, since it is no longer tried into the turn.
  const row: QueuedMessage = { ...q };
  delete row.inject;
  requeueFront(key, row);
  return true;
}

/** Stop the running turn and send row `qid` at once as the next message
 *  (item 536). `stopping` when the Stop went out. */
export async function stopAndSendRow(key: string, qid: number): Promise<"stopping" | "none"> {
  const turn = fg;
  if (!turn || !app.busy || app.parked || !turnOwnsKey(turn, key)) return "none";
  const q = readDraft(key).queue.find((r) => r.id === qid);
  if (!q || q.inject?.after !== undefined || q.inject?.reply) return "none";
  // First in its queue, so whatever sends next sends it; no longer tried
  // into the turn being stopped.
  if (!frontQueued(key, qid)) return "none";
  const later = injectLater.get(turn.key);
  if (later) injectLater.set(turn.key, later.filter((r) => !(r.key === key && r.qid === qid)));
  stopSend.key = key;
  stopSend.qid = qid;
  stopSend.at = Date.now();
  await cancelTurn();
  // The Stop did not go out (its toast says why): nothing is forced.
  if (!turnWasStopped() && app.busy && stopSend.qid === qid) {
    stopSend.key = null;
    stopSend.qid = null;
    return "none";
  }
  return "stopping";
}

/** Send now while agents run (item 703): handed in without a stop, or
 *  held; `sent` when the turn has it, `none` when held. */
async function sendBesideAgents(key: string, qid: number, plan: SendNowPlan, agents: string[]): Promise<SendNowResult | "none"> {
  if (plan === "hand") {
    const q = readDraft(key).queue.find((r) => r.id === qid);
    if (!q) return "delivered";
    await injectIntoTurn(key, q);
  }
  const row = readDraft(key).queue.find((r) => r.id === qid);
  if (!row || row.inject?.after !== undefined) return "delivered";
  if (row.inject?.reply) return "sent";
  addToast(besideAgentsToast(agents, row.inject ? "handed" : "held"));
  return row.inject ? "sent" : "none";
}

/**
 * *Send now* since item 720 (his "the default should be slip"): the row
 * slips into the running turn — handed in, read at Claude's next gap —
 * and nothing is ever stopped. `sent` when the turn holds it, `delivered`
 * when it already took it, `none` when it cannot go in (it waits for the
 * turn's end, and its bubble says why).
 */
export async function slipRow(key: string, qid: number): Promise<"sent" | "delivered" | "none"> {
  const q = readDraft(key).queue.find((r) => r.id === qid);
  if (!q) return "delivered";
  if (q.inject) return q.inject.after !== undefined ? "delivered" : "sent";
  const plan = sendNowPlan(key, qid);
  if (plan !== "hand") return "none";
  await injectIntoTurn(key, q);
  const after = readDraft(key).queue.find((r) => r.id === qid);
  if (!after) return "delivered";
  return after.inject ? "sent" : "none";
}

/** The running agents beside the open turn (item 703), by name. */
export function agentsBeside(): string[] {
  return runningAgents(rowsOf(app.subagents, fg?.chat ?? app.activeSessionId));
}

/** Item 1273: the turn key a pinned aside's running answer takes mid-answer messages under (`aside_turn_key`). */
export function asideTurnKey(seq: number): string {
  return `aside-${seq}`;
}

/**
 * Item 1273 (his "Can this not be fixed? Why did you stop it?"): a message sent while a pinned aside answers joins
 * that answer — its own CLI session, on stdin, as the chat's turn takes one (`injectIntoTurn`): read at the
 * answer's next step, during a tool call or after text alike. The row stays queued, marked, until the answer takes
 * it (`message_delivered` drops it); one the answer never took goes as the next question, as before. Retried while
 * the answer runs when its process is not taking messages yet. `asking` reads the aside's live exchange now.
 */
export async function injectIntoAside(key: string, q: { id: number; text: string; attachments: Attachment[] }, asking: () => { seq: number; pinned?: boolean } | null): Promise<boolean> {
  const t = asking();
  if (!t?.pinned) return false;
  const wire = midTurnWire(q.attachments);
  if (!wire) {
    noteHand(key, q.id, "files");
    return false;
  }
  if (!q.text.trim() && wire.images.length + wire.documents.length === 0) {
    noteHand(key, q.id, "empty");
    return false;
  }
  const turn = asideTurnKey(t.seq);
  const id = crypto.randomUUID();
  // Marked first: a delivery event can come back before the call does.
  markInjected(key, q.id, { id, turn });
  let sent = false;
  try {
    sent = await api.injectMessage(turn, id, q.text, wire.images, wire.documents);
  } catch {
    sent = false;
  }
  if (sent) {
    noteHand(key, q.id, null);
    return true;
  }
  if (readDraft(key).queue.find((r) => r.id === q.id)?.inject?.id === id) clearInjected(key, q.id);
  noteHand(key, q.id, "no-inbox");
  // Not taking messages yet (its process starting): again shortly, while this same answer runs.
  setTimeout(() => {
    const now = asking();
    const row = readDraft(key).queue.find((r) => r.id === q.id);
    if (now && now.seq === t.seq && row && !row.inject) void injectIntoAside(key, row, asking);
  }, RETRY_HAND_MS);
  return false;
}

/**
 * Item 1273: *Send now* on a pinned aside's held message is Claude Code's own send now — the step the answer is in
 * is cut and it reads the message at once; the answer goes on (never a Stop). A row not handed in yet is handed in
 * first. Returns false when the answer could not take it (the row stays queued; it goes when the answer ends).
 */
export async function asideJoinNow(key: string, qid: number, asking: () => { seq: number; pinned?: boolean } | null): Promise<boolean> {
  const row = readDraft(key).queue.find((r) => r.id === qid);
  if (!row) return true;
  if (!row.inject && !(await injectIntoAside(key, row, asking))) {
    addToast("The answer is not taking messages yet — this goes into it as soon as it can, or next when it ends.");
    return false;
  }
  const r = await sendNowRow(key, qid);
  return r !== "not_running";
}

/**
 * *Send now* on an aside's held message (item 1039; asides mirror the main
 * chat): an aside's answer takes nothing mid-way, so it is Stop + send —
 * the row goes to the head of the aside's queue, the answer is stopped
 * (what arrived stays) and its end sends the row next. The aside's own
 * composer registers how (its queue and drain are its own).
 */
const asideSenders = new Map<string, (qid: number) => Promise<void>>();
export function registerAsideSendNow(key: string, fn: (qid: number) => Promise<void>): () => void {
  asideSenders.set(key, fn);
  return () => {
    if (asideSenders.get(key) === fn) asideSenders.delete(key);
  };
}
/** Item 1055: whether an aside's box is drawn now (its composer registered); a minimized or folded card's is not. */
export function asideBoxOpen(key: string): boolean {
  return asideSenders.has(key);
}
export async function asideSendNow(key: string, qid: number): Promise<boolean> {
  const fn = asideSenders.get(key);
  if (!fn) {
    addToast("The aside's box is not open — open the aside to send it.");
    return false;
  }
  await fn(qid);
  return true;
}

/** Whether the main thread is writing its answer now (item 720): then
 *  nothing it waits on is aborted by Claude Code's own send now, and
 *  any agents running are background ones. */
function mainIsWriting(): boolean {
  return mainNow(app.live?.segments) === "writing";
}

/** The words a failed steer leaves in the toast, for a reason other than the turn's end. */
export const STEER_KEPT = "It stays queued and goes when the reply ends.";

/**
 * Item 1121: *Send now* on a ChatGPT (Codex) turn — the row joins the running reply (`turn/steer`), its
 * files with it. Taken: the row leaves the queue (the log records it and the events draw it). The turn
 * just ended (`no reply is running`): the row goes first in its queue and is sent at once as a normal
 * message (the Stop + send drain). Any other failure: the row stays queued, a toast says why. His words
 * never leave the queue until a call took them.
 */
export async function steerRow(key: string, qid: number): Promise<SendNowResult | "none"> {
  const q = readDraft(key).queue.find((r) => r.id === qid);
  if (!q) return "none";
  if (q.attachments.some((c) => c.pending)) {
    addToast("A file is still being read. Send now once its chip is ready.");
    return "none";
  }
  const wire = splitChips(q.attachments, "claude-code");
  try {
    // Item 1125: a Gemini turn takes it as a second prompt into the running turn (`steer_gemini`), same answers.
    if (isGemini(app.connection?.engine)) await api.steerGemini(q.text, wire.images, wire.documents, wire.files, `gemini-steer-${qid}`);
    else await api.steerCodex(q.text, wire.images, wire.documents, wire.files, `codex-steer-${qid}`);
  } catch (e) {
    const why = String(e).replace(/^Error:\s*/, "");
    if (/no reply is running/i.test(why)) {
      if (frontQueued(key, qid)) {
        stopSend.key = key;
        stopSend.qid = qid;
        stopSend.at = Date.now();
      }
      return "not_running";
    }
    addToast(`Not sent into the reply: ${why}. ${STEER_KEPT}`);
    return "none";
  }
  dropQueued(key, qid);
  return "sent";
}

/**
 * *Interrupt and send* on a pending row, whichever way it can go (item
 * 536's *Send now*, renamed by item 720): Claude Code's own send now
 * (`priority: "now"`) in the running process — measured to cut a long
 * answer, keep what was written, keep the process and leave background
 * agents running — and Stop + send only for a row the running turn
 * cannot take at all (the provider engine, a file chip, no inbox).
 */
export async function sendNowAny(key: string, qid: number): Promise<SendNowResult | "stopping" | "none"> {
  const plan = sendNowPlan(key, qid);
  if (plan === "none" || plan === "reply") return "none";
  // Item 1121: a ChatGPT turn takes his message mid-reply (`steer_codex`), never by a Stop.
  if (plan === "stop" && isOtherCli(app.connection?.engine)) return steerRow(key, qid);
  // Item 703: never a stop while this chat's agents run — they run in the
  // turn's process and end with it (2026-11-15, e1f2156b: Send now took
  // Stop + send and the process ended). Nor Claude Code's own send now,
  // which aborts the step the main agent is in: unmeasured with agents
  // running, so not risked. The row goes in plain (Claude reads it at its
  // next step — at once while only the agents run, 374) or is held for
  // the turn's end, and a toast says which.
  // Item 720 (measured on 2.1.325): while the main agent is *writing*,
  // Claude Code's own send now cuts the answer and a background agent
  // runs on — so then it goes, in the process, never by a stop.
  const agents = runningAgents(rowsOf(app.subagents, fg?.chat ?? app.activeSessionId));
  if (agents.length > 0) {
    if (!mainIsWriting() || plan === "stop") return sendBesideAgents(key, qid, plan, agents);
    if (plan === "hand") {
      const q = readDraft(key).queue.find((r) => r.id === qid);
      if (!q) return "delivered";
      await injectIntoTurn(key, q);
    }
    const row = readDraft(key).queue.find((r) => r.id === qid);
    if (!row || row.inject?.after !== undefined) return "delivered";
    if (row.inject?.reply) return "sent";
    if (!row.inject) return sendBesideAgents(key, qid, "none", agents);
    const r = await sendNowRow(key, qid, false);
    // Never the Stop fallback beside agents: it stays handed in.
    if (r === "not_running") addToast(besideAgentsToast(agents, "handed"));
    return r === "not_running" ? "sent" : r;
  }
  if (plan === "now") {
    const r = await sendNowRow(key, qid, false);
    return r === "not_running" ? stopAndSendRow(key, qid) : r;
  }
  if (plan === "hand") {
    const q = readDraft(key).queue.find((r) => r.id === qid);
    if (!q) return "delivered";
    await injectIntoTurn(key, q);
    const after = readDraft(key).queue.find((r) => r.id === qid);
    if (!after) return "delivered";
    if (after.inject?.reply) return "sent";
    if (after.inject) {
      const r = await sendNowRow(key, qid, false);
      return r === "not_running" ? stopAndSendRow(key, qid) : r;
    }
  }
  return stopAndSendRow(key, qid);
}
