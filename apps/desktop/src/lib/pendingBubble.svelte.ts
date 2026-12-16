/**
 * A message he sends while a turn runs, drawn as his own bubble (nightshift
 * item 465, 2026-10-28; his words: "it should just be like a normal message
 * … grayed out to show that it hasn't actually send yet with like buttons
 * for like send now versus like letting it send whenever … the claude model
 * naturally reads it").
 *
 * ~~One yellow monospace line, "Delivered after the reply — Claude is reading
 * it now: “…”" (`deliveredNotice`, backlog 366)~~ — now:
 * - **Pending** (still in the composer's queue while the turn runs): a
 *   greyed bubble at the transcript's foot with a small pending mark and
 *   what will happen; *Send now* and *Let it arrive* while the turn could
 *   still take it either way; *Edit* (back into the box) and *Cancel*
 *   (confirmed; the words go to the box's draft history) until it is taken.
 * - **Delivered** (the turn took it): an ordinary bubble at its place in the
 *   reply; at the turn's end the log has it as his message as before.
 *
 * *Send now* is the Claude Code CLI's own `priority: "now"` (backlog 339,
 * `sendNowRow`): it stops the step Claude is in — a long command, say — and
 * gives it the message at once; the turn and its reply so far go on. A full
 * Stop and resend was not chosen: it would end the reply mid-way. ~~The
 * provider engine has no way into a running turn (no inbox), so there a
 * message waits for the turn's end and offers no Send now.~~ Item 536
 * (2026-11-09, his "there's literally no option to send now, especially on
 * urgent things"): every pending row offers *Send now* while the turn runs
 * (`sendNowPlan` in state.svelte.ts). A row the turn cannot take — the
 * provider engine, a `/` command turn, a file chip, no inbox — is sent by
 * **Stop + send**: the turn stops (the reply so far stays) and the row goes
 * at once as the next message, exactly once, into its own chat. *Let it
 * arrive* no longer hides *Send now*.
 *
 * Item 720 (2026-11-16, his "the default should be slip … make the stop
 * and send option always there (but dimmed)"): the two are split.
 * **Send now** only ever slips the row in — handed to the turn, read at
 * Claude's next gap, nothing stopped; a row already handed in says
 * "waiting for a gap" and has no Send now left to press. **Interrupt and
 * send** is beside it on every pending row: what *Send now* did before
 * (`sendNowAny`) — Claude Code's own send now in the running process, and
 * Stop + send only for a row the turn cannot take at all. It is dimmed
 * while a gap is coming and lit when none is (`interruptLit.ts`).
 *
 * Item 1039 (2026-11-28, his "it should be like a send now button … and
 * doing so shouldn't have like a toast question"): the two are one again.
 * Every pending row has **Send now** (the send icon, always full strength),
 * **Edit** and **Cancel**; Send now is what *Interrupt and send* did, with
 * no confirm and no toast of its own. The state line says what the row
 * waits on (`pendingHead`: the open calls and the seconds, or "Claude is
 * writing"), so he can judge without a dimmed button.
 */
import { takeBackInjected } from "./api";
import { clearInjected, dropQueued, readDraft, recordDraft, restoreQueued, takeBackQueued, type QueuedMessage } from "./drafts.svelte";
import { requestComposerFocus } from "./rewindDraft.svelte";
import { addToast, app, handReason, injectIntoTurn, replyToPending, sendNowAny, sendNowPlan, type HandReason, type SendNowPlan } from "./state.svelte";
import { mainNow } from "./interruptLit";
import { forgoHandOff } from "./sendMotion"; // item 1286b
import { asideCompactHolds, compactHolds } from "./compactHold.svelte"; // item 1314b
import { ASIDE_DRAFT_PREFIX } from "./asides";
import { asideChatOf } from "./state/asides.svelte";
import { findAsideByUid } from "./state/resumes.svelte";

export type PendingState = "next-step" | "now" | "turn-end" | "waiting" | "replying";

/**
 * Where a queued row stands while the turn runs. `waiting` (item 522,
 * 2026-11-09): the turn is not running at all — a prompt waits on him —
 * so a row no process holds is `waiting`, with a Send now that sends it
 * in place of an answer, never "goes when this turn ends" (the turn
 * cannot end until he answers). `replying`: that send is on its way.
 */
export function pendingState(q: Pick<QueuedMessage, "inject">, waiting = false): PendingState {
  if (q.inject?.reply) return "replying";
  if (!q.inject) return waiting ? "waiting" : "turn-end";
  return q.inject.now ? "now" : "next-step";
}

/** The line beside the pending mark (Classic's state line, and the long
 *  form under Jarvis). Item 1039: a handed-in row says what it waits on. */
export function pendingLabel(s: PendingState, wait: MainWait | null = null): string {
  switch (s) {
    case "now":
      return "sending now — Claude was asked to stop the step it is in and read this";
    case "turn-end":
      return "not sent yet — goes when this turn ends, or Send now";
    case "waiting":
      return "not sent yet — Claude is waiting on your answer above; send this instead, or answer and it goes after";
    case "replying":
      return "sending — in place of an answer";
    default:
      return `not sent yet — ${waitPhrase(wait)}`;
  }
}

/**
 * Item 1039 (2026-11-28, his "it should be like a send now button … and
 * doing so shouldn't have like a toast question"): one **Send now** on
 * every pending row the running turn could take sooner — handed in
 * (`next-step`) or not yet (`turn-end`) — whenever the plan can do
 * something. It is item 720's *Interrupt and send* under the send icon:
 * Claude Code's own send now (`priority: "now"`), Stop + send only for a
 * row the turn cannot take, item 703's rule beside running agents. ~~720's
 * slip-only *Send now* and *Let it arrive*~~ are gone: a row is handed in
 * at send already, so neither did anything.
 */
export function offersSendNow(s: PendingState, plan: SendNowPlan): boolean {
  return (s === "next-step" || s === "turn-end") && (plan === "now" || plan === "hand" || plan === "stop");
}

/** What the main thread is doing while a handed-in row waits (item 1039). */
export interface MainWait {
  /** The main thread's open calls, by tool name, in order (no repeats). */
  calls: string[];
  /** The main agent is writing its answer, no call open. */
  writing: boolean;
  /** Whole seconds since he sent the row. */
  secs: number;
}

/** A tool's name as he reads it: an MCP tool without its server prefix
 *  (`mcp__playwright__browser_navigate` → `browser_navigate`). */
export function toolShort(name: string): string {
  const m = /^mcp__[^_]+(?:_[^_]+)*?__(.+)$/.exec(name);
  return m ? m[1]! : name;
}

/** The main thread's wait now, from the live reply's segments (the main
 *  thread's own; a subagent's calls are its call's children). */
export function mainWait(
  segments: readonly { kind: string; call?: { name: string; result: unknown } }[] | null | undefined,
  sinceMs: number,
): MainWait {
  const calls: string[] = [];
  for (const g of segments ?? []) {
    if (g.kind !== "tool" || !g.call || g.call.result !== null) continue;
    const n = toolShort(g.call.name);
    if (!calls.includes(n)) calls.push(n);
  }
  return { calls, writing: calls.length === 0 && mainNow(segments as never) === "writing", secs: Math.max(0, Math.floor(sinceMs / 1000)) };
}

/** "Bash + browser_navigate", or "Bash + 2 more" past two names. */
export function callNames(calls: readonly string[]): string {
  if (calls.length <= 2) return calls.join(" + ");
  return `${calls[0]} + ${calls.length - 1} more`;
}

/** What a handed-in row waits on, in a phrase. */
function waitPhrase(w: MainWait | null): string {
  if (w && w.calls.length > 0) return `goes when ${callNames(w.calls)} finish${w.calls.length === 1 ? "es" : ""} · ${w.secs} s`;
  if (w?.writing) return "goes when Claude finishes writing — Send now to cut in";
  return "goes at Claude's next step";
}

/** The state line's tip (item 1039; two short lines, numbers first): what
 *  it waits on, then what *Send now* does now. */
export function waitTip(s: PendingState, w: MainWait | null, plan: SendNowPlan, why: HandReason | null = null, agents = false): string {
  const secs = w ? `${w.secs} s · ` : "";
  const first =
    s === "turn-end"
      ? `Not handed in: ${handNote(why) ?? "it goes when this turn ends"}`
      : w && w.calls.length > 0
        ? `${secs}waiting on ${w.calls.length} running ${w.calls.length === 1 ? "call" : "calls"}`
        : w?.writing
          ? `${secs}Claude is writing; read when it ends`
          : `${secs}Claude reads it at its next step`;
  return `${first}\n${sendNowWhat(plan, w, agents)}`;
}

/** What *Send now* does now, in one short line (item 1039). */
export function sendNowWhat(plan: SendNowPlan, w: MainWait | null, agents = false): string {
  if (plan === "stop") return agents ? "Send now: held — agents are running" : "Send now: stops the turn, sends this next";
  if (plan !== "now" && plan !== "hand") return "Send now: nothing to do";
  if (agents && !w?.writing) return "Send now: agents run, so nothing is cut";
  if (w && w.calls.length > 0) return `Send now: cuts ${w.calls.length === 1 ? "it" : "them"}, read at once`;
  if (w?.writing) return "Send now: cuts the answer, read at once";
  return "Send now: read at once";
}

/** Why a row is not handed in, in his words (item 536). */
export function handNote(r: HandReason | null): string | null {
  switch (r) {
    case "provider":
      return "this engine cannot take a message while it replies";
    case "files":
      return "a file it carries can only go with a new message";
    case "no-inbox":
      return "the running step is not taking messages yet";
    case "error":
      return "handing it to the turn failed";
    default:
      return null;
  }
}

/** When each pending row was first drawn (item 1039: the state line's
 *  seconds), this launch; a bubble drawn again (a chat switch) keeps it. */
const sentAt = new Map<number, number>();
export function sentAtOf(qid: number | null, now = Date.now()): number {
  if (qid === null) return now;
  const at = sentAt.get(qid);
  if (at !== undefined) return at;
  sentAt.set(qid, now);
  return now;
}

/** The plan and the reason for the bubble (item 536). */
export function bubblePlan(key: string, qid: number): { plan: SendNowPlan; why: HandReason | null } {
  return { plan: sendNowPlan(key, qid), why: handReason(key, qid) };
}

/** The rows drawn as pending bubbles: the open chat's queue while its turn runs. */
export function pendingRows(queue: readonly QueuedMessage[], busy: boolean): QueuedMessage[] {
  return busy ? queue.filter((q) => q.inject?.after === undefined) : [];
}

/** Ask the running turn to give the row back, if it was handed in; false
 *  when the turn already took it (it is sent). As the composer's own. */
async function unsend(key: string, qid: number): Promise<boolean> {
  const inj = readDraft(key).queue.find((r) => r.id === qid)?.inject;
  if (!inj) return true;
  if (inj.after !== undefined) {
    addToast(`already reached the turn ${inj.after}`);
    return false;
  }
  let r: "cancelled" | "delivered" = "cancelled";
  try {
    r = await takeBackInjected(inj.turn, inj.id);
  } catch {
    r = "delivered";
  }
  if (r === "delivered") {
    addToast("already reached the turn");
    return false;
  }
  clearInjected(key, qid);
  return true;
}

/** *Send now* (item 1039; item 536's, 720's *Interrupt and send*): Claude
 *  Code's own send now, else Stop + send, beside agents 703's rule. No
 *  confirm and no toast of its own (blocker 2381): only facts after the
 *  fact — already reached, taken back, the beside-agents note. */
export async function sendNow(key: string, qid: number): Promise<void> {
  await sendNowAny(key, qid);
}

/** Whether the bubble offers *Send now* as a reply to the prompt that waits (item 522). */
export function offersReply(s: PendingState): boolean {
  return s === "waiting";
}

/** *Send now* while a prompt waits on him (item 522): the row goes in
 *  place of an answer. Says so if it could not; the row is never dropped. */
export async function sendAsReply(key: string, qid: number): Promise<void> {
  const q = readDraft(key).queue.find((r) => r.id === qid);
  if (!q) return;
  const r = await replyToPending(key, q);
  if (r === "none") addToast("Nothing is waiting on you now — the message goes at the turn's next step or its end.");
}

/** *Edit*: the row back into the message box, in front of anything typed there. */
export async function editPending(key: string, qid: number): Promise<boolean> {
  if (!(await unsend(key, qid))) return false;
  // Item 1286b: taken back, not delivered — its flight, if mid-way, is not handed on to a delivered bubble.
  const row = readDraft(key).queue.find((r) => r.id === qid);
  if (row) forgoHandOff(row.text);
  if (!takeBackQueued(key, qid)) return false;
  groundFlight(qid);
  requestComposerFocus(key);
  return true;
}

/** Item 1314b: whether a send from box `key` waits for a compaction now — the composer's rule (`compactHeldNow`):
 *  a chat's box on its chat, an aside's on its own session's (pinned) or its chat's. An aside not found: false. */
export function compactionStillHolds(key: string): boolean {
  if (!key.startsWith(ASIDE_DRAFT_PREFIX)) return compactHolds(key);
  const a = findAsideByUid(key.slice(ASIDE_DRAFT_PREFIX.length));
  return a ? asideCompactHolds(asideChatOf(a), a) : false;
}

/** *Cancel*: the row leaves the queue unsent; its words go to the box's
 *  draft history first, so nothing is lost. ~~After its confirm~~ — item
 *  925 (his words 2026-11-23: "it shoudln't do that, it should jus delete
 *  it"): at once, no "Cancel message / Keep it" ask; the toast's *Undo*
 *  puts it back where it stood (`restoreQueued`), files and all, and back
 *  into the running turn when one runs. */
export async function cancelPending(key: string, qid: number): Promise<boolean> {
  const all = readDraft(key).queue;
  const at = all.findIndex((r) => r.id === qid);
  const q = all[at];
  if (!q) return false;
  if (!(await unsend(key, qid))) return false;
  // Item 1314: its staged answers (and a compaction's hold) come back with it too.
  const kept: QueuedMessage = { id: q.id, text: q.text, attachments: q.attachments.slice(), ...(q.staged?.length ? { staged: q.staged.slice() } : {}), ...(q.compactWait ? { compactWait: true as const } : {}) };
  recordDraft(key, q.text, new Date().toISOString(), 1);
  forgoHandOff(q.text); // item 1286b: cancelled, not delivered — its flight is not handed on
  dropQueued(key, qid);
  groundFlight(qid);
  addToast("Cancelled — not sent. Its words are in the message box's history too.", {
    label: "Undo",
    run: () => {
      // Item 1314b: the compaction's hold comes back only while that compaction still runs — after it ended, a
      // stale hold would make the release step send the queue's head at once, past a Stop's hold.
      if (kept.compactWait && !compactionStillHolds(key)) delete kept.compactWait;
      restoreQueued(key, kept, at);
      // A turn still running takes it at its next step again (backlog 328);
      // `injectIntoTurn` checks the turn is this chat's and says why not.
      if (app.busy && !app.parked) void injectIntoTurn(key, kept);
    },
  });
  return true;
}

// ---- Items 548, 549, 547 (2026-11-10): every waiting message as a message ----

/**
 * Item 548: under Filament IV every message of the open chat that waits in
 * its queue is drawn in the transcript as his greyed bubble — while a turn
 * runs (465's rows) and also while none does (held after a Stop or after
 * the wrap-up's turn, the wrap-up Nightloom queued while he was away, no
 * connection yet), so no waiting message is a one-line row with a hover
 * tip of its whole text any more. Classic (item 542) keeps 465's rule: only
 * while a turn runs; the rest stay rows in the tray above the box.
 * `busyHere`: a turn runs in this chat (`app.busy && !app.parked`).
 * Rows a turn already took (`inject.after`) are never drawn.
 */
export function bubbledRows(queue: readonly QueuedMessage[], busyHere: boolean, filament: boolean, busyElsewhere = false): QueuedMessage[] {
  if (busyHere) return pendingRows(queue, true);
  if (!filament || busyElsewhere) return [];
  return queue.filter((q) => q.inject?.after === undefined);
}

/** Why a row waits with no turn running (item 548): `queueHold`'s answer, or plain waiting. */
export type HeldWhy = "stopped" | "wrapped" | "idle";

/** The short state line over a waiting bubble under Filament IV (item 548),
 *  "queued · goes when this turn ends". Item 1039: a handed-in row names
 *  what it waits on — the open calls and the seconds since he sent it, or
 *  that Claude is writing ({@link mainWait}). */
export function pendingHead(s: PendingState | null, held: HeldWhy | null = null, wait: MainWait | null = null, nowSecs: number | null = null): string {
  if (held === "stopped") return "queued · held — you stopped the turn";
  if (held === "wrapped") return "queued · held — HANDOFF.md is written";
  if (held === "idle") return "queued · waiting to send";
  switch (s) {
    case "now":
      // Item 1281: what Send now waits on, with its seconds — the step being cut, else Claude's next read.
      return nowHead(wait, nowSecs);
    case "turn-end":
      return "queued · goes when this turn ends";
    case "waiting":
      return "queued · Claude waits on your answer above";
    case "replying":
      return "sending · in place of an answer";
    default:
      return waitPhrase(wait);
  }
}

/** The tip of a held bubble's state line (item 548): why it is not going by itself. */
export function heldTip(held: HeldWhy): string {
  if (held === "stopped") return "Not sent: the turn was stopped, so the queue waits for you. Send now sends it as the next message.";
  if (held === "wrapped") return "Not sent: HANDOFF.md is written — continue from the prompt in the reply, or Send now to send it here.";
  return "Not sent yet: it goes as the next message once the chat can send.";
}

/** Which waiting messages he opened past their fold (item 548), this launch. */
export const foldOpen = $state<Record<string, true>>({});

/**
 * *Send now* on a held row (item 548): the composer's own *Send next*, for
 * that row — it goes to the head of the queue and is sent as the next
 * message, through the same `drain` (one path: the wrap-up still starts
 * the hand-off, a failure gives the words back). The chat's composer
 * registers it; nothing registered → nothing sent, said so.
 */
let sendHeldFn: ((qid: number) => Promise<void>) | null = null;
export function registerSendHeld(fn: (qid: number) => Promise<void>): () => void {
  sendHeldFn = fn;
  return () => {
    if (sendHeldFn === fn) sendHeldFn = null;
  };
}
export async function sendHeld(qid: number): Promise<boolean> {
  if (!sendHeldFn) {
    addToast("The message box is not open here — open the chat to send it.");
    return false;
  }
  await sendHeldFn(qid);
  return true;
}

/**
 * Item 547: *Send now* moves the message visibly from its waiting bubble
 * into the running turn. The click marks the row (`flying`); while it is
 * marked, its bubble keeps where it is drawn (`trackFlight`, each frame).
 * When the bubble leaves (the turn took it), the place it was last seen is
 * handed on as a send-motion launch (`sendMotion.ts`, backlog 194's ghost
 * and thread): the delivered bubble inside the reply takes it
 * (`takeMidLanding`), or — when Send now stopped the turn instead — the new
 * turn's bubble does, on the "chat" channel as any send. Edit or Cancel
 * unmarks it. Reduced motion: no flight (`arrive`/`landMid` check).
 */
export const flying = $state<Record<number, true>>({});
interface Seen {
  text: string;
  x: number;
  y: number;
  w: number;
  h: number;
  at: number;
}
const lastSeen = new Map<number, Seen>();
let midLanding: Seen | null = null;
const LANDING_TTL_MS = 1500;
const tnow = () => (typeof performance !== "undefined" ? performance.now() : Date.now());

/** Where the flying row's bubble is now (called each frame while it is drawn). */
export function trackFlight(qid: number, text: string, el: Element): void {
  const r = el.getBoundingClientRect();
  if (r.width === 0 && r.height === 0) return;
  // A send-motion launch names where the words start (inside the padding),
  // as the box's does; the ghost, padded alike, then starts on the bubble.
  const cs = typeof getComputedStyle === "function" ? getComputedStyle(el) : null;
  const pl = cs ? parseFloat(cs.paddingLeft) || 0 : 0;
  const pt = cs ? parseFloat(cs.paddingTop) || 0 : 0;
  lastSeen.set(qid, { text, x: r.left + pl, y: r.top + pt, w: Math.max(0, r.width - 2 * pl), h: r.height, at: tnow() });
}

/** The flying row's bubble left the page: hand its last place on (item 547). */
export function flightLeft(
  qid: number,
  stillQueued: boolean,
  launchChat: (l: { channel: string; at: number; x: number; y: number; w: number; h: number }) => void,
): void {
  const s = lastSeen.get(qid);
  lastSeen.delete(qid);
  if (!flying[qid]) return;
  // Still waiting (he switched chats, the layout changed): no flight; the
  // mark goes, so a later redraw does not fly from a stale place.
  delete flying[qid];
  if (!s || stillQueued) return;
  const at = tnow();
  midLanding = { ...s, at };
  launchChat({ channel: "chat", at, x: s.x, y: s.y, w: s.w, h: s.h });
}

/** Unmark a row (Edit, Cancel). */
export function groundFlight(qid: number): void {
  delete flying[qid];
  lastSeen.delete(qid);
}

const norm = (t: string) => t.replace(/\s+/g, " ").trim().slice(0, 400);

/** The delivered bubble `text` takes the landing if it is that message's and fresh. */
export function takeMidLanding(text: string, at: number = tnow()): Seen | null {
  const m = midLanding;
  if (!m) return null;
  if (at - m.at > LANDING_TTL_MS) {
    midLanding = null;
    return null;
  }
  if (norm(m.text) !== norm(text)) return null;
  midLanding = null;
  return m;
}

/** For tests: whether a landing waits. */
export function hasMidLanding(): boolean {
  return midLanding !== null;
}

/**
 * Item 1281 (his "it just waits for ten more seconds"): a row Send now hurried says what it waits on — the call
 * Claude is cutting, else that Claude reads it next — and the seconds since Send now went out. Pure.
 */
export function nowHead(wait: MainWait | null, nowSecs: number | null): string {
  const secs = nowSecs !== null && nowSecs >= 1 ? ` · ${nowSecs} s` : "";
  if (wait && wait.calls.length > 0) return `sending now · cutting ${callNames(wait.calls)}${secs}`;
  return `sending now · Claude reads it next${secs}`;
}
