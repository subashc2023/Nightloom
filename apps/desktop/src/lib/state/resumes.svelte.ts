// Moved out of state.svelte.ts by item 641 (pure move; state.svelte.ts re-exports every name it exported).
import * as api from "../api";
import { clearAwaySent, extractStartPrompt, handoff, markUnattended, noteSystemIdle, setHandedOffReader } from "../handoff.svelte";
import { handoffChildren } from "../chatList";
import { chatName, notifyTurnEnd } from "../notify";
import { limitPauseFrom, resumeDelayMs, resumeMessage, type LimitPause } from "../limit";
import { askedResume, asideResumeKey, dueResumes, extractContinue, keepAskedTime, limitResumeTime, nextResumeAt, readResumes, RESUMES_KEY, writeResumes, type ChatResume } from "../chatResume";
import { liveHost } from "../browse";
import type { AgentTurnResult, AsideResult, SessionEvent, Usage } from "../types";
import { chatHome, asideAsking, asideChatOf, asideHost, asideStash, followUpAside, type Aside, type AsideHost } from "./asides.svelte";
import { ASIDE_CONTINUE_COMPACTING, asideCompactHolds } from "../compactHold.svelte";
import { ensureAsideUid } from "../asides";
import { releaseSpec } from "../scheduled.svelte";
import { offReason } from "../engineCaps";
import { chatHomeOf } from "../chatHomeOf";
import { type Segment, app, sendUntyped, backgroundName, chatRuns, sendInChat, addToast, turnWasStopped } from "../state.svelte";

/**
 * Resume a turn the usage limit paused (nightshift backlog 164): sends the
 * continue that names the subagents that died. Before the window has
 * reset it is scheduled for the reset plus a margin — never into a window
 * that is still exhausted — and `app.limitResumeAt` says so on the card;
 * a second click while it waits cancels.
 *
 * The time is kept by the backend's clock (backlog 535, `wake.rs`: the
 * `limit` wake), not only by a timer in the page — a hidden window's
 * timer stopped, and his resume went an hour late. And it goes into the
 * chat that was paused, whatever is on screen by then: there when that
 * chat is open, off screen in its own chat and project otherwise
 * (`sendInChat`; its agent spec is kept at the click). ~~else it is
 * dropped with a toast, since a turn cannot start in a chat that is not
 * open~~ — only a chat that is running another turn by then is left, with
 * a toast.
 */
/** Every chat waiting to be continued by Nightloom, by chat id (backlog
 *  543, `chatResume.ts`): a turn the limit paused, each with its own time
 *  — ~~one slot, one timer~~ — kept across a relaunch. `app.limitPause`
 *  and `app.limitResumeAt` are the open chat's entry, as the card and the
 *  phone read them (`showResume`). */
export const resumes: Record<string, ChatResume> = $state(loadResumes());
function loadResumes(): Record<string, ChatResume> {
  try {
    return readResumes(localStorage.getItem(RESUMES_KEY));
  } catch {
    return {};
  }
}
function saveResumes(): void {
  try {
    localStorage.setItem(RESUMES_KEY, writeResumes(resumes));
  } catch {
    // Storage refused: the entries hold for this launch only.
  }
}
/** The suite's reset: no entry, no timer. */
export function clearResumes(): void {
  for (const k of Object.keys(resumes)) delete resumes[k];
  resumeWent.clear();
  resuming.clear();
  if (limitTimer !== null) clearTimeout(limitTimer);
  limitTimer = null;
  // 912's state too.
  clearAwaySent();
}
let limitTimer: ReturnType<typeof setTimeout> | null = null;
/** When each chat's last entry was sent (`limitResumeTime`'s loop guard). */
const resumeWent = new Map<string, number>();
/** The entries being checked with the backend right now: sent once. */
const resuming = new Set<string>();
/** The pending chat's key: a pause with no chat id yet. */
const NO_CHAT = "";

/** Item 1363: the log's word for what a new ask did to a waiting one. */
function askedHow(prev: ChatResume | undefined, now: ChatResume): string {
  if (!prev || prev.why !== "asked" || prev.at === null) return "";
  return prev.at === now.at ? " kept" : ` moved from ${new Date(prev.at).toISOString()}`;
}

function resumeLog(text: string): void {
  void api.scheduleLog(`resume ${text}`).catch(() => {});
}

/** The open chat's entry on `app`, for the transcript's card. */
export function showResume(): void {
  const r = resumes[app.activeSessionId ?? NO_CHAT];
  app.limitPause = r?.pause ?? null;
  app.limitResumeAt = r?.pause ? r.at : null;
}

/** After any change to the entries: the backend's clock is told the
 *  earliest time (the `limit` wake — it asks again every 15 s while that
 *  time is past and the entry still waits), the page's own timer follows,
 *  the card is redrawn and the store is written. */
export function armResumes(): void {
  if (limitTimer !== null) clearTimeout(limitTimer);
  limitTimer = null;
  const at = nextResumeAt(resumes);
  void api.armWake("limit", at).catch(() => {});
  if (at !== null) {
    // A time already past is an entry waiting on something (no engine, its
    // project closed): looked at again, not spun on.
    const wait = at - Date.now();
    limitTimer = setTimeout(
      () => {
        // The page's own clock ran it (item 535m's log line).
        void api.scheduleLog("limit timer").catch(() => {});
        void runResumes();
      },
      Math.min(wait > 0 ? wait : 15_000, 0x7fffffff),
    );
  }
  showResume();
  saveResumes();
}

/** The words of a reply still held as live segments (a turn that ended
 *  off screen or parked: its log is not re-read here). */
export function liveText(segs: readonly Segment[]): string {
  return segs.map((g) => (g.kind === "text" ? g.text : "")).filter((t) => t).join("\n");
}

/** Where chat `id` lives, as far as this launch knows. */
export function homeFor(id: string | null): { id: string | null; name: string | null } {
  // Item 874: an off-screen turn's record names its project first.
  return chatHomeOf(id, {
    active: app.activeSessionId,
    open: { id: app.project?.id ?? null, name: app.project?.name ?? null },
    record: id ? app.background[id] : null,
    known: id ? chatHome.get(id) : null,
  });
}

/**
 * A turn in `chat` ended with `res` (backlog 543): on the usage limit, the
 * chat gets its entry — with its time set, so it goes by itself at the
 * reset (nightshift blocker 1738) and, the resumed turn making the next
 * entry the same way, at every reset after until the turn ends some other
 * way. Any other end clears a pause the chat had (164: "kept until a turn
 * runs in that chat again"). On screen or off, in any project.
 */
export function noteTurnLimit(
  chat: string | null,
  res: AgentTurnResult,
  home: { id: string | null; name: string | null },
  reply: string | null = null,
): void {
  const key = chat ?? NO_CHAT;
  const p = limitPauseFrom(res, chat);
  if (!p) {
    // 543b: the reply asked to be continued later (`<continue-later>`) —
    // the chat stopped short of the limit with work left, or wants a time.
    // Its entry goes by the same clock; a newer ask replaces an older one.
    // ~~544: a reply that holds the next chat's prompt is a hand-off — the
    // work goes on in the linked chat, by itself when he is away.~~ Item 1224
    // (2026-12-07, his words: "why are chats still auto handoffing … in order
    // to actually test compaction"): a next chat's prompt in a reply shows the
    // card only; the next chat starts on his click alone.
    const prompt = chat && !res.is_error && reply ? extractStartPrompt(reply) : null;
    const ask = chat && !res.is_error && reply && !prompt ? extractContinue(reply) : null;
    if (chat && ask) {
      // Item 1363: a reply repeating the waiting ask keeps its time (never back to "+50m" from now); another time
      // moves it, and its card says so.
      const now = Date.now();
      const prev = resumes[key];
      resumes[key] = keepAskedTime(prev, askedResume(chat, home, ask, app.planUsage, now), now);
      resumeLog(`asked ${key.slice(0, 8)} at=${new Date(resumes[key].at as number).toISOString()} (${ask.at})${askedHow(prev, resumes[key])}`);
      if (app.connection?.engine === "claude-code") void api.reserveChatAgent(chat, true).catch(() => {});
      armResumes();
      return;
    }
    // ~~`resumes[key]?.why === "limit"`~~ (543m review): an ask is ended by
    // a turn that ran in the chat too — a message he sent there before its
    // time continued it, and the ask's stale "you asked to be continued"
    // must not follow hours later. The resumed turn's own entry was taken
    // at its send (`goResume`), so this never drops the entry it made.
    if (resumes[key]) {
      delete resumes[key];
      armResumes();
      // The chat sent: the spec kept for its entry goes (full review
      // 2026-12-16 — a kept spec reads as "queued" and stops its
      // auto-compaction for good).
      releaseChatSpec(key);
    }
    return;
  }
  const at = chat ? limitResumeTime(p, Date.now(), resumeWent.get(key) ?? null) : null;
  resumes[key] = { chat: key, project: home, at, why: "limit", text: resumeMessage(p), pause: p };
  resumeLog(`paused ${key.slice(0, 8)} project=${home.id ?? "unfiled"} at=${at === null ? "his click" : new Date(at).toISOString()}`);
  // Its agent spec is kept for the time, so it runs in its own project
  // whatever is open then (535).
  if (chat && at !== null && app.connection?.engine === "claude-code") void api.reserveChatAgent(chat, true).catch(() => {});
  // No time (his click): an older entry's kept spec goes.
  else if (at === null) releaseChatSpec(key);
  armResumes();
}

/** Full review 2026-12-16: a chat entry that went (sent, cancelled, replaced by one with no time, dropped) lets its
 *  kept agent spec go — the Rust side reads a kept spec as "queued" (`auto_compact::queued_for`), so a chat that once
 *  had a limit resume never auto-compacted again. Kept while something else wants it (`releaseSpec` asks `wantSpec`:
 *  a scheduled message, another waiting entry). The fire itself releases in `sendInChat`. */
function releaseChatSpec(key: string): void {
  if (key !== NO_CHAT) releaseSpec(key);
}

/** The Mac's idle time, read now for the hand-off's away rule (544). */
export async function readIdle(): Promise<void> {
  try {
    noteSystemIdle(await api.idleSeconds());
  } catch {
    noteSystemIdle(null);
  }
}

/**
 * ~~An unattended chat hands off by itself (backlog 544): a reply holding the
 * next chat's prompt started the linked chat and sent the prompt with no click
 * while he was away (`handOffUnattended`), on every engine (1121, 1181:
 * `noteCodexHandOff`); 912's chain held the Mac awake through it.~~ Removed
 * 2026-12-07, item 1224: on 12-07 at 9:31 PM an ordinary reply in his "Exam 4"
 * chat (192k, 108k under its line) held a next-chat prompt, he had not typed
 * for a minute with the window not in front, and Nightloom started "Exam 5" by
 * itself. Compaction is the default (blocker 2417), so no chat hands off
 * without his click — Hand off now, the card's Continue, or the phone's.
 */

// Item 1113 (c): the hand-off state reads "handed off" from the chat list —
// a chat a next chat continues (`forked_from` with reason "handoff").
setHandedOffReader((chat) => handoffChildren(app.sessions ?? []).has(chat));

/**
 * ~~Item 912: while a hand-off card waited, a check every minute sent the
 * wrap-up into the chat once he had left the Mac, and 544's chain started the
 * next chat~~ (1105, 1106 and 1113 narrowed it; item 1224 removed it,
 * 2026-12-07). A chat he left past its mark is compacted before its cache
 * goes cold by the auto-compact clock (1063, his answer in 1110: "compact
 * instead of hand off"), or, with compaction off for it, waits for him. This
 * stays the backend's `handoff-away` wake listener: a wake an older launch
 * armed is cleared, and nothing is sent.
 */
export async function checkAwayHandoffs(): Promise<void> {
  armAwayCheck();
}

let awayCleared = false;
/** Clear the backend's `handoff-away` wake once (an older launch may have
 *  armed it); nothing arms it any more (1224). */
export function armAwayCheck(): void {
  if (awayCleared) return;
  awayCleared = true;
  void api.armWake("handoff-away", null).catch(() => {});
}

/** The backend's `limit` wake fired (`scheduleRuntime.ts` listens), or the
 *  Mac woke: every entry whose time has come goes. */
export function limitWakeDue(): void {
  // Item 535m's diagnosis line, read against the per-chat entries (543).
  void api.scheduleLog(`limit wake-due armed=${nextResumeAt(resumes) !== null}`).catch(() => {});
  void runResumes();
}

async function runResumes(): Promise<void> {
  for (const r of dueResumes(resumes, Date.now())) await goResume(r.chat, false);
  armResumes();
}

/**
 * Send chat `key`'s entry now, into that chat, whatever is on screen:
 * there when it is the open chat, off screen in its own chat and project
 * otherwise (`sendInChat`). An entry that cannot go yet — its chat runs a
 * turn, no engine, its project closed after a relaunch — is kept with the
 * reason and asked again by the clock; `clicked` says the reason in a
 * toast too (his Resume). Its chat's log gone: the entry is dropped.
 */
async function goResume(key: string, clicked: boolean): Promise<void> {
  const r = resumes[key];
  if (!r || resuming.has(key)) return;
  // The resume's own moment, whichever clock ran it (item 535m).
  void api.scheduleLog(`limit go connected=${!!app.connection}`).catch(() => {});
  // Item 1287: an aside's entry goes into that aside thread, by its own send.
  if (r.aside) return goAsideResume(key, r, clicked);
  const id = key === NO_CHAT ? null : key;
  const { text, at } = r;
  const project = { id: r.project.id, name: r.project.name };
  const wait = (why: string, toast: string) => {
    if (resumes[key] && resumes[key].note !== why) {
      resumes[key].note = why;
      resumeLog(`kept ${key.slice(0, 8)} ${why}`);
      saveResumes();
    }
    if (clicked) addToast(toast);
  };
  if (id && chatRuns(id)) {
    return wait("its chat is running a turn", "The paused chat is running another turn — press Continue again when it ends.");
  }
  if (!app.connection) return wait("no engine is connected", "No engine is connected — connect one and press Continue again.");
  const sent = () => {
    delete resumes[key];
    // It runs without him from here (544): its hand-off, when it comes,
    // sends itself while he is away.
    markUnattended(id);
    resumeWent.set(key, Date.now());
    resumeLog(`sent ${key.slice(0, 8)} project=${project.id ?? "unfiled"}`);
    armResumes();
  };
  const refused = (why: string) => {
    if (!resumes[key]) resumes[key] = { ...r, project, note: why };
    resumeLog(`refused ${key.slice(0, 8)} ${why}`);
    armResumes();
    if (clicked) addToast(`The paused chat could not be resumed (${why}) — open it and press Continue.`);
  };
  if (app.activeSessionId === id && (id === null || (app.project?.id ?? null) === project.id)) {
    if (app.busy) return wait("its chat is busy", "The paused chat is not open or is busy — open it and press Continue again.");
    sent();
    if (id === null) void sendUntyped(text);
    else sendInChat(id, project, text, [], refused);
    return;
  }
  if (!id || app.connection.engine !== "claude-code") {
    return wait(
      "open this chat: the API-key engine sends only in the chat on screen",
      "The paused chat is not open or is busy — open it and press Continue again.",
    );
  }
  // Not the chat on screen: in its own chat, off screen.
  resuming.add(key);
  try {
    await api.canSendInChat(id, project.id);
  } catch (e) {
    const why = String(e);
    if (/log could not be read/.test(why)) {
      // Deleted or moved since: nothing to continue.
      delete resumes[key];
      resumeLog(`dropped ${key.slice(0, 8)} ${why}`);
      armResumes();
      releaseChatSpec(key);
    } else wait(why, `The paused chat could not be resumed (${why}) — open it and press Continue.`);
    if (clicked && !resumes[key]) addToast(`The paused chat could not be resumed (${why}).`);
    return;
  } finally {
    resuming.delete(key);
  }
  const now = resumes[key];
  if (!now || now.at !== at || now.text !== text || chatRuns(id)) return;
  sent();
  sendInChat(id, project, text, [], refused);
}

// ---- Item 1287: asides honour the same turn-end tags ----
//
// His PoC 7 labeling aside (2026-12-15, 12:20 AM) ended two replies with `<continue-later at="+80m">…`: drawn as bare
// text and never scheduled, because only a main chat's turn end called `noteTurnLimit`. An aside's turn end now makes
// the same entry — keyed by the thread's stable uid (`asideResumeKey`; its CLI session changes as it re-forks, and a
// ChatGPT aside has none), with its chat and project — and the same clock sends it, into that thread, on screen or
// not, pinned or not, through the aside's own send (`followUpAside`, which asks of its own chat since item 1274).
// A hand-off block does not swallow the ask here as it does in a chat: an aside never hands off (item 1277), so its
// `<handoff>` is plain text, not a next chat's prompt.

/** Item 1287 (review): an aside entry that sent, went or lost its time lets its chat's kept agent spec go — unless
 *  something else still wants it (another waiting entry of that chat, an aside's or its own, or a scheduled
 *  message: `releaseSpec` asks `wantSpec`). Called after the entry left `resumes` or its time was cleared. */
function releaseAsideSpec(r: ChatResume | undefined | null): void {
  const chat = r?.aside?.chat;
  if (chat) releaseSpec(chat);
}

/** The aside thread with stable id `uid`, in the open chat's cards or any stashed chat's (loaded at launch). */
export function findAsideByUid(uid: string): Aside | null {
  const a = app.asides.find((x) => x.uid === uid);
  if (a) return a;
  for (const list of asideStash.values()) {
    const b = list.find((x) => x.uid === uid);
    if (b) return b;
  }
  return null;
}

/** The chat aside `a` belongs to, by its stable uid (the object handed in may be the store's proxy or not, so identity
 *  is not trusted — `asideChatOf`'s `includes` is), else by identity. */
function chatOfAside(a: Aside): string | null {
  if (a.uid) {
    if (app.asides.some((x) => x.uid === a.uid)) return app.activeSessionId;
    for (const [chat, list] of asideStash) if (list.some((x) => x.uid === a.uid)) return chat;
  }
  return asideChatOf(a);
}

/** The thread's waiting entry, if any (its card reads it). */
export function asideResumeOf(a: Pick<Aside, "uid"> | null): ChatResume | null {
  return a?.uid ? (resumes[asideResumeKey(a.uid)] ?? null) : null;
}

/**
 * An aside exchange ended (`runAsideInner`): on the usage limit the thread gets its entry, timed for the reset as a
 * chat's is; a `<continue-later>` in its answer gets an `asked` entry; any other end — an answer, an error, his stop,
 * a dismissal — ends a waiting entry (a message he sent into the aside before its time continued it, as in a chat).
 * `ended`: null when the exchange was stopped, dismissed or threw (no result to read).
 */
export function noteAsideTurnEnd(
  thread: Aside,
  host: AsideHost | null,
  ended: Pick<AsideResult, "is_error" | "answer" | "limit"> | null,
): void {
  const uid = ensureAsideUid(thread).uid as string;
  const key = asideResumeKey(uid);
  const chat = host ? host.chat : app.activeSessionId;
  const known = homeFor(chat);
  const home = host && host.project !== undefined && host.project !== known.id ? { id: host.project, name: null } : known;
  const engine = host ? host.engine : app.connection?.engine;
  const keepAgent = () => {
    if (chat && engine === "claude-code") void api.reserveChatAgent(chat, true).catch(() => {});
  };
  const p = ended?.limit ? limitPauseFrom({ limit: ended.limit }, key) : null;
  if (p) {
    const at = limitResumeTime(p, Date.now(), resumeWent.get(key) ?? null);
    resumes[key] = { chat: key, project: home, at, why: "limit", text: resumeMessage(p), pause: p, aside: { chat, uid } };
    resumeLog(`paused ${key.slice(0, 14)} chat=${chat?.slice(0, 8) ?? "new"} project=${home.id ?? "unfiled"} at=${at === null ? "his click" : new Date(at).toISOString()}`);
    if (at !== null) keepAgent();
    armResumes();
    return;
  }
  const ask = ended && !ended.is_error && ended.answer ? extractContinue(ended.answer) : null;
  if (ask) {
    const now = Date.now();
    const prev = resumes[key];
    // Item 1363: as a chat's — a repeated ask keeps the thread's time.
    const r = keepAskedTime(prev, askedResume(key, home, ask, app.planUsage, now), now);
    if (r.pause) r.pause.text = ask.text ? `This aside asked Nightloom to continue it then: ${ask.text}` : "This aside asked Nightloom to continue it then.";
    resumes[key] = { ...r, aside: { chat, uid } };
    resumeLog(`asked ${key.slice(0, 14)} chat=${chat?.slice(0, 8) ?? "new"} at=${new Date(resumes[key].at as number).toISOString()} (${ask.at})${askedHow(prev, resumes[key])}`);
    keepAgent();
    armResumes();
    return;
  }
  const gone = resumes[key];
  if (gone) {
    delete resumes[key];
    armResumes();
    releaseAsideSpec(gone);
  }
}

/** The thread's card button (Continue / Cancel), as a chat's Resume: while its time waits, Cancel (only another
 *  press sends it then); pressed with no time, it sets the time again — or goes now when that time has come. */
export function asideResumeClick(a: Pick<Aside, "uid"> | null): void {
  const r = asideResumeOf(a);
  if (!r) return;
  const key = r.chat;
  if (r.at !== null) {
    r.at = null;
    delete r.note;
    armResumes();
    releaseAsideSpec(r);
    return;
  }
  const delay = r.pause ? resumeDelayMs(r.pause) : 0;
  if (delay === 0) {
    void goResume(key, true);
    return;
  }
  r.at = Date.now() + delay;
  armResumes();
  // Its time is set again: its chat's spec is kept for it, as at the ask.
  if (r.aside?.chat && asideHost(findAsideByUid(r.aside.uid)).engine === "claude-code") void api.reserveChatAgent(r.aside.chat, true).catch(() => {});
}

/** Drop the thread's entry (his Ask again on its limit card takes over). */
export function dropAsideResume(a: Pick<Aside, "uid"> | null): void {
  const r = asideResumeOf(a);
  if (!r) return;
  delete resumes[r.chat];
  resumeLog(`dropped ${r.chat.slice(0, 14)} his click`);
  armResumes();
  releaseAsideSpec(r);
}

/**
 * Item 1290 (his words, 2026-12-15: "i clicked ask again and this shit deleted my entire history … and resent a message
 * i sent last night"): the button on an aside's limit card. ~~Ask again = the exchange asked again in place (a
 * rewind, the session let go, the thread re-forked from the chat with his last typed question)~~ — it sends the pause's
 * continue message as the thread's next message, into its own session at its newest point, as the chat's limit card
 * and the thread's own entry (1287) do. Nothing is rewound or re-sent. False when nothing was sent.
 */
export async function continueAsideAfterLimit(a: Aside, p: LimitPause): Promise<boolean> {
  // The full review's should-fix 1 (the 1299 rule): a compaction being written for this thread is never aborted by its
  // Continue — nothing goes, its entry stays, and he is told to press again when it lands.
  if (asideCompactHolds(chatOfAside(a), a)) {
    addToast(`${ASIDE_CONTINUE_COMPACTING[0].toUpperCase()}${ASIDE_CONTINUE_COMPACTING.slice(1)}.`);
    return false;
  }
  dropAsideResume(a);
  if (asideAsking(a) || a.draft) return false;
  const last = a.turns[a.turns.length - 1];
  if (last) last.limitAskAt = null;
  const n = a.turns.length;
  await followUpAside(resumeMessage(p), a);
  return a.turns.length > n;
}

/** Send an aside's entry now: its words as the thread's next message, in its own chat, whatever is open. */
async function goAsideResume(key: string, r: ChatResume, clicked: boolean): Promise<void> {
  const ref = r.aside as NonNullable<ChatResume["aside"]>;
  const a = findAsideByUid(ref.uid);
  if (!a) {
    // Closed (dismissed) or gone with its chat: nothing to continue.
    delete resumes[key];
    resumeLog(`dropped ${key.slice(0, 14)} its aside is closed`);
    armResumes();
    releaseAsideSpec(r);
    if (clicked) addToast("The aside to continue is closed.");
    return;
  }
  const wait = (why: string, toast: string) => {
    if (resumes[key] && resumes[key].note !== why) {
      resumes[key].note = why;
      resumeLog(`kept ${key.slice(0, 14)} ${why}`);
      saveResumes();
    }
    if (clicked) addToast(toast);
  };
  if (asideAsking(a)) return wait("its aside is answering", "The aside is answering — press Continue again when it ends.");
  if (a.draft) return wait("its aside has no exchange yet", "The aside has nothing to continue yet.");
  // The full review's should-fix 1 (the 1299 rule): kept while its compaction is written; the clock tries again.
  if (asideCompactHolds(ref.chat ?? chatOfAside(a), a)) return wait("its aside is being compacted", "The aside is being compacted — it continues when that lands.");
  const host = asideHost(a);
  if (offReason(host.engine, "asides") !== null) return wait("its chat's engine has no asides", "This aside's chat has no engine that runs asides.");
  const n = a.turns.length;
  delete resumes[key];
  resumeWent.set(key, Date.now());
  resumeLog(`sent ${key.slice(0, 14)} chat=${ref.chat?.slice(0, 8) ?? "new"} project=${r.project.id ?? "unfiled"}`);
  armResumes();
  await followUpAside(r.text, a);
  // Not sent (its chat's project not open since launch, its log unreadable): the entry comes back for his click —
  // never on the clock, which would add a failed exchange every 15 s.
  const t = a.turns.length > n ? a.turns[a.turns.length - 1] : null;
  if (!t) {
    if (!resumes[key]) resumes[key] = { ...r, at: null, note: "its aside did not send" };
    resumeLog(`refused ${key.slice(0, 14)} not sent`);
    armResumes();
    if (clicked) addToast("The aside could not be continued — open it and press Continue.");
  } else if (t.error && /Not sent/.test(t.error)) {
    if (!resumes[key]) resumes[key] = { ...r, at: null, note: t.error };
    resumeLog(`refused ${key.slice(0, 14)} ${t.error.slice(0, 80)}`);
    armResumes();
  } else if (!resumes[key]) {
    // Sent (and its answer asked nothing more): the spec kept for it goes, as a chat's scheduled message's does.
    // Refused, it stays for his retry, as a chat's does.
    releaseAsideSpec(r);
  }
}

/**
 * The card's button (and the phone's): Resume, or — while the chat's
 * resume waits for its time — Cancel, after which only another press
 * sends it. Pressed before the window has reset it sets the time (never
 * into a window that is still exhausted); after, it goes at once.
 */
export function resumeAfterLimit(): void {
  const p = app.limitPause;
  if (!p) return;
  const key = p.session ?? NO_CHAT;
  // A pause set on `app` alone (before 543, or by the suite) gets its entry.
  if (!resumes[key]) {
    resumes[key] = { chat: key, project: homeFor(p.session), at: null, why: "limit", text: resumeMessage(p), pause: p };
  }
  const r = resumes[key];
  if (r.at !== null) {
    r.at = null;
    delete r.note;
    armResumes();
    // Cancelled: only another press sends it, so its kept spec goes.
    releaseChatSpec(key);
    return;
  }
  const delay = resumeDelayMs(p);
  if (delay === 0) {
    void goResume(key, true);
    return;
  }
  r.at = Date.now() + delay;
  armResumes();
  // Its agent spec is kept for the time (it is the chat on screen now).
  if (p.session && p.session === app.activeSessionId) void api.reserveChatAgent(p.session, true).catch(() => {});
}

/** The chat as a banner names it (nightshift backlog 079): the open
 *  session's title, else the first message of the turn just sent. */
/** Whether a call still waits on his answer, here or in a background chat. */
export function approvalWaits(id: string): boolean {
  return (
    app.pendingApprovals.some((r) => r.id === id) ||
    Object.values(app.background).some((b) => b.approvals.some((r) => r.id === id))
  );
}

export function bannerChat(): string {
  const s = app.sessions.find((x) => x.id === app.activeSessionId);
  const sent = [...app.events].reverse().find((e) => e.event === "user_message");
  return chatName(s?.title, s?.first_user ?? (sent?.event === "user_message" ? sent.text : null));
}

/**
 * The turn-end banner (nightshift backlog 079), read from the live state
 * before `finally` clears it — the segments for the files changed, the
 * last usage for the tokens, the optimistic `user_message`'s `at` for the
 * time. Whether it is posted at all (the window's focus, the setting) is
 * `notify.ts`'s decision.
 */
export function notifyTurnEnded(error: string | null, own?: { cliError: boolean; limit: boolean }): void {
  const ranIn = app.parked ? app.parked.session : app.activeSessionId;
  // The running chat's own state when he browsed away (A4: the parked
  // chat's reply, not the empty one of the chat on screen).
  const host = liveHost(app);
  notifyEnd({
    chat: app.parked ? (ranIn ? backgroundName(ranIn, app.parked.events) : "New chat") : bannerChat(),
    events: app.parked ? app.parked.events : app.events,
    segs: host.live?.segments ?? [],
    usage: host.liveUsage,
    ranIn,
    error,
    // Item 1121 wave 2 (c): `own` is a turn that is not the agent's (a ChatGPT one), its own end.
    cliError: own ? own.cliError : app.agentTurn?.is_error === true,
    limit: own ? own.limit : !!app.agentTurn?.limit,
    stopped: turnWasStopped(),
  });
}

/** The banner for a turn's end in any chat (A4): the screen's or one
 *  that ran off screen, from that chat's own log and live state. */
export function notifyEnd(t: {
  chat: string;
  events: SessionEvent[];
  segs: Segment[];
  usage: Usage | null;
  ranIn: string | null;
  error: string | null;
  cliError: boolean;
  /** The plan's limit paused the turn (item 739: the phone's push says so). */
  limit?: boolean;
  /** He stopped the turn (739 review L5): no push to the phone. */
  stopped?: boolean;
  /** Where the chat lives when the caller knows (874: an off-screen turn's
   *  record, gone before this runs); else `homeFor`. */
  home?: { id: string | null; name: string | null };
}): void {
  const sent = [...t.events].reverse().find((e) => e.event === "user_message");
  const since = sent?.event === "user_message" ? Date.parse(sent.at) : NaN;
  // The wrap-up's own turn (backlog 079's third banner, with 193): the
  // hand-off is still `wrapping` in the chat the turn ran in — the turn's
  // end moves it on only after this. A turn the CLI ended with an error
  // wrote no hand-off worth announcing.
  const wrapUp = t.ranIn !== null && handoff.chat === t.ranIn && handoff.stage === "wrapping" && !t.cliError;
  void notifyTurnEnd({
    chat: t.chat,
    segs: t.segs,
    outTokens: t.usage?.output_tokens ?? null,
    elapsedMs: Number.isNaN(since) ? null : Date.now() - since,
    error: t.error,
    handoffFill: wrapUp ? handoff.fill : null,
    phone: { chat: t.ranIn, project: (t.home ?? homeFor(t.ranIn)).id, limit: t.limit === true, cliError: t.cliError, stopped: t.stopped === true },
  });
}
