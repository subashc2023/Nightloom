/**
 * The aside threads, kept across a relaunch (nightshift backlog 137,
 * 2026-09-17; review E's FE4).
 *
 * An aside (backlog 081) is a side question of the open chat, answered
 * off its cache and written nowhere — not the log, not the CLI's files —
 * which is by design; a thread of them (backlog 130) is kept per chat in
 * a map in `state.svelte.ts`, the way drafts are (backlog 065). The map
 * was in memory only, so a relaunch took every thread with it, and an
 * engine switch nulled the open chat's without stashing it. His reading,
 * gone. Now the map is written to localStorage the way the drafts are:
 * one key, debounced, text only, every access in try/catch, and read once
 * at load. This file is the pure part — what is written and what is read
 * back — so the suite can pin it; `asides.svelte.ts` does the watching.
 *
 * What a stored turn keeps: the question, the answer as he saw it (the
 * partial text stands in for one cut short), the error, the cancelled
 * mark. Not the `seq` (per launch; a loaded turn gets a negative one,
 * unique for the card's keyed list, which no live exchange has) ~~and not
 * `cacheRead`~~ — since item 605 (2026-11-11) the answer's tokens and cost
 * estimate are kept, and `cacheRead` comes back from them, so the aside
 * tab's top bar and column read the same after a relaunch. A turn still asking when the store
 * was written comes back as cancelled with what had arrived, or not at
 * all if nothing had: nothing can still be asking after a relaunch. ~~A
 * draft card (opened from a selection, nothing asked) is not kept.~~
 *
 * Unsent text is kept since backlog 228 (2026-09-26, his "I have some
 * asides drafts that are still a work in progress"; practices §7): a
 * thread's `unsent` — the question typed in a draft card's box, or the
 * follow-up typed under an answered thread — is written with the thread,
 * and a draft card that holds text is kept with its quote and anchor, so
 * it comes back under its passage. A draft card with nothing typed is
 * still not kept: there is nothing of his in it. Whitespace alone counts
 * as nothing.
 *
 * Several threads per chat since backlog 176 (2026-09-23): a chat's entry
 * is a **list** of threads, oldest first, and each thread carries an `id`
 * (`nextAsideId`) that tabs and the side panel address it by. A store
 * written before (one thread object per chat) reads back as a list of one.
 * Past the cap the oldest *chats* go, as before.
 *
 * An incognito or ephemeral chat's threads are never written (blocker
 * 217, his "yes" of 2026-09-24; nightshift backlog 059): their answers are
 * model output about a chat whose promise is that it is written nowhere.
 * They live in the in-memory stash for the window and a relaunch loses
 * them, which is the mode's own rule. The keeper passes `skip`
 * (`isPrivateChat`), so a thread stored before this rule is dropped at the
 * next save once its chat is known to be private.
 */
import type { Aside, AsideTurn, Segment } from "./state.svelte";
import type { ChatMode } from "./types";
import type { AsideCarry, AsideParent, AsideQuote } from "./asideQuote";
import type { AsideAnchor } from "./asideCard";
import { loadFold, loadFoldRecords, storedFold, type AsideFold, type FoldRecord } from "./asideFold";
import type { Attachment } from "./types";
import type { AsideCli, AsideMoved } from "./state/asides.svelte";
import { cleanSize, type AsideSize } from "./asideFit";
import { cleanMoved } from "./asideMove";
import { cleanChanges, type AsideChange } from "./asideNotes";
import { plainOneLine } from "./plainMd";
import { deliveredNotice } from "./midTurn";
import type { HelperRun } from "./helperSpend";
import type { LimitPause } from "./limit";

export const ASIDES_KEY = "nightloom.asides";
let loadedSeq = 0;
let lastAsideId = 0;
/** A new thread's id (backlog 176): unique for the life of the window,
 *  loaded threads included. Not saved — a relaunch numbers them again. */
export function nextAsideId(): number {
  return ++lastAsideId;
}
/** Chars of JSON the store may take; past it the oldest threads go. */
export const ASIDES_MAX_CHARS = 512 * 1024;

/**
 * The chats seen open in a private mode this window (blocker 217). The
 * listing names an incognito chat's mode, but an ephemeral chat is never
 * listed and a new incognito one is not listed until its first turn — so
 * the keeper records the open chat's mode here while it is open, and the
 * record outlives the switch away. Memory only.
 */
const privateChats = new Set<string>();

/** Note the open chat's mode; a normal one records nothing. */
export function markChatMode(id: string, mode: ChatMode): void {
  if (mode !== "normal") privateChats.add(id);
}

/**
 * Whether a chat's asides stay off disk: its listing row's mode when it is
 * listed (a mode is fixed at birth, so the row is the authority), else
 * whether it was seen open as incognito or ephemeral this window.
 */
export function isPrivateChat(id: string, sessions: readonly { id: string; mode?: ChatMode }[]): boolean {
  const row = sessions.find((s) => s.id === id);
  if (row) return (row.mode ?? "normal") !== "normal";
  return privateChats.has(id);
}

/** For the suite: forget what `markChatMode` recorded. */
export function resetPrivateChats(): void {
  privateChats.clear();
}

/** A reply's segment as the store keeps it (item 674 step 6): thinking and
 *  calls trimmed past a size; a text segment as its length alone — its
 *  words are the turn's `answer`, cut back out in order on load. */
type StoredSeg =
  | { k: "th"; text: string; ms?: number }
  | { k: "rd" }
  | { k: "tx"; n: number }
  | { k: "tl"; id: string; name: string; input: unknown; result?: { content: string; is_error: boolean } }
  /** Item 1273: his message that joined the answer mid-reply, where it joined. */
  | { k: "jn"; text: string; after?: string };
/** The most of a thinking block, a call's input (as JSON) and a call's
 *  result the store keeps; `ASIDES_MAX_CHARS` still bounds the whole. */
export const ASIDE_SEG_MAX = { thinking: 8000, input: 2000, result: 2000 } as const;
const cutTo = (s: string, max: number): string => (s.length > max ? `${s.slice(0, max - 1)}…` : s);

/** A turn's segments for the store, or null when its text says it all. */
export function storeSegs(segs: Segment[] | undefined, answer: string): StoredSeg[] | null {
  if (!segs || !segs.some((x) => x.kind === "thinking" || x.kind === "tool" || x.kind === "redacted" || (x.kind === "notice" && x.delivered))) return null;
  const out: StoredSeg[] = [];
  let said = "";
  for (const x of segs) {
    if (x.kind === "thinking") {
      if (!x.text) continue;
      out.push({ k: "th", text: cutTo(x.text, ASIDE_SEG_MAX.thinking), ...(typeof x.ms === "number" ? { ms: x.ms } : {}) });
    } else if (x.kind === "redacted") out.push({ k: "rd" });
    // Item 1273: a joined message is kept whole — it is his words, part of the thread.
    else if (x.kind === "notice" && x.delivered) out.push({ k: "jn", text: x.delivered.text, ...(x.delivered.after ? { after: x.delivered.after } : {}) });
    else if (x.kind === "text") {
      said += x.text;
      out.push({ k: "tx", n: x.text.length });
    } else if (x.kind === "tool") {
      let input: unknown = x.call.input;
      try {
        if (JSON.stringify(input ?? null).length > ASIDE_SEG_MAX.input) input = {};
      } catch {
        input = {};
      }
      const r = x.call.result;
      out.push({
        k: "tl",
        id: x.call.id,
        name: x.call.name,
        input,
        ...(r ? { result: { content: cutTo(String(r.content ?? ""), ASIDE_SEG_MAX.result), is_error: r.is_error === true } } : {}),
      });
    }
  }
  // The text segments must be the answer, in order; else the answer goes
  // after the rest as one segment on load (no lengths kept).
  return said === answer ? out : [...out.filter((x) => x.k !== "tx")];
}

/** Stored segments back as a reply's (thinking closed; a call without a
 *  result reads as it was left). Null: nothing usable — the turn is its text. */
function loadSegs(v: unknown, answer: string): Segment[] | null {
  if (!Array.isArray(v) || v.length === 0) return null;
  const out: Segment[] = [];
  let at = 0;
  let texts = 0;
  for (const raw of v) {
    if (raw === null || typeof raw !== "object") continue;
    const x = raw as Record<string, unknown>;
    if (x.k === "th" && typeof x.text === "string")
      out.push({ kind: "thinking", text: x.text, done: true, ...(typeof x.ms === "number" && Number.isFinite(x.ms) ? { ms: x.ms } : {}) });
    else if (x.k === "rd") out.push({ kind: "redacted" });
    else if (x.k === "jn" && typeof x.text === "string") {
      const after = typeof x.after === "string" ? x.after : "";
      out.push({ kind: "notice", text: deliveredNotice(after, x.text), delivered: { text: x.text, after } });
    } else if (x.k === "tx" && typeof x.n === "number" && Number.isInteger(x.n) && x.n >= 0) {
      texts++;
      out.push({ kind: "text", text: answer.slice(at, at + x.n) });
      at += x.n;
    } else if (x.k === "tl" && typeof x.id === "string" && typeof x.name === "string") {
      const r = x.result as Record<string, unknown> | undefined;
      const result = r && typeof r === "object" && typeof r.content === "string" ? { content: r.content, is_error: r.is_error === true } : null;
      out.push({ kind: "tool", call: { id: x.id, name: x.name, input: x.input ?? {}, result } } as Segment);
    }
  }
  if (!out.some((x) => x.kind !== "text")) return null;
  if (texts === 0 || at !== answer.length) {
    // The lengths do not add up to the answer (or none were kept): the
    // whole answer after the thinking and the calls.
    const rest: Segment[] = out.filter((x) => x.kind !== "text");
    if (answer) rest.push({ kind: "text", text: answer });
    return rest;
  }
  return out;
}

interface StoredTurn {
  question: string;
  answer: string;
  /** Item 674 step 6: the reply's thinking and calls, so they survive a
   *  relaunch; absent on a text-only turn and on one stored before. */
  segs?: StoredSeg[];
  error: string | null;
  cancelled: boolean;
  /** The chips the question carried (backlog 283): names and kinds only —
   *  the bytes stay in memory, under the store's cap. */
  files?: { kind: Attachment["kind"]; name: string; media_type: string }[];
  model?: string;
  /** Item 605: the answer's tokens and cost estimate, so the aside tab's
   *  bar and column read the same after a relaunch. */
  usage?: { input_tokens: number; output_tokens: number; cache_read_tokens?: number };
  /** Until item 675 the CLI's running total for the whole chat, not the
   *  answer's cost: still read back (and written again, so nothing is
   *  dropped), never summed. */
  cost?: number;
  /** Item 675: what the answer itself added, and the context it left. */
  added?: number;
  context?: number;
  /** Item 674: the answer's plan-share estimate. */
  plan?: { five_hour: number | null; seven_day: number | null; replies: number };
  /** Blocker 2694: the helpers the answer called. */
  helpers?: HelperRun[];
  /** Item 639: when the answer ended (ISO) and how long it took, so the
   *  column's This turn keeps its clock after a relaunch. */
  at?: string;
  ms?: number;
  /** Item 677: when the aside's request went out and its newest round's
   *  cache read, so its refresh of the chat's cache outlives a relaunch. */
  readAt?: number;
  roundRead?: number;
  /** Item 959: its write is the chat's prefix on its own model. */
  marksChat?: boolean;
  /** Item 1057: the first round's cache read and write (`firstRead`). */
  firstRead?: number;
  firstWrite?: number;
  /** Item 775: the files the answer changed, and its note's name. */
  changes?: AsideChange[];
  noteId?: string;
  /** Item 1056: a council exchange's seat blocks and record (`AsideTurn.council`). */
  council?: string[];
  /** Item 1044, phase 2: the away server's id for an exchange asked there. */
  awayId?: string;
  /** Item 1192c: the earlier versions of this exchange (`AsideTurn.versions`). */
  versions?: { tails: StoredTurn[][]; n: number };
  /** Item 1265: what a pinned answer read (`AsideTurn.pinRead`) and the main-chat updates sent with it. */
  pinRead?: "chat" | "own";
  updates?: string;
  /** Item 1290: the usage limit that stopped this exchange (`AsideTurn.limit`), so its card outlives a relaunch. */
  limit?: LimitPause;
  /** Item 1290: a kept version's session (`AsideTurn.pinSession`). */
  pinSession?: string;
  /** Item 1296: refused because Claude Code is signed out (`AsideTurn.signedOut`). */
  signedOut?: boolean;
  /** Item 1297d: its stream ended before its result, and why (`AsideTurn.cutOff`). */
  cutOff?: string;
}

// ---- Backlog 283 (2026-10-02): the aside's composer is the chat's ----

/** The prefix of an aside's key in the drafts store: its composer's text,
 *  chips and held messages live there as a chat's do. */
export const ASIDE_DRAFT_PREFIX = "aside:";

/** A thread's stable name, written with it; random, so two windows or a
 *  reopened past thread never meet another's drafts entry. */
export function newAsideUid(): string {
  const r = typeof crypto !== "undefined" && "randomUUID" in crypto ? crypto.randomUUID() : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
  return r.replace(/-/g, "").slice(0, 16);
}

/** The drafts-store key of a thread's composer. A thread made before
 *  283 (no `uid` yet) is keyed by its window id until the keeper gives it
 *  one — `ensureAsideUid` runs wherever a thread is opened. */
export function asideDraftKey(a: { uid?: string; id: number }): string {
  return `${ASIDE_DRAFT_PREFIX}${a.uid ?? `w${a.id}`}`;
}

/** Give a thread its `uid` if it has none. Not from a `$derived`. */
export function ensureAsideUid<T extends { uid?: string }>(a: T): T {
  if (!a.uid) a.uid = newAsideUid();
  return a;
}

function cleanUid(v: unknown): string | null {
  return typeof v === "string" && /^[A-Za-z0-9_-]{4,64}$/.test(v) ? v : null;
}
function cleanPick(v: unknown): string | null {
  if (typeof v !== "string") return null;
  const t = v.trim();
  return t && t.length <= 80 ? t : null;
}

interface StoredAside {
  quote: AsideQuote | null;
  turns: StoredTurn[];
  /** The passage's place (backlog 141), so a restored thread's card opens
   *  under its passage again; absent for a composer aside. */
  anchor?: AsideAnchor;
  /** Opened from a selection and not yet asked (backlog 228): kept only
   *  when it holds `unsent` text. */
  draft?: true;
  /** Text typed in the thread's box and not sent (backlog 228). */
  unsent?: string;
  /** The name he gave the thread (item 265); absent when unnamed. */
  name?: string;
  /** *Fold into thread* under way (backlog 282): the picker or the text
   *  to review, his edit included; never a running turn. */
  fold?: AsideFold;
  /** The folds already appended (282), for the "already folded" line. */
  foldedInto?: FoldRecord[];
  /** Backlog 283: the drafts-store name, and his model / effort picks. */
  uid?: string;
  model?: string;
  effort?: string;
  /** Item 734: where he moved the card, in the chat column's px
   *  (`asideMove.ts`), so a relaunch puts it back there. */
  moved?: AsideMoved;
  /** Item 1055: the size he gave the card (`asideFit.ts`). */
  size?: AsideSize;
  /** Item 1056: the exchange its helpers fork from (`Aside.forkAt`). */
  forkAt?: number;
  /** Item 1205: its length right after a rewind (`Aside.rewoundAt`). */
  rewoundAt?: number;
  /** Item 735: minimized to one line, and an answer landed since. */
  minimized?: true;
  newReply?: true;
  /** Item 1044, phase 2: the away server's key for the thread (`Aside.away`). */
  away?: string;
  /** Item 1220: the asides it branches from (`Aside.parent`). */
  parent?: AsideParent;
  /** Item 1265: a pinned aside's own session, where it branched, its main-chat mark (`Aside.cli`). */
  cli?: AsideCli;
  /** Item 1359: a composer aside's branch point, a log index (`Aside.branch`). */
  branch?: number;
}

function storeTurn(t: AsideTurn): StoredTurn | null {
  const asking = t.answer === null && t.error === null && !t.cancelled;
  const answer = t.answer ?? t.partial;
  if (asking && !answer.trim()) return null;
  const out: StoredTurn = { question: t.question, answer, error: t.error, cancelled: t.cancelled || asking };
  if (t.attachments && t.attachments.length > 0)
    out.files = t.attachments.map((x) => ({ kind: x.kind, name: x.name, media_type: x.media_type }));
  if (t.model) out.model = t.model;
  if (t.usage) out.usage = { ...t.usage };
  if (typeof t.cost === "number") out.cost = t.cost;
  if (typeof t.added === "number") out.added = t.added;
  if (typeof t.context === "number") out.context = t.context;
  if (t.planEst) out.plan = { ...t.planEst };
  if (t.helpers && t.helpers.length > 0) out.helpers = t.helpers.map((r) => ({ ...r }));
  if (t.at) out.at = t.at;
  if (typeof t.readAt === "number" && typeof t.roundRead === "number") {
    out.readAt = t.readAt;
    out.roundRead = t.roundRead;
    if (t.marksChat) out.marksChat = true;
  }
  if (typeof t.firstRead === "number" && typeof t.firstWrite === "number") {
    out.firstRead = t.firstRead;
    out.firstWrite = t.firstWrite;
  }
  if (t.changes && t.changes.length > 0 && t.noteId) {
    out.changes = t.changes.map((c) => ({ ...c }));
    out.noteId = t.noteId;
  }
  const end = t.at ? Date.parse(t.at) : NaN;
  if (t.startedAt != null && Number.isFinite(end)) out.ms = Math.max(0, end - t.startedAt);
  else if (typeof t.tookMs === "number") out.ms = t.tookMs;
  const segs = storeSegs(t.segments, answer);
  if (segs && segs.length > 0) out.segs = segs;
  // Item 1056: the council's blocks, so its seats survive a relaunch as a chat's council turn does.
  if (t.council && t.council.length > 0) out.council = [...t.council];
  // Item 1044, phase 2: asked on the away server.
  if (cleanUid(t.awayId) !== null) out.awayId = t.awayId;
  // Item 1192c: the earlier versions of this exchange, each with the exchanges after it.
  if (t.versions && t.versions.tails.length > 0) {
    const tails = t.versions.tails.map((tail) => tail.map(storeTurn).filter((x): x is StoredTurn => x !== null)).filter((tail) => tail.length > 0);
    if (tails.length > 0) out.versions = { tails, n: Math.min(t.versions.n, tails.length + 1) };
  }
  // Item 1265: a pinned answer's read, and the main-chat updates he added to it.
  if (t.pinRead === "chat" || t.pinRead === "own") out.pinRead = t.pinRead;
  if (typeof t.updates === "string" && t.updates) out.updates = t.updates;
  // Item 1290: the limit that stopped it, and a kept version's session.
  if (t.limit) out.limit = { ...t.limit, subagents: [...t.limit.subagents], agents: t.limit.agents.map((x) => ({ ...x })) };
  const own = cleanSession(t.pinSession);
  if (own) out.pinSession = own;
  if (t.signedOut === true) out.signedOut = true;
  if (typeof t.cutOff === "string" && t.cutOff) out.cutOff = t.cutOff;
  return out;
}

/** Item 1290: a CLI session id as stored — a non-empty string under 200 characters, else null. */
function cleanSession(v: unknown): string | null {
  return typeof v === "string" && v.trim() && v.length <= 200 ? v.trim() : null;
}

/** Item 1290: a stored limit pause read back; null when malformed. Exported for the suite. */
export function cleanLimit(v: unknown): LimitPause | null {
  if (v === null || typeof v !== "object") return null;
  const m = v as Record<string, unknown>;
  const num = (x: unknown) => (typeof x === "number" && Number.isFinite(x) ? x : null);
  if (typeof m.text !== "string") return null;
  const agents = Array.isArray(m.agents)
    ? m.agents
        .filter((x): x is Record<string, unknown> => x !== null && typeof x === "object")
        .map((x) => ({
          tool_use_id: String(x.tool_use_id ?? ""),
          agent_id: String(x.agent_id ?? ""),
          description: String(x.description ?? ""),
          status: String(x.status ?? ""),
        }))
    : [];
  return {
    session: typeof m.session === "string" ? m.session : null,
    resetsAtMs: num(m.resetsAtMs),
    window: typeof m.window === "string" ? m.window : null,
    text: m.text,
    subagents: Array.isArray(m.subagents) ? m.subagents.filter((x): x is string => typeof x === "string") : [],
    agents,
    hitAtMs: num(m.hitAtMs) ?? 0,
  };
}

/** Item 1265: a stored `cli` read back (or written): only well-formed fields; null when none. Exported for the suite. */
export function cleanCli(v: unknown): AsideCli | null {
  if (v === null || typeof v !== "object") return null;
  const m = v as Record<string, unknown>;
  const out: AsideCli = {};
  const id = (x: unknown) => (typeof x === "string" && x.trim() && x.length <= 200 ? x.trim() : null);
  const n = (x: unknown) => (typeof x === "number" && Number.isFinite(x) && x >= 0 ? Math.floor(x) : null);
  const session = id(m.session);
  if (session) out.session = session;
  const base = id(m.baseSession);
  if (base) out.baseSession = base;
  const at = id(m.baseAt);
  if (at) out.baseAt = at;
  const tokens = n(m.baseTokens);
  if (tokens !== null) out.baseTokens = tokens;
  const sync = n(m.sync);
  if (sync !== null) out.sync = sync;
  if (m.midTurn === true) out.midTurn = true;
  return Object.keys(out).length > 0 ? out : null;
}

/** Unsent text worth keeping: anything but whitespace, kept as typed. */
function unsentOf(a: Aside): string | null {
  const u = a.unsent ?? "";
  return u.trim() ? u : null;
}

/**
 * Whether a thread's composer holds something besides its text — chips or
 * held messages in the drafts store (backlog 283). The keeper sets it
 * (`setAsideHeld`), so this file stays pure; a draft card holding only a
 * chip is then kept, as one holding text is.
 */
let heldElsewhere: (a: Aside) => boolean = () => false;
export function setAsideHeld(fn: (a: Aside) => boolean): void {
  heldElsewhere = fn;
}

function storeAside(a: Aside): StoredAside | null {
  const unsent = unsentOf(a);
  let out: StoredAside;
  if (a.draft) {
    // A draft card with nothing typed holds nothing of his (backlog 228)
    // — unless its composer holds a chip or a held message (283).
    if (unsent === null && !heldElsewhere(a)) return null;
    out = { quote: a.quote, turns: [], draft: true };
  } else {
    const turns = a.turns.map(storeTurn).filter((t): t is StoredTurn => t !== null);
    if (turns.length === 0) return null;
    out = { quote: a.quote, turns };
  }
  if (a.anchor) out.anchor = a.anchor;
  if (unsent !== null) out.unsent = unsent;
  const name = cleanAsideName(a.name);
  if (name !== null) out.name = name;
  // Backlog 282: the fold's text and the folds done ride with the thread,
  // a closed one's too (`storedAsideOf` keeps them), so closing the card
  // never loses a summary he has not appended.
  const fold = a.draft ? null : storedFold(a.fold);
  if (fold) out.fold = fold;
  if (!a.draft && a.foldedInto && a.foldedInto.length > 0) out.foldedInto = a.foldedInto.map((r) => ({ ...r }));
  if (a.uid) out.uid = a.uid;
  const model = cleanPick(a.model);
  if (model !== null) out.model = model;
  if (typeof a.effort === "string") out.effort = a.effort.trim().slice(0, 80);
  // Item 1056: "Fork helpers from here" on the aside.
  if (typeof a.forkAt === "number" && Number.isInteger(a.forkAt) && a.forkAt >= 0) out.forkAt = a.forkAt;
  // Item 1205: a rewound thread's question stays settled across a relaunch.
  if (typeof a.rewoundAt === "number" && Number.isInteger(a.rewoundAt) && a.rewoundAt > 0) out.rewoundAt = a.rewoundAt;
  const moved = a.moved ? cleanMoved(a.moved) : null;
  if (moved) out.moved = moved;
  const size = a.size ? cleanSize(a.size) : null;
  if (size) out.size = size;
  if (a.minimized) {
    out.minimized = true;
    if (a.newReply) out.newReply = true;
  }
  // Item 1044, phase 2: the away server's key, kept with a closed thread too.
  if (cleanUid(a.away) !== null) out.away = a.away;
  // Item 1220: an aside of an aside keeps what it branched from, so a relaunch asks with the same context.
  const parent = cleanParent(a.parent);
  if (parent) out.parent = parent;
  // Item 1265: the thread's own session and branch point, so a relaunch continues it.
  const cli = cleanCli(a.cli);
  if (cli) out.cli = cli;
  // Item 1359: where a composer aside branched, so its card is drawn there after a relaunch.
  if (!a.anchor && cleanBranch(a.branch) !== null) out.branch = a.branch!;
  return out;
}

/** Item 1359: a stored branch point — a log index, or none. */
export function cleanBranch(v: unknown): number | null {
  return typeof v === "number" && Number.isInteger(v) && v >= 0 ? v : null;
}

/** Item 1220: a stored `parent` read back (or written): a label and a non-empty chain of carries, each with a label,
 *  a passage or none, and its exchanges; a malformed one is none. Pure; exported for the suite. */
export function cleanParent(v: unknown): AsideParent | null {
  if (v === null || typeof v !== "object") return null;
  const p = v as Record<string, unknown>;
  if (!Array.isArray(p.chain)) return null;
  const chain: AsideCarry[] = [];
  for (const c of p.chain) {
    if (c === null || typeof c !== "object") return null;
    const r = c as Record<string, unknown>;
    if (typeof r.label !== "string" || !Array.isArray(r.turns)) return null;
    const turns = r.turns.filter(
      (t): t is { question: string; answer: string } =>
        t !== null && typeof t === "object" && typeof (t as Record<string, unknown>).question === "string" && typeof (t as Record<string, unknown>).answer === "string",
    );
    chain.push({ label: r.label, quote: isQuote(r.quote) ? cleanQuote(r.quote) : null, turns: turns.map((t) => ({ question: t.question, answer: t.answer })) });
  }
  if (chain.length === 0) return null;
  const out: AsideParent = { label: typeof p.label === "string" ? p.label : chain[chain.length - 1]!.label, chain };
  const uid = cleanUid(p.uid);
  if (uid !== null) out.uid = uid;
  return out;
}

/** A passage as kept: its text, role and place, and (item 1220) whether it was an aside's. */
function cleanQuote(q: AsideQuote): AsideQuote {
  const out: AsideQuote = { text: q.text, role: q.role, ordinal: q.ordinal };
  if (q.in === "aside") out.in = "aside";
  return out;
}

/** Whether the store keeps this thread (a draft with no text is not; nor
 *  a thread whose only turn was still asking with nothing arrived). The
 *  tab store numbers aside tabs by their place among these. */
export function asideKept(a: Aside): boolean {
  return storeAside(a) !== null;
}

/**
 * The store as it is written: threads by chat id, insertion order (the
 * oldest first), trimmed from the front past the cap so the newest
 * threads are the ones kept. A chat `skip` names (an incognito or
 * ephemeral one, blocker 217) is left out. Pure.
 */
export function serializeAsides(
  map: ReadonlyMap<string, readonly Aside[]>,
  skip: (chat: string) => boolean = () => false,
): string {
  const entries: [string, StoredAside[]][] = [];
  for (const [k, list] of map) {
    if (skip(k)) continue;
    const s = list.map(storeAside).filter((a): a is StoredAside => a !== null);
    if (s.length > 0) entries.push([k, s]);
  }
  let out = JSON.stringify(Object.fromEntries(entries));
  while (out.length > ASIDES_MAX_CHARS && entries.length > 1) {
    entries.shift();
    out = JSON.stringify(Object.fromEntries(entries));
  }
  return out;
}

function isAnchor(v: unknown): v is AsideAnchor {
  if (v === null || typeof v !== "object") return false;
  const a = v as Record<string, unknown>;
  return (
    typeof a.turn === "number" &&
    typeof a.block === "number" &&
    typeof a.start === "number" &&
    typeof a.end === "number" &&
    (a.side === "below" || a.side === "above")
  );
}

function isQuote(v: unknown): v is AsideQuote {
  if (v === null || typeof v !== "object") return false;
  const q = v as Record<string, unknown>;
  return typeof q.text === "string" && (q.role === "assistant" || q.role === "user") && typeof q.ordinal === "number";
}

/** One stored exchange read back; a malformed one is `null`. */
function loadTurn(t: unknown): AsideTurn | null {
  if (t === null || typeof t !== "object") return null;
  const m = t as Record<string, unknown>;
  const question = typeof m.question === "string" ? m.question : "";
  const answer = typeof m.answer === "string" ? m.answer : "";
  if (!question && !answer) return null;
  const turn: AsideTurn = {
    seq: --loadedSeq,
    question,
    partial: answer,
    answer,
    error: typeof m.error === "string" ? m.error : null,
    cancelled: m.cancelled === true,
    cacheRead: 0,
  };
  // Backlog 283: the chips by name — the bytes were never written, so a
  // loaded chip is drawn and not sent again (`data` empty).
  if (Array.isArray(m.files)) {
    const files: Attachment[] = [];
    for (const f of m.files) {
      if (f === null || typeof f !== "object") continue;
      const x = f as Record<string, unknown>;
      if ((x.kind !== "image" && x.kind !== "document" && x.kind !== "file") || typeof x.name !== "string") continue;
      files.push({ id: 0, kind: x.kind, name: x.name, media_type: typeof x.media_type === "string" ? x.media_type : "", data: "" });
    }
    if (files.length > 0) turn.attachments = files;
  }
  if (typeof m.model === "string" && m.model) turn.model = m.model;
  // Item 605: the figures the tab's bar and column read.
  const u = m.usage as Record<string, unknown> | undefined;
  if (u && typeof u === "object" && typeof u.input_tokens === "number" && typeof u.output_tokens === "number") {
    turn.usage = { input_tokens: u.input_tokens, output_tokens: u.output_tokens };
    if (typeof u.cache_read_tokens === "number") {
      turn.usage.cache_read_tokens = u.cache_read_tokens;
      turn.cacheRead = u.cache_read_tokens;
    }
  }
  if (typeof m.cost === "number" && Number.isFinite(m.cost)) turn.cost = m.cost;
  // Blocker 2694: the helpers' runs, each with an engine and its numbers.
  if (Array.isArray(m.helpers)) {
    const runs = (m.helpers as unknown[]).flatMap((r): HelperRun[] => {
      if (r === null || typeof r !== "object") return [];
      const x = r as Record<string, unknown>;
      if (typeof x.engine !== "string") return [];
      const n = (v: unknown) => (typeof v === "number" && Number.isFinite(v) && v >= 0 ? v : 0);
      return [{
        engine: x.engine,
        ...(typeof x.model === "string" ? { model: x.model } : {}),
        ...(typeof x.usd === "number" && Number.isFinite(x.usd) ? { usd: x.usd } : {}),
        input: n(x.input),
        cached: n(x.cached),
        output: n(x.output),
        ...(x.write === true ? { write: true } : {}),
      }];
    });
    if (runs.length > 0) turn.helpers = runs;
  }
  // Item 675: the answer's own cost and the context it left.
  if (typeof m.added === "number" && Number.isFinite(m.added) && m.added >= 0) turn.added = m.added;
  if (typeof m.context === "number" && Number.isFinite(m.context) && m.context >= 0) turn.context = m.context;
  // Item 674: the plan-share estimate.
  const pe = m.plan as { five_hour?: unknown; seven_day?: unknown; replies?: unknown } | null | undefined;
  if (pe && typeof pe === "object" && typeof pe.replies === "number") {
    const pct = (x: unknown) => (typeof x === "number" && Number.isFinite(x) ? x : null);
    turn.planEst = { five_hour: pct(pe.five_hour), seven_day: pct(pe.seven_day), replies: pe.replies };
  }
  // Item 639: the answer's time and clock.
  if (typeof m.at === "string" && Number.isFinite(Date.parse(m.at))) turn.at = m.at;
  if (typeof m.ms === "number" && Number.isFinite(m.ms) && m.ms >= 0) turn.tookMs = m.ms;
  // Item 677: the answer's read of the chat's cache.
  if (typeof m.readAt === "number" && Number.isFinite(m.readAt) && typeof m.roundRead === "number" && m.roundRead >= 0) {
    turn.readAt = m.readAt;
    turn.roundRead = m.roundRead;
    if (m.marksChat === true) turn.marksChat = true;
  }
  // Item 1057: the first round's read and write, for the cold label.
  if (typeof m.firstRead === "number" && m.firstRead >= 0 && typeof m.firstWrite === "number" && m.firstWrite >= 0) {
    turn.firstRead = m.firstRead;
    turn.firstWrite = m.firstWrite;
  }
  // Item 775: what it changed, for the thread's line.
  const changes = cleanChanges(m.changes);
  if (changes.length > 0 && typeof m.noteId === "string") {
    turn.changes = changes;
    turn.noteId = m.noteId;
  }
  // Item 674 step 6: the thinking and calls; an older entry has none
  // and reads as its text.
  const segs = loadSegs(m.segs, turn.partial);
  if (segs) turn.segments = segs;
  // Item 1056: a council exchange's seat blocks and record.
  if (Array.isArray(m.council)) {
    const blocks = m.council.filter((b): b is string => typeof b === "string" && b.length > 0);
    if (blocks.length > 0) turn.council = blocks;
  }
  // Item 1044, phase 2: the away server's id for it.
  const awayId = cleanUid(m.awayId);
  if (awayId !== null) turn.awayId = awayId;
  // Item 1192c: the earlier versions of this exchange (Ask again / Edit in place), each with the exchanges after it.
  const v = m.versions as { tails?: unknown; n?: unknown } | null | undefined;
  if (v && typeof v === "object" && Array.isArray(v.tails) && typeof v.n === "number") {
    const tails = v.tails
      .map((tail) => (Array.isArray(tail) ? tail.map(loadTurn).filter((x): x is AsideTurn => x !== null) : []))
      .filter((tail) => tail.length > 0);
    if (tails.length > 0) turn.versions = { tails, n: Math.min(Math.max(1, Math.round(v.n)), tails.length + 1) };
  }
  // Item 1265: a pinned answer's read, and the updates sent with it.
  if (m.pinRead === "chat" || m.pinRead === "own") turn.pinRead = m.pinRead;
  if (typeof m.updates === "string" && m.updates) turn.updates = m.updates;
  // Item 1290: the limit that stopped it (its card, not a bare error, after a relaunch), and a kept version's session.
  const limit = cleanLimit(m.limit);
  if (limit) turn.limit = limit;
  const own = cleanSession(m.pinSession);
  if (own) turn.pinSession = own;
  if (m.signedOut === true) turn.signedOut = true;
  if (typeof m.cutOff === "string" && m.cutOff) turn.cutOff = m.cutOff.slice(0, 2000);
  return turn;
}

/** Read the store back into threads. A malformed entry costs that entry. */
function loadAside(v: unknown): Aside | null {
  if (v === null || typeof v !== "object") return null;
  const a = v as Record<string, unknown>;
  const quote = isQuote(a.quote) ? cleanQuote(a.quote) : null;
  const turns: AsideTurn[] = [];
  for (const t of Array.isArray(a.turns) ? a.turns : []) {
    const turn = loadTurn(t);
    if (turn) turns.push(turn);
  }
  const anchor = isAnchor(a.anchor) ? a.anchor : null;
  const unsent = typeof a.unsent === "string" && a.unsent.trim() ? a.unsent : null;
  const name = cleanAsideName(a.name);
  // A draft card kept for its unsent question (backlog 228).
  const uid = cleanUid(a.uid) ?? newAsideUid();
  const picks = (x: Aside): Aside => {
    const m = cleanPick(a.model);
    if (m !== null) x.model = m;
    if (typeof a.effort === "string") x.effort = a.effort.trim().slice(0, 80);
    // Item 1056: the exchange its helpers fork from.
    if (typeof a.forkAt === "number" && Number.isInteger(a.forkAt) && a.forkAt >= 0) x.forkAt = a.forkAt;
    // Item 1205: the rewound thread's settled question.
    if (typeof a.rewoundAt === "number" && Number.isInteger(a.rewoundAt) && a.rewoundAt > 0) x.rewoundAt = a.rewoundAt;
    // Item 734: where he moved the card; one kept from a passage needs it.
    const moved = cleanMoved(a.moved);
    // Item 1359: or from a composer aside's branch turn (its "passage" is that turn's foot).
    if (moved && (moved.from === "column" || anchor || cleanBranch(a.branch) !== null)) x.moved = moved;
    // Item 1055: the size he gave the card.
    const size = cleanSize(a.size);
    if (size) x.size = size;
    // Item 735: minimized, and its dot.
    if (a.minimized === true) {
      x.minimized = true;
      if (a.newReply === true) x.newReply = true;
    }
    // Item 1044, phase 2: the away server's key for the thread.
    const away = cleanUid(a.away);
    if (away !== null) x.away = away;
    // Item 1220: what an aside of an aside branched from.
    const parent = cleanParent(a.parent);
    if (parent) x.parent = parent;
    // Item 1265: the pinned thread's own session and branch point.
    const cli = cleanCli(a.cli);
    if (cli) x.cli = cli;
    // Item 1359: a composer aside's branch point.
    const branch = anchor ? null : cleanBranch(a.branch);
    if (branch !== null) x.branch = branch;
    return x;
  };
  if (a.draft === true) {
    // Kept for its text, or (283) for chips its composer holds — the
    // keeper only writes such a draft, so a draft read back is his.
    const d: Aside = { id: nextAsideId(), uid, quote, draft: true, turns: [], anchor };
    if (unsent !== null) d.unsent = unsent;
    if (name !== null) d.name = name;
    return picks(d);
  }
  if (turns.length === 0) return null;
  const out: Aside = picks({ id: nextAsideId(), uid, quote, draft: false, turns, anchor });
  if (unsent !== null) out.unsent = unsent;
  if (name !== null) out.name = name;
  const fold = loadFold(a.fold);
  if (fold) out.fold = fold;
  const done = loadFoldRecords(a.foldedInto);
  if (done.length > 0) out.foldedInto = done;
  return out;
}

export function loadAsides(storage: Pick<Storage, "getItem">): Map<string, Aside[]> {
  const out = new Map<string, Aside[]>();
  try {
    const raw = storage.getItem(ASIDES_KEY);
    if (!raw) return out;
    const parsed = JSON.parse(raw) as unknown;
    if (parsed === null || typeof parsed !== "object") return out;
    for (const [k, v] of Object.entries(parsed as Record<string, unknown>)) {
      // A list since backlog 176; one thread object before it.
      const list = (Array.isArray(v) ? v : [v]).map(loadAside).filter((a): a is Aside => a !== null);
      if (list.length > 0) out.set(k, list);
    }
  } catch {
    // A broken store reads as no threads; the next save rewrites it.
  }
  return out;
}

export function saveAsides(
  map: ReadonlyMap<string, readonly Aside[]>,
  storage: Pick<Storage, "setItem">,
  skip?: (chat: string) => boolean,
): void {
  try {
    storage.setItem(ASIDES_KEY, serializeAsides(map, skip));
  } catch {
    // best-effort, as the drafts are
  }
}

// ---- Night batch B (item 229, 2026-09-26): the past asides' hooks ----
// Additions only (agent AS edits the code above tonight). A closed thread
// is kept in `asideHistory.ts` under its own key in the same stored form a
// thread has here, so these two wrappers are the whole interface.

/** A thread's stored form, as `nightloom.asides` writes it. */
export type StoredAsideForm = StoredAside;

/** One thread in its stored form; null for a draft or a thread with
 *  nothing to keep (the rule `serializeAsides` applies).
 *  Merge (2026-09-26, AS's 228 × B's 229): the store now keeps a draft
 *  and a thread's `unsent` text; a *closed* thread keeps neither — every
 *  close with text went through the Discard confirmation, so the text was
 *  dropped on purpose and must not come back when the past aside reopens. */
export function storedAsideOf(a: Aside): StoredAsideForm | null {
  const out = storeAside(a);
  if (out === null || out.draft) return null;
  delete out.unsent;
  // A reopened past thread gets a fresh drafts-store name (backlog 283):
  // what its box held was discarded with the close.
  delete out.uid;
  return out;
}

/** A stored thread read back as a live one, with a fresh id; null when
 *  malformed or empty (and, since the 228 merge, for a draft), and never
 *  with `unsent` text. */
export function asideFromStored(v: unknown): Aside | null {
  const a = loadAside(v);
  if (a === null || a.draft) return null;
  delete a.unsent;
  return a;
}

// ---- Item 265 (2026-09-29): an aside's name ----
// He can name a thread; the name is written with it here (and so with a
// past thread, whose stored form is this one), so it survives a relaunch
// and a close-and-reopen. Unnamed, a thread is called by its first
// question, else its passage — the label every list and tab shows.

/** Chars a name keeps; a longer one is cut. */
export const ASIDE_NAME_MAX = 80;

/** A name as kept: one line, trimmed, capped; null for none. */
export function cleanAsideName(v: unknown): string | null {
  if (typeof v !== "string") return null;
  const one = v.replace(/\s+/g, " ").trim();
  if (!one) return null;
  return cutWords(one, ASIDE_NAME_MAX);
}

/** `s` in at most `max` characters, cut after a whole word with an
 *  ellipsis (items 673, 674: his title read cut mid-word, then ended
 *  abruptly at the name's cap); a single word longer than half the limit
 *  has no boundary to cut at. */
function cutWords(s: string, max: number): string {
  if (s.length <= max) return s;
  const cut = s.slice(0, max - 1);
  const sp = cut.lastIndexOf(" ");
  return (sp > max * 0.5 ? cut.slice(0, sp) : cut).replace(/[\s,;:.—-]+$/, "") + "…";
}
/** A question or passage on one line, uncapped: the label's own `max` cuts it. */
// Item 999: a passage quoted from a reply drops its Markdown marks.
const oneLine = (v: unknown): string | null => (typeof v === "string" ? plainOneLine(v) || null : null);

/** What a thread is called: its name, else its first question, else a
 *  snippet of its passage, else "Aside". One line, at most `max` chars. */
export function asideLabel(
  a: { name?: string; quote: { text: string } | null; turns: readonly { question: string }[]; unsent?: string },
  max = 60,
): string {
  const pick =
    cleanAsideName(a.name) ??
    oneLine(a.turns[0]?.question) ??
    oneLine(a.quote?.text) ??
    "Aside";
  return cutWords(pick, max);
}

// ---- Item 1044 (2026-12-01): the threads beside the chat, on disk ----
// `asideServer.ts` writes each chat's threads whole beside the chat (the
// service's `aside_store`), in this file's stored form, so the away server
// mirrors them with the chat. These two wrappers keep everything the
// window's own store keeps — a draft's text and the drafts-store name too.

/** A live thread in the window store's form; null when nothing is kept. */
export function storedOpenAside(a: Aside): StoredAsideForm | null {
  return storeAside(a);
}

/** A thread read back from that form, drafts and unsent text kept; null
 *  when malformed. */
export function loadStoredAside(v: unknown): Aside | null {
  return loadAside(v);
}
