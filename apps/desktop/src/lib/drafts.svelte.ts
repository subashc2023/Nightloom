/**
 * The composer's draft, per chat (nightshift backlog 065, 2026-09-15).
 *
 * Until today the text and the attachments were state inside
 * `Composer.svelte`, and the component outlives a chat switch — so a draft
 * typed in one chat was still in the box after clicking another, which is
 * the bug he reported ("chat drafts seem to be universal"). Now the draft
 * lives here, keyed by the chat it belongs to: the open chat's id, or
 * ~~`"new"` while no chat is open~~ — since 2026-09-16 (nightshift backlog
 * 094) `new:<project id>:<kind>` while no chat is open (the pending chat,
 * backlog 061), `unfiled` standing in for no project. One literal key for
 * the pending chat was one slot for the whole app: a draft typed into one
 * project's New chat was still in the box after ⌘O into another project,
 * and an incognito draft showed in an ordinary new chat. The kind is part
 * of the key for the same reason the pending kind is held on both sides
 * (blocker 061): the draft belongs to the chat it will make, and that chat
 * has a project and a kind before it has an id. The composer binds to the
 * entry for the current key and nothing else; the key changing is what
 * swaps the box.
 *
 * The pending chat's draft follows the chat it creates: the first send
 * lands a `session_created` line, `send` picks the id off it, and the one
 * line there calls `moveDraft(pendingKey, id)` with the key it computed at
 * the moment of the send — so anything typed *during* the first turn (the
 * box is not locked while a reply streams) is under the new id when the
 * key changes to it, rather than left behind under the pending key.
 *
 * A store written before 094 has its pending draft under the bare `"new"`;
 * `loadDrafts` reads that entry once as `new:unfiled:normal` (there is no
 * record of which project it was typed in) and the next save writes the
 * new shape. Nothing stored is dropped.
 *
 * Persisted to localStorage, best-effort, the way the transcript prefs
 * are: one key, written debounced, read at load, every access in
 * try/catch. Text always; an attachment only when it is small enough to be
 * worth the storage — the store as a whole has a few megabytes and a pasted
 * screenshot is often most of one, so an attachment over
 * `PERSIST_ATTACHMENT_MAX` base64 chars (or past `PERSIST_TOTAL_MAX` for
 * the whole store) stays in memory only, and a relaunch keeps the text and
 * drops that chip. Said here because it is the one place a draft is not
 * whole across a relaunch.
 *
 * Clearing: sending clears that chat's entry. Nothing else does — not a
 * switch, not Escape, not a delete of the chat (the entry outlives the
 * row, harmlessly). The never-lose-work rule.
 *
 * The queue (nightshift backlog 089, 2026-09-16): a message sent while a
 * turn is running is held here, in the same entry as the draft, under
 * `queue` — oldest first — and the composer sends the oldest as the next
 * turn when the running one ends. It lives with the draft because it is
 * the same kind of thing: words he typed that have not reached the model.
 * Same key, so the pending chat's queue moves to the chat it makes; same
 * store, so a relaunch keeps it (attachments under the same caps); and a
 * send clears the box but never the queue, which is why `clearDraft`
 * keeps the entry while a queue remains. The engine does not matter:
 * `send` is one path for both.
 *
 * The in-place edit (nightshift backlog 137, 2026-09-17): the editor open
 * on a past turn is the same kind of thing — words he typed that have not
 * gone anywhere — and it lived inside `Transcript.svelte`, which since
 * the tabs (099) unmounts far more often than it used to: a note tab in
 * the same pane, the live tab dragged to the other pane, a turn started
 * from the phone. Each of those lost the draft. So the open edit, one per
 * chat, is stashed here (`stashEdit` / `takeEdit`), keyed by the chat, the
 * turn's index inside; the transcript writes it on a switch, on unmount
 * and when a turn starts, and reads it back on mount, on the switch back
 * and when the turn ends. In memory only for now — it is not in the
 * localStorage entry, so a relaunch is the one thing that drops it.
 *
 * The draft history (nightshift backlog 158, 2026-09-18): an 11k-character
 * draft was queued during a turn, taken back into the box (↑ in an empty
 * box takes back the newest held message — silently), and then replaced
 * by a paste that carried a screenshot instead of the words. Nothing in
 * the store was wrong; the store simply held only the newest text. So
 * every composer key keeps a ring of the last `HISTORY_PER_KEY` texts of
 * `HISTORY_MIN_CHARS` or more that *left the box*: a send, a queue, and a
 * replacement that dropped more than half of what was there in one change
 * (a select-all paste, a cut — never a keystroke, which keeps all but one
 * character). A second store, `nightloom.draft-history`, written the same
 * way as the drafts; `HISTORY_TOTAL_MAX` across every key, oldest dropped
 * first. It follows `moveDraft` as the draft does. A send never erases it.
 *
 * And a held message is never dropped by the app (only by his ×): a queued
 * message whose send failed goes back into the box when the box is empty,
 * and to the head of the queue when it is not (`requeueFront`) — before
 * 158 it was dropped in the second case.
 */
import type { Attachment, ChatMode } from "./types";
import type { EditState } from "./edit";
import type { BoxPlace } from "./boxPlace";
import { copyComments, offsetAnchors, readComments, shiftAnchors, type CommentSource, type PassageComment } from "./passageComments";
import { sentComments } from "./sentComments";
import { shiftStaged, readStaged, oweStaged, moveOwed, type StagedAnswer } from "./stagedAnswers.svelte";

export interface Draft {
  text: string;
  attachments: Attachment[];
  /** Messages sent during a turn, oldest first; empty when none. */
  queue: QueuedMessage[];
  /**
   * Where the caret and selection were in the box (backlog 290): offsets
   * into `text`, kept with the draft so a switch back, a reload and a quit
   * all put the caret where he left it. Absent until he has placed one.
   * Read through `clampSel` — never trusted past the text's length, and
   * never a reason to change the text.
   */
  sel?: DraftSel;
  /**
   * How far the box was scrolled, in pixels (backlog 355): a draft taller
   * than its box comes back at the same place after a switch, a reload or
   * a quit, not at its top. Absent until the box has scrolled; written and
   * put back only by the composer (`ScrollHold`, `boxPlace.ts`).
   */
  scroll?: number;
  /**
   * Comments on passages (item 754, `passageComments.ts`): chips over the
   * box, each a quoted passage and his words about it, sent with the box's
   * text as one message. Absent or empty when none. Part of the draft, so
   * a switch, a reload and a quit keep them; Send clears them with the
   * text, and × drops one only after its confirm.
   */
  comments?: PassageComment[];
}

/** A caret (`start === end`) or a selection, in characters of the draft. */
export interface DraftSel {
  start: number;
  end: number;
}

function readSel(v: unknown): DraftSel | undefined {
  if (v === null || typeof v !== "object") return undefined;
  const m = v as Record<string, unknown>;
  const ok = (n: unknown): n is number => typeof n === "number" && Number.isInteger(n) && n >= 0;
  if (!ok(m.start) || !ok(m.end)) return undefined;
  return { start: Math.min(m.start, m.end), end: Math.max(m.start, m.end) };
}

/** One held message: what a send would have carried, plus a row id. */
export interface QueuedMessage {
  id: number;
  text: string;
  attachments: Attachment[];
  /** Item 1160: answers staged into this message (Add to reply); filed as answered blockers when it goes. */
  staged?: StagedAnswer[];
  /** Sent into the running turn (nightshift backlog 328): its uuid, the
   *  turn's key, and — once the turn took it — where (`after`). A row with
   *  no `after` when the turn ends goes back to being an ordinary held
   *  message, sent as the next turn; nothing is lost. */
  inject?: { id: string; turn: string; after?: string; now?: boolean; reply?: boolean; nowAt?: number };
  /** Item 1299: sent while the chat (or pinned aside) was being compacted — held, with its line, until the
   *  compaction ends; then it goes to the compacted session (or the old one, if the compaction failed). */
  compactWait?: true;
}

/**
 * The pending chat's key before backlog 094: one literal for the whole app.
 * Kept for the one-time read in `loadDrafts`; nothing writes it any more.
 */
export const LEGACY_NEW_DRAFT_KEY = "new";
/** The prefix of every pending-chat key; a chat id never starts with it. */
export const NEW_DRAFT_PREFIX = "new:";
/** What stands for "no project" in a pending-chat key. */
export const UNFILED = "unfiled";

const KEY = "nightloom.drafts";
const SAVE_DELAY_MS = 400;
/** The draft history's store (backlog 158). */
const HISTORY_KEY = "nightloom.draft-history";
/** A text shorter than this is not worth a ring slot. */
export const HISTORY_MIN_CHARS = 200;
/** Snapshots kept per composer key, newest first. */
export const HISTORY_PER_KEY = 10;
/** Characters of text across every key's ring; the oldest go first. */
export const HISTORY_TOTAL_MAX = 200 * 1024;
/** Base64 chars; ~384 KB of file. */
export const PERSIST_ATTACHMENT_MAX = 512 * 1024;
/** Base64 chars across every persisted attachment. */
export const PERSIST_TOTAL_MAX = 3 * 1024 * 1024;

/** What the composer binds to while a chat has no entry yet. Frozen: a
 *  write goes through `draftFor`, which makes the entry. */
const EMPTY: Draft = Object.freeze({
  text: "",
  attachments: Object.freeze([]) as unknown as Attachment[],
  queue: Object.freeze([]) as unknown as QueuedMessage[],
});

/**
 * The pending chat's key: `new:<project id>:<kind>`, `unfiled` for no
 * project. A pending chat has a project and a kind before it has an id,
 * and the draft belongs to the chat it will make. A pending chat in a
 * thread (item 510) has a key of its own, `…:<kind>:thread:<slug>`: what is
 * typed under a thread's + and under the plain New chat never mix, and the
 * plain key is unchanged, so saved drafts stay where they are.
 */
export function newDraftKey(
  projectId: string | null | undefined,
  mode: ChatMode = "normal",
  thread: string | null = null,
): string {
  const key = `${NEW_DRAFT_PREFIX}${projectId ?? UNFILED}:${mode}`;
  return thread ? `${key}:thread:${thread}` : key;
}

/** Whether a pending chat in thread `slug` holds words or chips (item 510):
 *  the mark on the thread's row. Every kind a thread can be bound in. */
export function hasThreadDraft(projectId: string | null | undefined, slug: string): boolean {
  return hasBoxDraft(newDraftKey(projectId, "normal", slug)) || hasBoxDraft(newDraftKey(projectId, "incognito", slug));
}

/** The open chat's id, or the pending chat's key while none is open. */
export function draftKey(
  activeSessionId: string | null,
  projectId: string | null | undefined = null,
  mode: ChatMode = "normal",
  thread: string | null = null,
): string {
  return activeSessionId ?? newDraftKey(projectId, mode, thread);
}

function readQueue(v: unknown): QueuedMessage[] {
  if (!Array.isArray(v)) return [];
  const out: QueuedMessage[] = [];
  for (const q of v) {
    if (q === null || typeof q !== "object") continue;
    const m = q as Record<string, unknown>;
    const text = typeof m.text === "string" ? m.text : "";
    const attachments = Array.isArray(m.attachments) ? m.attachments.filter(isAttachment).map(revive) : [];
    if (!text && attachments.length === 0) continue;
    // Item 1160: its staged answers, still owed to the blocker file when it goes.
    const staged = readStaged(JSON.stringify({ q: m.staged }))["q"] ?? [];
    // ~~`compactWait` kept across a restart~~ — full review 2026-12-16 (mac-ui nit 8): the compaction it waited on is
    // gone with the run, and a kept mark sent it by itself as soon as the chat was shown. Read back as an ordinary held
    // message: shown in the queue, sent by his Send next or the next turn's end — never by itself at launch.
    out.push({ id: typeof m.id === "number" ? m.id : 0, text, attachments, ...(staged.length ? { staged } : {}) });
  }
  return out;
}

function isAttachment(v: unknown): v is Attachment {
  if (v === null || typeof v !== "object") return false;
  const a = v as Record<string, unknown>;
  return (
    typeof a.id === "number" &&
    (a.kind === "image" || a.kind === "document" || a.kind === "file") &&
    typeof a.media_type === "string" &&
    typeof a.name === "string" &&
    typeof a.data === "string"
  );
}

/** A chip read back without its bytes but with a copy on disk (item 491,
 *  `stash`): pending until `restoreStashed` fills it, so Send waits. */
function revive(a: Attachment): Attachment {
  return a.stash && !a.data ? { ...a, pending: true } : a;
}

/** Read the store. A malformed entry costs that entry, not the store. */
export function loadDrafts(storage: Pick<Storage, "getItem"> = localStorage): Record<string, Draft> {
  const out: Record<string, Draft> = {};
  try {
    const raw = storage.getItem(KEY);
    if (!raw) return out;
    const parsed = JSON.parse(raw) as unknown;
    if (parsed === null || typeof parsed !== "object") return out;
    for (const [raw_k, v] of Object.entries(parsed as Record<string, unknown>)) {
      if (v === null || typeof v !== "object") continue;
      const d = v as Record<string, unknown>;
      const text = typeof d.text === "string" ? d.text : "";
      const attachments = Array.isArray(d.attachments) ? d.attachments.filter(isAttachment).map(revive) : [];
      const queue = readQueue(d.queue);
      const sel = readSel(d.sel);
      const scroll = typeof d.scroll === "number" && Number.isFinite(d.scroll) && d.scroll > 0 ? d.scroll : undefined;
      const comments = readComments(d.comments);
      if (!text && attachments.length === 0 && queue.length === 0 && comments.length === 0) continue;
      // The pre-094 pending key, read once into the unfiled ordinary slot.
      // Appended if that slot is already in the store, so neither is lost.
      const k = raw_k === LEGACY_NEW_DRAFT_KEY ? newDraftKey(null) : raw_k;
      const prior = out[k];
      if (!prior) {
        out[k] = {
          text,
          attachments,
          queue,
          ...(sel ? { sel } : {}),
          ...(scroll !== undefined ? { scroll } : {}),
          ...(comments.length > 0 ? { comments } : {}),
        };
      } else {
        const by = prior.text && text ? prior.text.length + 1 : 0;
        prior.text = prior.text ? (text ? `${prior.text}\n${text}` : prior.text) : text;
        prior.attachments.push(...attachments);
        prior.queue.push(...queue);
        if (comments.length > 0) prior.comments = [...(prior.comments ?? []), ...offsetAnchors(comments, by)];
      }
    }
  } catch {
    // A broken store reads as no drafts; the next save rewrites it.
  }
  return out;
}

/**
 * The store as it is written: empty entries dropped, attachments kept
 * only under the caps above. Pure, so the test can pin what a big paste
 * does to the file without a storage at all.
 */
export function serializeDrafts(map: Record<string, Draft>): string {
  let budget = PERSIST_TOTAL_MAX;
  const keep = (list: Attachment[]): Attachment[] => {
    const kept: Attachment[] = [];
    for (const a of list) {
      // A chip still converting has no bytes to keep (item 277); his file
      // is still where he dropped it from. One being read back from its
      // copy on disk (item 491) keeps its place.
      if (a.pending && !a.stash) continue;
      let data = a.data;
      // Pasted text (item 284) is kept like the box's text, past the caps:
      // there is no file to drop again, and the clipboard may have moved on.
      if (!a.pasted) {
        if (a.data.length > PERSIST_ATTACHMENT_MAX || a.data.length > budget) {
          // A long PDF over the caps (item 491) is kept by its copy on
          // disk: the chip, its pages and his route choice, no bytes.
          if (!a.stash) continue;
          data = "";
        } else budget -= a.data.length;
      }
      kept.push({
        id: a.id,
        kind: a.kind,
        media_type: a.media_type,
        name: a.name,
        data,
        ...(a.label ? { label: a.label } : {}),
        ...(a.pasted ? { pasted: true } : {}),
        ...(a.pages ? { pages: a.pages } : {}),
        ...(a.whole ? { whole: true } : {}),
        ...(a.stash ? { stash: a.stash } : {}),
        ...(a.pick ? { pick: a.pick } : {}),
      });
    }
    return kept;
  };
  const out: Record<string, Draft> = {};
  for (const [k, d] of Object.entries(map)) {
    // An edit box's chips (item 336) are not written: the editor they
    // belong to (`stashEdit`) lives in memory only, so after a reload they
    // would be orphans holding a past turn's images against the shared
    // budget, crowding out a box's real chips (w6-review 2026-10-11). They
    // still follow a chat switch and an unmount, which never reload.
    if (k.startsWith(EDIT_DRAFT_PREFIX)) continue;
    const queue = d.queue ?? [];
    const comments = copyComments(d.comments);
    if (!d.text && d.attachments.length === 0 && queue.length === 0 && comments.length === 0) continue;
    out[k] = {
      text: d.text,
      attachments: keep(d.attachments),
      queue: queue.map((q) => ({ id: q.id, text: q.text, attachments: keep(q.attachments), ...(q.staged?.length ? { staged: q.staged } : {}), ...(q.compactWait ? { compactWait: true } : {}) })),
      ...(d.sel ? { sel: { start: d.sel.start, end: d.sel.end } } : {}),
      ...(d.scroll ? { scroll: d.scroll } : {}),
      ...(comments.length > 0 ? { comments } : {}),
    };
  }
  return JSON.stringify(out);
}

export function saveDrafts(
  map: Record<string, Draft>,
  storage: Pick<Storage, "setItem"> = localStorage,
): void {
  try {
    storage.setItem(KEY, serializeDrafts(map));
  } catch {
    // Over quota, most likely. Try once more with the text alone: the text
    // is the part that cannot be re-pasted — and so is text pasted as an
    // attachment (item 284), which stays with it.
    try {
      const pastedOnly = (list: Attachment[]) => list.filter((a) => a.pasted);
      const bare: Record<string, Draft> = {};
      for (const [k, d] of Object.entries(map))
        bare[k] = {
          text: d.text,
          attachments: pastedOnly(d.attachments),
          queue: (d.queue ?? []).map((q) => ({ id: q.id, text: q.text, attachments: pastedOnly(q.attachments), ...(q.staged?.length ? { staged: q.staged } : {}), ...(q.compactWait ? { compactWait: true } : {}) })),
          ...(d.sel ? { sel: d.sel } : {}),
          ...(d.scroll ? { scroll: d.scroll } : {}),
          ...(d.comments?.length ? { comments: d.comments } : {}),
        };
      storage.setItem(KEY, serializeDrafts(bare));
    } catch {
      // best-effort
    }
  }
}

function readInitial(): Record<string, Draft> {
  return typeof localStorage === "undefined" ? {} : loadDrafts();
}

export const drafts: Record<string, Draft> = $state(readInitial());

// Attachment ids are per launch and only have to be unique among the
// chips on screen; restored ones are counted so a new paste cannot reuse
// one of theirs.
let attachSeq = 0;
// Queue row ids likewise: per launch, unique among the rows on screen.
let queueSeq = 0;
// Comment ids (item 754) likewise.
let commentSeq = 0;
for (const d of Object.values(drafts)) {
  for (const c of d.comments ?? []) commentSeq = Math.max(commentSeq, c.id);
  for (const a of d.attachments) attachSeq = Math.max(attachSeq, a.id);
  for (const q of d.queue) {
    queueSeq = Math.max(queueSeq, q.id);
    for (const a of q.attachments) attachSeq = Math.max(attachSeq, a.id);
  }
}

export function nextAttachmentId(): number {
  return ++attachSeq;
}

export function nextQueueId(): number {
  return ++queueSeq;
}

let timer: ReturnType<typeof setTimeout> | null = null;
// When the oldest unwritten change was made (item 486), or null when all is
// written.
let pendingSince: number | null = null;

/** The longest a change waits unwritten while typing never pauses (item 486). */
export const SAVE_MAX_WAIT_MS = 1000;

/**
 * How long to wait before writing, `now` ms after the oldest unwritten
 * change at `since`: the 400 ms debounce, but never past
 * `SAVE_MAX_WAIT_MS` from that change. The plain debounce reset on every
 * keystroke, so steady typing (a key every 100–300 ms) wrote nothing until
 * he paused — a crash mid-burst (2026-10-30) loses all of it. Now it loses
 * at most ~1 s.
 */
export function saveDelay(since: number, now: number): number {
  return Math.max(0, Math.min(SAVE_DELAY_MS, since + SAVE_MAX_WAIT_MS - now));
}

/** Write soon. Debounced: a keystroke is not worth a synchronous write. */
function schedule(): void {
  if (timer !== null) clearTimeout(timer);
  const now = Date.now();
  if (pendingSince === null) pendingSince = now;
  timer = setTimeout(flushDrafts, saveDelay(pendingSince, now));
}

/** Write now. Called on the debounce and when the page is going away. */
export function flushDrafts(): void {
  if (timer !== null) clearTimeout(timer);
  timer = null;
  pendingSince = null;
  if (typeof localStorage === "undefined") return;
  saveDrafts(drafts);
}

if (typeof window !== "undefined") {
  window.addEventListener("pagehide", flushDrafts);
}

/** The entry for a key, or the frozen empty draft. Never inserts. */
export function readDraft(key: string): Draft {
  return drafts[key] ?? EMPTY;
}

/** The entry for a key, made if missing. For writes. */
export function draftFor(key: string): Draft {
  let d = drafts[key];
  if (!d) {
    d = { text: "", attachments: [], queue: [] };
    drafts[key] = d;
    d = drafts[key]!;
  }
  return d;
}

/**
 * Item 1354: nothing left worth keeping — no text, no chip, no held
 * message and no comment on a passage. The one test every "drop the
 * entry when it empties" uses: before, the queue paths (a turn's end
 * settling its injected rows above all) left comments out, so a reply
 * ending deleted the whole draft of a box holding only a half-typed
 * comment (his comment lost 2026-12-18 2:49 PM).
 */
export function isEmptyDraft(d: Pick<Draft, "text" | "attachments" | "queue" | "comments">): boolean {
  return !d.text && d.attachments.length === 0 && d.queue.length === 0 && !d.comments?.length;
}

/** Non-empty text, at least one chip, or a held message: ~~what earns the
 *  row its mark~~ — since backlog 346 (2026-10-12) what must not be dropped
 *  without asking (an aside's discard question); the mark reads
 *  `hasBoxDraft`. */
export function hasDraft(key: string): boolean {
  const d = drafts[key];
  return (
    d !== undefined &&
    (d.text.trim().length > 0 || d.attachments.length > 0 || d.queue.length > 0 || (d.comments?.length ?? 0) > 0)
  );
}

/** What is in the box itself — non-empty text or a chip — and not a held
 *  message (backlog 346): what earns a tab and a sidebar row the "has a
 *  draft" mark. A message queued mid-turn is on its way to the model and
 *  shown in the composer's queue row; the mark read "has a draft" over an
 *  empty box (live check 2026-10-12). */
export function hasBoxDraft(key: string): boolean {
  const d = drafts[key];
  return d !== undefined && (d.text.trim().length > 0 || d.attachments.length > 0 || (d.comments?.length ?? 0) > 0);
}

export function setDraftText(key: string, text: string): void {
  if (!drafts[key] && !text) return;
  const d = draftFor(key);
  // A change that drops more than half of what was there (a select-all
  // paste, a cut) is a replacement; the old words go to the ring first.
  if (d.text.length >= HISTORY_MIN_CHARS && retained(d.text, text) * 2 < d.text.length) recordDraft(key, d.text);
  // Item 1147: each comment's place in the text moves with the edit.
  shiftAnchors(d.comments, d.text, text, d.sel?.start);
  // Item 1151: a staged answer's place in the text moves with the edit.
  shiftStaged(key, d.text, text, d.sel?.start);
  d.text = text;
  schedule();
}

/**
 * Keep where the caret is (backlog 290). Only on an entry that exists: an
 * empty box has nowhere else for the caret to be, so it never makes one —
 * and it never touches the text.
 */
export function setDraftSelection(key: string, start: number, end: number): void {
  const d = drafts[key];
  if (!d) return;
  const a = Math.max(0, Math.min(start, end));
  const b = Math.max(0, Math.max(start, end));
  if (d.sel && d.sel.start === a && d.sel.end === b) return;
  d.sel = { start: a, end: b };
  schedule();
}

/**
 * Keep how far the box is scrolled (backlog 355). As with the caret, only
 * on an entry that exists, and never touching the text.
 */
export function setDraftScroll(key: string, top: number): void {
  const d = drafts[key];
  if (!d || !Number.isFinite(top)) return;
  const v = Math.max(0, Math.round(top));
  if ((d.scroll ?? 0) === v) return;
  if (v === 0) delete d.scroll;
  else d.scroll = v;
  schedule();
}

/** The kept scroll; null when none (the box at its top). */
export function draftScroll(key: string): number | null {
  return drafts[key]?.scroll ?? null;
}

/** The kept caret, as stored (unclamped); null when none. */
export function draftSelection(key: string): DraftSel | null {
  const s = drafts[key]?.sel;
  return s ? { start: s.start, end: s.end } : null;
}

// ---- comments on passages (item 754) ---------------------------------------

/** Add a comment chip for a passage to `key`'s box; returns its id. */
export function addComment(key: string, quote: string, source: CommentSource, ordinal: number, note = ""): number {
  const d = draftFor(key);
  const at = caretAnchor(d);
  const c: PassageComment = { id: ++commentSeq, quote, source, ordinal, note, ...(at > 0 ? { at } : {}), made: Date.now() };
  d.comments = [...(d.comments ?? []), c];
  schedule();
  return c.id;
}

/** Item 1147: where a comment saved now goes in the text — the box's kept
 *  caret (its end, for a selection), else the end of the text. */
function caretAnchor(d: Draft): number {
  const n = d.text.length;
  return d.sel ? Math.min(d.sel.end, n) : n;
}

/** Item 1147: comment `id` saved (Enter): its place is the box's caret now. */
export function anchorComment(key: string, id: number): void {
  const d = drafts[key];
  const c = d?.comments?.find((x) => x.id === id);
  if (!d || !c) return;
  const at = caretAnchor(d);
  // Item 1147 + 1151: saved now — the order against an answer staged at the same spot.
  c.made = Date.now();
  schedule();
  if ((c.at ?? 0) === at) return;
  if (at > 0) c.at = at;
  else delete c.at;
  schedule();
}

/** His words on comment `id`, written as he types. */
export function setCommentNote(key: string, id: number, note: string): void {
  const c = drafts[key]?.comments?.find((x) => x.id === id);
  if (!c || c.note === note) return;
  c.note = note;
  schedule();
}

/** Item 1146: comments taken out of a box, newest last, per box; memory only
 *  (⌘Z gives the last back with its words). */
const DISCARDED_MAX = 20;
const discarded = new Map<string, { c: PassageComment; at: number }[]>();

/** Drop comment `id` (Escape on its card, × after its confirm, or its card
 *  closed with no words). Its words go to the ring first, and the comment
 *  itself to the box's discard stack for `undoDiscardComment`. */
export function removeComment(key: string, id: number): void {
  const d = drafts[key];
  if (!d?.comments) return;
  const at = d.comments.findIndex((x) => x.id === id);
  if (at < 0) return;
  const c = d.comments[at]!;
  if (c.note.trim()) recordDraft(key, c.note);
  const stack = discarded.get(key) ?? [];
  stack.push({ c: { ...c }, at });
  while (stack.length > DISCARDED_MAX) stack.shift();
  discarded.set(key, stack);
  d.comments = d.comments.filter((x) => x.id !== id);
  if (d.comments.length === 0) delete d.comments;
  if (isEmptyDraft(d)) delete drafts[key];
  schedule();
}

/** Item 1146: a comment with no words whose card is gone: out (it still
 *  goes to the discard stack; nothing written is lost). */
export function dropCommentIfEmpty(key: string, id: number): void {
  const c = drafts[key]?.comments?.find((x) => x.id === id);
  if (c && c.note.trim() === "") removeComment(key, id);
}

/** Item 1146: whether ⌘Z has a discarded comment to give back in `key`'s box. */
export function hasDiscardedComment(key: string): boolean {
  return (discarded.get(key)?.length ?? 0) > 0;
}

/** Item 1146: the last discarded comment back in `key`'s box, words and all,
 *  at its old place; its id, or 0 when none. */
export function undoDiscardComment(key: string): number {
  const last = discarded.get(key)?.pop();
  if (!last) return 0;
  const d = draftFor(key);
  const c: PassageComment = { ...last.c, id: ++commentSeq };
  const list = [...(d.comments ?? [])];
  list.splice(Math.min(last.at, list.length), 0, c);
  d.comments = list;
  schedule();
  return c.id;
}

/** Tests: forget every box's discard stack. */
export function forgetDiscardedComments(): void {
  discarded.clear();
}

/**
 * Item 892: a sent message's comments back in `key`'s box as chips (a
 * rewind, a failed send, a held row taken back) — before any already
 * there, as its chips go before his; fresh ids. Returns the ids given.
 */
export function restoreComments(key: string, list: readonly PassageComment[], anchored = true): number[] {
  if (list.length === 0) return [];
  // Item 1147: places kept when the box holds the text they were in;
  // otherwise before the box's text (the place they had before 1147).
  const back = copyComments([...list]).map((c) => {
    const r: PassageComment = { ...c, id: ++commentSeq };
    if (!anchored) delete r.at;
    return r;
  });
  const d = draftFor(key);
  d.comments = [...back, ...(d.comments ?? [])];
  schedule();
  return back.map((c) => c.id);
}

/** Item 892: the chips `restoreComments` gave, taken out again (a rewind's
 *  Undo) — silently, since the message they came with is back in the thread. */
export function withdrawComments(key: string, ids: readonly number[]): void {
  const d = drafts[key];
  if (!d?.comments || ids.length === 0) return;
  d.comments = d.comments.filter((c) => !ids.includes(c.id));
  if (d.comments.length === 0) delete d.comments;
  if (isEmptyDraft(d)) delete drafts[key];
  schedule();
}

/** The comments in `key`'s box, oldest first; empty when none. */
export function draftComments(key: string): PassageComment[] {
  return drafts[key]?.comments ?? [];
}

export function addAttachment(key: string, a: Attachment): void {
  draftFor(key).attachments.push(a);
  schedule();
}

/** The draft whose box holds chip `id`: `key`'s, else whichever box it
 *  moved to — Retry's `carryDraft` (item 333) moves a chip whose
 *  conversion is still running into the fork (wave 5 review). Chip ids are
 *  unique across drafts (`attachSeq`), so the search cannot mistake one. */
function holderOf(key: string, id: number): Draft | undefined {
  if (drafts[key]?.attachments.some((a) => a.id === id)) return drafts[key];
  return Object.values(drafts).find((d) => d.attachments.some((a) => a.id === id));
}

/** Chip `id` as it is now — in `key`'s box or the box it moved to — or
 *  null once removed or sent (item 467: a draft image's open card reads
 *  its bytes here, and closes when there are none). */
export function findChip(key: string, id: number): Attachment | null {
  return holderOf(key, id)?.attachments.find((a) => a.id === id) ?? null;
}

/** Every chip, box and queue alike, read back without its bytes but with a
 *  copy on disk (item 491): what `restoreStashed` fills after a relaunch. */
export function stashedChips(): { key: string; chip: Attachment }[] {
  const out: { key: string; chip: Attachment }[] = [];
  for (const [key, d] of Object.entries(drafts)) {
    for (const chip of d.attachments) if (chip.stash && !chip.data) out.push({ key, chip });
    for (const q of d.queue ?? []) for (const chip of q.attachments) if (chip.stash && !chip.data) out.push({ key, chip });
  }
  return out;
}

/**
 * Item 491 follow-up: every draft-file id (`stash`, a hex SHA-256) a stored
 * value names, found anywhere in its JSON — so a change of the drafts'
 * shape cannot hide a copy from the prune. `null` when the value cannot be
 * read: the prune then deletes nothing.
 */
export function draftFileIdsIn(raw: string | null): string[] | null {
  if (raw === null) return [];
  let v: unknown;
  try {
    v = JSON.parse(raw);
  } catch {
    return null;
  }
  const out = new Set<string>();
  const walk = (x: unknown) => {
    if (Array.isArray(x)) for (const y of x) walk(y);
    else if (x && typeof x === "object")
      for (const [k, y] of Object.entries(x)) {
        if (k === "stash" && typeof y === "string" && /^[0-9a-f]{64}$/i.test(y)) out.add(y.toLowerCase());
        else walk(y);
      }
  };
  walk(v);
  return [...out];
}

/** The draft-file ids the saved drafts (and their history ring) and the
 *  drafts in memory name; `null` when the store cannot be read. */
export function draftFileIds(storage: Pick<Storage, "getItem"> | null = typeof localStorage === "undefined" ? null : localStorage): string[] | null {
  if (!storage) return null;
  let saved: (string[] | null)[];
  try {
    saved = [draftFileIdsIn(storage.getItem(KEY)), draftFileIdsIn(storage.getItem(HISTORY_KEY))];
  } catch {
    return null;
  }
  if (saved.some((l) => l === null)) return null;
  const live = draftFileIdsIn(JSON.stringify(drafts)) ?? [];
  return [...new Set([...saved.flat(), ...live] as string[])];
}

/** Fill, or with `null` drop, a chip `stashedChips` gave — wherever it
 *  now sits, box or queue. */
export function settleStashed(chip: Attachment, patch: Partial<Attachment> | null): void {
  for (const d of Object.values(drafts)) {
    for (const list of [d.attachments, ...(d.queue ?? []).map((q) => q.attachments)]) {
      const i = list.findIndex((a) => a.id === chip.id);
      if (i < 0) continue;
      if (patch) Object.assign(list[i], patch);
      else list.splice(i, 1);
      schedule();
      return;
    }
  }
}

/** Change a chip in place — a conversion finishing (item 277). A chip
 *  removed meanwhile stays removed; `false` says so. */
export function updateAttachment(key: string, id: number, patch: Partial<Attachment>): boolean {
  const a = holderOf(key, id)?.attachments.find((x) => x.id === id);
  if (!a) return false;
  Object.assign(a, patch);
  schedule();
  return true;
}

export function removeAttachment(key: string, id: number): void {
  const d = holderOf(key, id);
  if (!d) return;
  const i = d.attachments.findIndex((a) => a.id === id);
  if (i >= 0) d.attachments.splice(i, 1);
  schedule();
}

export function setDraftAttachments(key: string, attachments: Attachment[]): void {
  if (!drafts[key] && attachments.length === 0) return;
  draftFor(key).attachments = attachments;
  schedule();
}

/** Sending is the one thing that clears a draft — the box, never the
 *  queue: a held message is not the one that just went. Comments on
 *  passages (item 754) go only when the send carried them
 *  (`withComments`: Send, Queue, the council); any other send from the box
 *  (Ask aside, Send later, the wrap-up) leaves them where they are. */
export function clearDraft(key: string, withComments = false): void {
  const d = drafts[key];
  if (!d) return;
  recordDraft(key, d.text);
  if (withComments) delete d.comments;
  if (d.queue.length === 0 && !d.comments?.length) {
    delete drafts[key];
  } else {
    d.text = "";
    d.attachments = [];
    delete d.sel;
    delete d.scroll;
    // Item 1147: the text they were placed in went; they go first again.
    for (const c of d.comments ?? []) delete c.at;
  }
  schedule();
}

/**
 * Drop a key's whole entry — text, chips, held messages (backlog 283: an
 * aside closed after its Discard question). The words go to `ring`'s
 * ring of earlier drafts first (the chat's, for an aside — a key that is
 * gone has no box to recall them into), under the ring's usual length
 * rule, so a long discarded question can still be fetched back.
 */
export function discardDraft(key: string, ring: string = key): void {
  const d = drafts[key];
  if (d) {
    recordDraft(ring, d.text);
    for (const q of d.queue) recordDraft(ring, q.text);
    for (const c of d.comments ?? []) if (c.note.trim()) recordDraft(ring, c.note);
    delete drafts[key];
    schedule();
  }
  if (ring !== key && draftHistory[key]) {
    delete draftHistory[key];
    scheduleHistory();
  }
}

/** Hold a message for the next turn, after any already held. */
export function enqueueMessage(key: string, text: string, attachments: Attachment[], staged: StagedAnswer[] = [], compactWait = false): QueuedMessage {
  const q: QueuedMessage = { id: nextQueueId(), text, attachments, ...(staged.length ? { staged } : {}), ...(compactWait ? { compactWait: true as const } : {}) };
  draftFor(key).queue.push(q);
  recordDraft(key, text);
  schedule();
  return q;
}

/**
 * A held message back at the head of the queue (backlog 158): what a
 * failed send does with the words it took when the box already holds
 * others. It keeps its row id, so the strip shows the same row again.
 */
export function requeueFront(key: string, q: QueuedMessage): void {
  if (!q.text && q.attachments.length === 0) return;
  draftFor(key).queue.unshift(q);
  schedule();
}

/**
 * Where the pending chat's draft went (`moveDraft`), by pending key: a
 * turn sent from the New chat page drains the queue of the chat it made
 * (backlog 375). Forgotten when a new turn leaves from that key.
 */
const movedTo = new Map<string, string>();

/** A turn leaves from `key` now: an older move from it says nothing. */
export function forgetMove(key: string): void {
  movedTo.delete(key);
}

/**
 * The queue a turn's end may send from (nightshift backlog 375,
 * 2026-10-18): only the queue of the chat that turn ran in — `from`, the
 * key it was sent from, or the chat the pending key became — and only
 * while that chat is the one open (`live`). Anything else is `null`: the
 * chat he queued in is not on screen, so its messages wait there rather
 * than go to whatever chat is open. Before, the drain after a turn read
 * the composer's key at that moment, and a message queued in a chat
 * whose turn ended while he was in another project went into that one.
 */
export function queueAfterTurn(from: string, live: string): string | null {
  return ranKey(from) === live ? live : null;
}

/** The draft key of the chat a turn sent from `from` ran in: `from`, or
 *  the chat the pending key became (375). */
export function ranKey(from: string): string {
  return movedTo.get(from) ?? from;
}

/**
 * The pending chat's queue follows the chat its first turn made when that
 * turn goes off screen (backlog 375): rows he queued while it ran belong
 * to it, not to the next New chat of the project. Only the queue — words
 * in the box under the pending key may be a new draft for another chat.
 */
export function moveQueue(from: string, to: string): void {
  if (from === to) return;
  movedTo.set(from, to);
  const src = drafts[from];
  if (!src || src.queue.length === 0) return;
  draftFor(to).queue.push(...src.queue);
  src.queue = [];
  if (isEmptyDraft(src)) delete drafts[from];
  schedule();
}

/** The oldest held message, removed: what goes as the next turn. */
export function shiftQueue(key: string): QueuedMessage | null {
  const d = drafts[key];
  if (!d || d.queue.length === 0) return null;
  const q = d.queue.shift()!;
  if (isEmptyDraft(d)) delete drafts[key];
  schedule();
  return q;
}

/**
 * A held message back into the box (its row gone): the words go in
 * front of anything already typed, the chips after the ones there, so
 * nothing on either side is lost. `id` omitted takes the newest, which
 * is what ↑ in an empty box does (the CLI's rule, backlog 089).
 */
export function takeBackQueued(key: string, id?: number): QueuedMessage | null {
  const d = drafts[key];
  if (!d || d.queue.length === 0) return null;
  const i = id === undefined ? d.queue.length - 1 : d.queue.findIndex((q) => q.id === id);
  if (i < 0) return null;
  const [q] = d.queue.splice(i, 1);
  // Item 892: a held message that carried comments comes back as its
  // typed text and its chips, not the comments flattened into the text.
  const sc = sentComments(q!.text);
  const words = sc ? sc.typed : q!.text;
  // Item 1147: the box's own comments move with its text, now after the words.
  if (d.text && words && d.comments) d.comments = offsetAnchors(d.comments, words.length + 1);
  d.text = d.text ? (words ? `${words}\n${d.text}` : d.text) : words;
  d.attachments.push(...q!.attachments);
  if (sc) restoreComments(key, sc.comments);
  // Item 1314: its staged answers' words are in the text now; the answers are owed to the box, so the send that
  // carries them files them (as a failed send's are, item 1160) — a take-back itself files nothing.
  if (q!.staged?.length) oweStaged(key, q!.staged);
  schedule();
  return q!;
}

/** The row went into the running turn (backlog 328). */
export function markInjected(key: string, qid: number, inject: { id: string; turn: string; reply?: boolean }): void {
  const q = drafts[key]?.queue.find((r) => r.id === qid);
  if (!q) return;
  q.inject = { ...inject };
  schedule();
}

/** The turn took the row whose uuid is `id` (backlog 328), `after` the
 *  step named. ~~The row stays, marked, until the turn ends.~~ It leaves
 *  the queue at once (backlog 366, 2026-10-18): it is sent — the reply
 *  shows it in place, and the log has it as his message at the turn's end
 *  — and a queue box still holding it read as "not sent yet" beside a
 *  transcript saying it was. */
/** Item 1281: told when a row Send now hurried is taken — its click-to-taken time is logged (`queue.svelte.ts`). */
let onHurriedTaken: (key: string, nowAt: number) => void = () => {};
export function setHurriedTakenHook(fn: (key: string, nowAt: number) => void): void {
  onHurriedTaken = fn;
}
export function markDelivered(id: string): boolean {
  for (const [key, d] of Object.entries(drafts)) {
    const i = d.queue.findIndex((r) => r.inject?.id === id);
    if (i >= 0) {
      const at = d.queue[i]!.inject?.nowAt;
      if (at !== undefined) onHurriedTaken(key, at);
      d.queue.splice(i, 1);
      if (isEmptyDraft(d)) delete drafts[key];
      schedule();
      return true;
    }
  }
  return false;
}

/** Send now went out for the row (backlog 339): the CLI stops the step
 *  it is in and takes it at once. */
export function markSendNow(key: string, qid: number): void {
  const q = drafts[key]?.queue.find((r) => r.id === qid);
  if (!q?.inject) return;
  q.inject.now = true;
  // Item 1281: when Send now went out, for the line's seconds and the timing log.
  q.inject.nowAt = Date.now();
  schedule();
}

/** No longer sent (taken back, or refused): an ordinary held row again. */
export function clearInjected(key: string, qid: number): void {
  const q = drafts[key]?.queue.find((r) => r.id === qid);
  if (!q?.inject) return;
  delete q.inject;
  schedule();
}

/**
 * The turn `turn` ended (backlog 328): the rows it took (`delivered`, or
 * marked by their event) leave the queue — they are in the chat now — and
 * every other row sent into it is an ordinary held message again, which
 * the queue sends as the next turn. Across every key: the chat on screen
 * may be another by now.
 */
export function settleInjected(turn: string, delivered: string[]): void {
  let changed = false;
  for (const [key, d] of Object.entries(drafts)) {
    const before = d.queue.length;
    d.queue = d.queue.filter((q) => !(q.inject?.turn === turn && (q.inject.after !== undefined || delivered.includes(q.inject.id))));
    for (const q of d.queue) {
      if (q.inject?.turn === turn) {
        delete q.inject;
        changed = true;
      }
    }
    if (d.queue.length !== before) changed = true;
    if (isEmptyDraft(d)) delete drafts[key];
  }
  if (changed) schedule();
}

/**
 * Item 925: a cancelled held message back where it stood (its toast's
 * Undo) — at `at` in the queue, or the end if the queue is shorter now. It
 * keeps its row id; one already back (a second Undo) is not added twice.
 */
export function restoreQueued(key: string, q: QueuedMessage, at: number): void {
  const d = draftFor(key);
  if (d.queue.some((r) => r.id === q.id)) return;
  d.queue.splice(Math.max(0, Math.min(at, d.queue.length)), 0, q);
  schedule();
}

/** Drop a held message. His click, not the app's. */
export function dropQueued(key: string, id: number): void {
  const d = drafts[key];
  if (!d) return;
  const i = d.queue.findIndex((q) => q.id === id);
  if (i >= 0) d.queue.splice(i, 1);
  if (isEmptyDraft(d)) delete drafts[key];
  schedule();
}

/**
 * The pending chat's draft becomes the created chat's. Anything already
 * under `to` (a fork's key, say) is kept and the moved text appended
 * after it, so neither side's words are lost.
 */
export function moveDraft(from: string, to: string): void {
  if (from === to) return;
  // The turn sent from `from` drains `to`'s queue at its end (375).
  movedTo.set(from, to);
  // Item 1314b: answers owed by a take-back in the pending chat go with its words, so the made chat's send files them.
  moveOwed(from, to);
  const src = drafts[from];
  if (!src) return;
  const dst = drafts[to];
  if (!dst) {
    drafts[to] = {
      text: src.text,
      attachments: src.attachments.slice(),
      queue: src.queue.slice(),
      ...(src.sel ? { sel: { ...src.sel } } : {}),
      ...(src.scroll ? { scroll: src.scroll } : {}),
      ...(src.comments?.length ? { comments: src.comments.slice() } : {}),
    };
  } else {
    const by = dst.text && src.text ? dst.text.length + 1 : 0;
    dst.text = dst.text ? (src.text ? `${dst.text}\n${src.text}` : dst.text) : src.text;
    dst.attachments.push(...src.attachments);
    dst.queue.push(...src.queue);
    // Item 1147: the moved comments keep their places in the moved text.
    if (src.comments?.length) dst.comments = [...(dst.comments ?? []), ...offsetAnchors(src.comments, by)];
  }
  delete drafts[from];
  schedule();
  moveHistory(from, to);
}

/**
 * The box's words and chips follow him into a fork (item 333's Retry):
 * what `from` held is appended to whatever `to` holds, as `moveDraft`
 * does, but held messages stay where they were queued — they were meant
 * for that chat. Nothing is dropped: an empty `from` changes nothing.
 */
export function carryDraft(from: string, to: string): void {
  if (from === to) return;
  const src = drafts[from];
  if (!src || (!src.text && src.attachments.length === 0 && !src.comments?.length)) return;
  const dst = draftFor(to);
  const by = dst.text && src.text ? dst.text.length + 1 : 0;
  dst.text = dst.text ? (src.text ? `${dst.text}\n${src.text}` : dst.text) : src.text;
  dst.attachments.push(...src.attachments);
  // Item 1147: the carried comments keep their places in the carried text.
  if (src.comments?.length) dst.comments = [...(dst.comments ?? []), ...offsetAnchors(src.comments, by)];
  if (!dst.sel && src.sel) dst.sel = { ...src.sel };
  if (!dst.scroll && src.scroll) dst.scroll = src.scroll;
  if (src.queue.length === 0) delete drafts[from];
  else {
    src.text = "";
    src.attachments = [];
    delete src.sel;
    delete src.scroll;
    delete src.comments;
  }
  schedule();
}

// ---- the draft history, per chat (backlog 158) ------------------------------

/** One text that left a box, and when. */
export interface DraftSnapshot {
  text: string;
  /** ISO time. */
  at: string;
}

/** Read the history store. A malformed entry costs that entry. */
export function loadDraftHistory(
  storage: Pick<Storage, "getItem"> = localStorage,
): Record<string, DraftSnapshot[]> {
  const out: Record<string, DraftSnapshot[]> = {};
  try {
    const raw = storage.getItem(HISTORY_KEY);
    if (!raw) return out;
    const parsed = JSON.parse(raw) as unknown;
    if (parsed === null || typeof parsed !== "object") return out;
    for (const [k, v] of Object.entries(parsed as Record<string, unknown>)) {
      if (!Array.isArray(v)) continue;
      const ring: DraftSnapshot[] = [];
      for (const s of v) {
        if (s === null || typeof s !== "object") continue;
        const m = s as Record<string, unknown>;
        if (typeof m.text !== "string" || !m.text) continue;
        ring.push({ text: m.text, at: typeof m.at === "string" ? m.at : "" });
      }
      if (ring.length > 0) out[k] = ring.slice(0, HISTORY_PER_KEY);
    }
  } catch {
    // A broken store reads as no history; the next save rewrites it.
  }
  return out;
}

/**
 * The history as it is written: `HISTORY_PER_KEY` per key, and past
 * `HISTORY_TOTAL_MAX` characters overall the oldest snapshots across every
 * key go first. Pure, for the test.
 */
export function serializeDraftHistory(map: Record<string, DraftSnapshot[]>): string {
  const all: { k: string; s: DraftSnapshot }[] = [];
  for (const [k, ring] of Object.entries(map)) for (const s of ring.slice(0, HISTORY_PER_KEY)) all.push({ k, s });
  // Newest first overall; the budget is spent from the newest down.
  all.sort((a, b) => (a.s.at < b.s.at ? 1 : a.s.at > b.s.at ? -1 : 0));
  let budget = HISTORY_TOTAL_MAX;
  const out: Record<string, DraftSnapshot[]> = {};
  for (const { k, s } of all) {
    if (s.text.length > budget) continue;
    budget -= s.text.length;
    (out[k] ??= []).push({ text: s.text, at: s.at });
  }
  return JSON.stringify(out);
}

export function saveDraftHistory(
  map: Record<string, DraftSnapshot[]>,
  storage: Pick<Storage, "setItem"> = localStorage,
): void {
  try {
    storage.setItem(HISTORY_KEY, serializeDraftHistory(map));
  } catch {
    // best-effort
  }
}

export const draftHistory: Record<string, DraftSnapshot[]> = $state(
  typeof localStorage === "undefined" ? {} : loadDraftHistory(),
);

let historyTimer: ReturnType<typeof setTimeout> | null = null;

function scheduleHistory(): void {
  if (historyTimer !== null) clearTimeout(historyTimer);
  historyTimer = setTimeout(flushDraftHistory, SAVE_DELAY_MS);
}

/** Write the history now. On the debounce and when the page goes away. */
export function flushDraftHistory(): void {
  if (historyTimer !== null) clearTimeout(historyTimer);
  historyTimer = null;
  if (typeof localStorage === "undefined") return;
  saveDraftHistory(draftHistory);
}

if (typeof window !== "undefined") {
  window.addEventListener("pagehide", flushDraftHistory);
}

/** A key's ring, newest first; empty when none. Never inserts. */
export function historyFor(key: string): DraftSnapshot[] {
  return draftHistory[key] ?? [];
}

/**
 * How many characters of `before` survive in `after` at its two ends:
 * the common prefix plus the common suffix, never more than either
 * length. A keystroke anywhere keeps all but one; a select-all paste
 * keeps none.
 */
export function retained(before: string, after: string): number {
  const max = Math.min(before.length, after.length);
  let p = 0;
  while (p < max && before[p] === after[p]) p++;
  let s = 0;
  while (s < max - p && before[before.length - 1 - s] === after[after.length - 1 - s]) s++;
  return p + s;
}

/**
 * A text into the key's ring, newest first — when it is long enough and
 * not what the ring already has on top (a queue followed by a clear
 * offers the same words twice). Ten per key. `min` is lowered to 1 by a
 * rewind that replaces typed text (backlog 247): he was told it is there.
 */
export function recordDraft(
  key: string,
  text: string,
  at: string = new Date().toISOString(),
  min: number = HISTORY_MIN_CHARS,
): void {
  if (text.length < Math.max(1, min)) return;
  const ring = (draftHistory[key] ??= []);
  if (ring.some((s) => s.text === text)) return;
  ring.unshift({ text, at });
  if (ring.length > HISTORY_PER_KEY) ring.length = HISTORY_PER_KEY;
  scheduleHistory();
}

/**
 * A text to the top of the key's ring whatever its length (item 724): a
 * rewound message, or what a pick of it put out of the box. One already in
 * the ring moves to the top rather than standing there twice.
 */
export function bumpDraft(key: string, text: string, at: string = new Date().toISOString()): void {
  if (!text) return;
  const ring = draftHistory[key];
  const i = ring ? ring.findIndex((s) => s.text === text) : -1;
  if (ring && i >= 0) {
    ring.splice(i, 1);
    ring.unshift({ text, at });
    scheduleHistory();
    return;
  }
  recordDraft(key, text, at, 1);
}

/**
 * A snapshot back into the box, in front of anything typed there (the
 * take-back's rule): nothing on either side is lost. The ring keeps it —
 * a restore is not a use.
 */
export function restoreDraft(key: string, index: number): DraftSnapshot | null {
  const s = historyFor(key)[index];
  if (!s) return null;
  const d = draftFor(key);
  d.text = d.text ? `${s.text}\n${d.text}` : s.text;
  schedule();
  return s;
}

/** The pending chat's ring follows its draft to the chat it made. */
function moveHistory(from: string, to: string): void {
  const src = draftHistory[from];
  if (!src) return;
  const dst = (draftHistory[to] ??= []);
  for (const s of src) if (!dst.some((x) => x.text === s.text)) dst.push(s);
  dst.sort((a, b) => (a.at < b.at ? 1 : a.at > b.at ? -1 : 0));
  if (dst.length > HISTORY_PER_KEY) dst.length = HISTORY_PER_KEY;
  delete draftHistory[from];
  scheduleHistory();
}

// ---- the in-place edit, per chat (backlog 137) ------------------------------

/** An open editor as the transcript holds it: the reducer's state and the
 *  cache line as it read when the editor opened. */
export interface EditStash {
  editing: NonNullable<EditState>;
  line: string;
  /** Each editor box's scroll and caret, in drawing order — the user
   *  turn's one box, or a reply's blocks (backlog 355); absent when none
   *  was recorded. */
  boxes?: (BoxPlace | null)[];
  /** Item 934: the plain edit box's undo history (a `BoxHistory`), so ⌘Z
   *  still undoes when the editor comes back. Opaque here. */
  hist?: unknown;
}

const edits = new Map<string, EditStash>();

/** Keep a chat's open edit; `null` forgets it (a cancel, a save). */
export function stashEdit(key: string, entry: EditStash | null): void {
  if (entry) edits.set(key, entry);
  else edits.delete(key);
}

/** A chat's open edit, if one is held. Left in place: the transcript
 *  forgets it through `stashEdit(key, null)` when the edit ends. */
export function takeEdit(key: string): EditStash | null {
  return edits.get(key) ?? null;
}

/** Whether a chat has an edit open somewhere — held here or, when the
 *  transcript is mounted on it, in the transcript (which stashes on the
 *  way out). For the tests. */
export function hasEdit(key: string): boolean {
  return edits.has(key);
}

/**
 * Where a chat's open edit box keeps its chips (item 336): a drafts-store
 * key of its own, so the composer's attach code (`acceptFiles`) puts them
 * there, a conversion finishing finds them by id, and they outlive a chat
 * switch and an unmount as the editor's words do (~~and a reload~~ —
 * 2026-10-11 w6-review: never written to storage, the editor itself not
 * surviving a reload; `serializeDrafts`). One per chat, as
 * one editor is open per chat; the editor's words stay in `stashEdit`.
 */
export const EDIT_DRAFT_PREFIX = "edit:";
export function editDraftKey(chatKey: string): string {
  return `${EDIT_DRAFT_PREFIX}${chatKey}`;
}

/** Full review 2026-12-16 (mac-ui #2): the compaction ended — the first row it held (the one he sent first while it
 *  was written) moves, whole, to the head of the queue, so the release sends it and nothing a Stop or a wrap-up was
 *  holding ahead of it. Its id, or null when no row was marked. Call before `releaseCompactWaits`. */
export function frontCompactWait(key: string): number | null {
  const d = drafts[key];
  if (!d) return null;
  const i = d.queue.findIndex((q) => q.compactWait);
  if (i < 0) return null;
  const [q] = d.queue.splice(i, 1);
  d.queue.unshift(q!);
  schedule();
  return q!.id;
}

/** Item 1299: the compaction ended — every row it held is an ordinary held message again (the line goes). True when
 *  any row was marked, so the caller sends the head. */
export function releaseCompactWaits(key: string): boolean {
  const d = drafts[key];
  if (!d) return false;
  let any = false;
  for (const q of d.queue) {
    if (q.compactWait) {
      delete q.compactWait;
      any = true;
    }
  }
  if (any) schedule();
  return any;
}
