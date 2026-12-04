// Moved out of state.svelte.ts by item 641 (pure move; state.svelte.ts re-exports every name it exported).
import * as api from "../api";
import { offReason } from "../engineCaps";
import { noteRewound } from "../handoff.svelte";
import { bumpDraft, nextAttachmentId, readDraft, recordDraft, restoreComments, setDraftAttachments, setDraftText, withdrawComments } from "../drafts.svelte";
import { sentComments } from "../sentComments";
import type { PassageComment } from "../passageComments";
import { indexOfAim } from "../aim";
import { dismissRewoundOffer, keepIn, keepsBox, offerRewound, requestComposerFocus, rewoundMessage, swapIn, untouched, type BoxSwap } from "../rewindDraft.svelte";
import { rewoundWrites, setAsideFiles } from "../rewoundFiles";
import { canonOf, commitsMade, mergeRestored, notRestorable, pathsToResolve, planParts, restoreRewoundFiles, restoredSummary, rewindFiles, shown, splitParts, tickedAtFirst, type Canon, type Plan, type RestoreFile, type RestorePart, type RewindRestore } from "../rewindRestore";
import type { Attachment, SessionEvent } from "../types";
import { chatScope, pushUndo, undoToast, contextUsed } from "./edits.svelte";
import { openChatKey } from "./queue.svelte";
import { adoptOpen } from "./sessions.svelte";
import { app, addToast, liveFlags } from "../state.svelte";

/** Item 1087: what a rewind does about the files its turns changed.
 *  `files: true` restores them with the messages (the default answer of
 *  the confirm); `asked` marks an answer he gave in the confirm, so
 *  "Messages only" is not followed by a card asking again. */
export type RewindChoice =
  | { files: false; asked?: boolean; plan?: Plan }
  | { files: true; restore: RewindRestore; ticked: (f: RestoreFile) => boolean };

/** The confirm a rewind opens when its turns changed files (item 1087),
 *  drawn by `RewindDialog.svelte`. */
export interface RewindConfirm {
  session: string;
  restore: RewindRestore;
  /** Named by the turns' tools, in no snapshot: cannot be put back. */
  unrestorable: string[];
  /** "2 commits (a → b)": made by the turns, not undone by a restore. */
  commits: string[];
  /** Item 1103: the plan, kept when nothing can be restored, so the card
   *  after the rewind (item 259's set-aside) does not read the folder again. */
  plan?: Plan;
  resolve: (choice: RewindChoice | null) => void;
}

/** How long a rewind waits to learn what its turns changed before it
 *  goes ahead with the messages alone (the card then offers the files). */
export const PLAN_WAIT_MS = 2500;

/** A `rewindChoice` is waiting for its plan: a second one is refused. */
let choosing = false;

/** A plan `rewindChoice` stopped waiting for, still being read. */
let slowPlan: { chat: string; to: number; reading: Promise<Plan> } | null = null;

/** Whether the live turns from `to` on ran any tool: only then can they
 *  have changed a file, and only then is the folder read (item 1087). */
function ranTools(to: number): boolean {
  const live = liveFlags(app.events);
  for (let i = to; i < app.events.length; i++) {
    const e = app.events[i];
    if (live[i] && e.event === "assistant_message" && e.blocks.some((b) => b.type === "tool_use")) return true;
  }
  return false;
}

/** A restore card from a plan, or null when it has nothing to restore. */
function restoreFrom(plan: Plan, chat: string, workspace: string | null, written: import("../rewoundFiles").RewoundWrite[], canon?: Canon): RewindRestore | null {
  const got = planParts(plan, workspace, written, canon);
  if (!got || got.files.length === 0) return null;
  const first = got.parts[0];
  return { session: chat, chat, ...first, parts: got.parts, files: got.files, done: null, undo: null, busy: false };
}

/**
 * Item 1087: ask what a rewind to `to` does with the files its turns
 * changed. Resolves at once with "messages only" when there is nothing to
 * ask (no tool ran, no snapshot, nothing changed, or the folder took over
 * `PLAN_WAIT_MS` to read — the card after the rewind then offers the
 * files, as before); otherwise opens the confirm and resolves with his
 * answer, or `null` when he cancelled (nothing is rewound).
 *
 * A rewind from the phone (`aim` a send time) is never asked here: the
 * confirm would open on a Mac nobody is at. It rewinds the messages, and
 * this window's card offers the files.
 */
export async function rewindChoice(to: number, aim: boolean | string = false): Promise<RewindChoice | null> {
  const none: RewindChoice = { files: false };
  if (app.busy || typeof aim === "string") return none;
  // Item 1121: a ChatGPT chat's rewind restores the conversation only — no
  // confirm, no files card after it (`asked`); the undo toast says so.
  if (offReason(app.connection?.engine, "rewindFiles")) return { files: false, asked: true };
  // A confirm already stands, or one is being prepared (item 1087 review:
  // a second click in the wait opened a second confirm): its answer is
  // the one rewind under way.
  if (app.rewindConfirm || choosing) return null;
  const chat = app.activeSessionId;
  const workspace = app.connection?.workspace ?? null;
  if (!chat || !workspace || !ranTools(to)) return none;
  const written = rewoundWrites(app.events, liveFlags(app.events), to);
  let plan: Plan | null = null;
  // Kept for the card after the rewind when it outlasts the wait, so a
  // slow folder is read once, not twice.
  const reading = rewindFiles(workspace, chat, to);
  slowPlan = { chat, to, reading };
  reading.catch(() => {});
  choosing = true;
  try {
    plan = await Promise.race([reading, new Promise<null>((r) => setTimeout(() => r(null), PLAN_WAIT_MS))]);
  } catch {
    slowPlan = null;
    return none;
  } finally {
    choosing = false;
  }
  if (plan) slowPlan = null;
  // He opened another chat while the folder was read: `to` is this
  // chat's index, so nothing is rewound.
  if (app.activeSessionId !== chat) return null;
  if (!plan || app.busy) return none;
  // Item 1102: paths compared with symlinks resolved.
  const canon = await canonOf(pathsToResolve(plan, workspace, written));
  if (app.activeSessionId !== chat || app.busy) return none;
  const restore = restoreFrom(plan, chat, workspace, written, canon);
  // Item 1103: no snapshot holds what the turns' tools wrote (a git-ignored
  // folder, a folder with no snapshot): the confirm still stands, with
  // nothing to tick — it names what cannot be put back, and its only answer
  // is "Messages only". Before, the rewind went at once and the card after
  // it contradicted itself.
  const cannot = restore ? [] : notRestorable([], [], workspace, written, canon);
  if (!restore && cannot.length === 0) return { files: false, plan };
  const shell: RewindRestore =
    restore ?? { session: chat, chat, root: plan.root ?? workspace, start: "", end: "", now: "", parts: [], files: [], done: null, undo: null, busy: false };
  return new Promise((resolve) => {
    app.rewindConfirm = {
      session: chat,
      restore: shell,
      unrestorable: restore ? notRestorable(restore.parts ?? [], restore.files, workspace, written, canon) : cannot,
      commits: commitsMade(plan),
      ...(restore ? {} : { plan }),
      resolve,
    };
  });
}

/** The confirm's answer (item 1087): "files" with the files he left
 *  ticked, "messages", or null for Cancel. */
export function answerRewindConfirm(answer: "files" | "messages" | null, ticks: Record<string, boolean> = {}): void {
  const c = app.rewindConfirm;
  if (!c) return;
  app.rewindConfirm = null;
  // The chat on screen is no longer the one asked about: nothing happens.
  if (answer === null || app.activeSessionId !== c.session) return c.resolve(null);
  // Item 1103: nothing a snapshot holds — the rewind goes, and item 259's
  // card after it still offers to set the files aside.
  if (c.plan) return answer === "files" || answer === "messages" ? c.resolve({ files: false, plan: c.plan }) : c.resolve(null);
  if (answer === "messages") return c.resolve({ files: false, asked: true });
  const ticked = (f: RestoreFile) => ticks[shown(f)] ?? tickedAtFirst(f);
  // Every file unticked: the messages alone.
  if (!c.restore.files.some(ticked)) return c.resolve({ files: false, asked: true });
  c.resolve({ files: true, restore: c.restore, ticked });
}

/**
 * Rewind to the turn at log index `to`.
 *
 * Refused mid-turn: the running turn holds the session and would record its
 * reply after the rewind landed, stitching the turn being undone onto the
 * history it was removed from.
 *
 * Item 1087: when the turns changed files it asks first (`rewindChoice`)
 * unless the caller already did and passes the answer — the transcript
 * does, so its motion starts after the answer.
 */
export async function rewindTo(to: number, aim: boolean | string = false, choice?: RewindChoice | null): Promise<void> {
  if (app.busy) return;
  // Item 1121: a ChatGPT chat rewinds its log as any chat does (the Codex
  // thread follows the log at the next turn); its files are not offered.
  if (choice === undefined) choice = await rewindChoice(to, aim);
  if (choice === null || app.busy) return;
  const chosen: RewindChoice = choice;
  // From the window's own transcript, the message's send time rides with
  // its place, as `sendEdit`'s does (backlog 361; wave 8b review): the
  // backend rewinds to the message meant, or refuses. The phone's index is
  // its own list's: since backlog 364 it sends the send time from that
  // list (a string here); a phone that sends none goes bare, as before.
  const meant = aim === true ? app.events[to] : undefined;
  const at = typeof aim === "string" ? aim : meant?.event === "user_message" ? meant.at : undefined;
  const call = () => (at ? api.rewind(to, at) : api.rewind(to));
  // 364 review: the phone's `to` is its own list's; what follows is read
  // where its aimed rewind lands in this window's list, and nothing is
  // offered when this list does not have that message.
  const here = typeof aim === "string" ? indexOfAim(app.events, { at: aim }, to) : to;
  // His message at `to`, read before the rewind supersedes it (backlog 247).
  const back = here === null ? null : withComments(rewoundMessage(app.events, here, nextAttachmentId));
  // What the removed turns wrote, read before the rewind supersedes them
  // (item 259): offered to be set aside, since the next run reads them.
  const written = here === null ? [] : rewoundWrites(app.events, liveFlags(app.events), here);
  // 535f (534-1): the chat's box and stack, named before the round trip.
  const key = openChatKey();
  const scope = chatScope();
  try {
    if (!(await adoptOpen(call))) {
      // He opened another chat meanwhile: the rewind is on disk in this
      // one; its message goes back in its own box, and nothing here (the
      // view, the size, the files card, the undo) is the chat now open.
      // Item 724: no popover in a box he is not looking at; a toast says
      // where the message went when that box kept his draft.
      if (back && fillBox(key, back, false).kept && back.text.trim()) addToast("Rewound — the message is in that chat's drafts");
      return;
    }
    app.error = null;
  } catch (e) {
    app.error = String(e);
    return;
  }
  // Item 390: fewer turns, less context — the hand-off notice reads it now.
  const refill = () => noteRewound(app.activeSessionId, contextUsed(), app.connection?.contextLimit ?? null);
  refill();
  app.rewoundWrites =
    written.length > 0
      ? {
          session: app.activeSessionId,
          workspace: app.connection?.workspace ?? null,
          files: written,
          done: null,
        }
      : null;
  app.rewindRestore = null;
  // Item 765: the files the rewound turns changed, from their snapshots.
  // Where there are none (turns from before them), the item-259 card
  // stands and says why.
  const gen = ++restoreGen;
  // Item 1087 review: this rewind's own restore card, so its undo puts back
  // these files even after a later rewind replaced or cleared the card.
  let mine: RewindRestore | null = null;
  if (chosen.files) {
    // Item 1087: he chose "messages and files" — the files go back now,
    // and the card says what was done, with its Undo.
    app.rewoundWrites = null;
    app.rewindRestore = { ...chosen.restore, done: null, undo: null, undoMore: [], busy: false };
    mine = app.rewindRestore;
    await restoreRewound(chosen.ticked);
  } else if (chosen.asked) {
    // "Messages only" was his answer: no card asks again.
    app.rewoundWrites = null;
  } else if (here !== null) void offerRestore(here, written, gen, chosen.plan);
  let swap = back ? fillBox(key, back) : null;
  // The inverse lifts the marker this call landed — and, after a redo,
  // the marker *that* call lands, which is why the index is a variable.
  let marker = lastMarker("rewind");
  const handle = pushUndo(scope, {
    label: "rewind",
    undo: async () => {
      if (!(await adoptOpen(() => api.unrewind(marker)))) return;
      // Item 1087: the files went back with the messages, so they come
      // back with them (anything changed since the restore stays).
      if (chosen.files && mine?.undo) await undoRestore(mine);
      // A restore plan still on its way is for turns that are back now.
      restoreGen++;
      refill();
      // Item 724: the message is back in the thread; its offer goes.
      dismissRewoundOffer(key);
      // The turn is back; its files were left alone unless he set them
      // aside, and then the card says where they went.
      if (app.rewoundWrites && app.rewoundWrites.done === null) app.rewoundWrites = null;
      if (app.rewindRestore && app.rewindRestore.done === null) app.rewindRestore = null;
      // The box gets back what it held — unless he changed the message
      // since, which then stays (never-lose-work).
      if (swap && untouched(readDraft(key), swap)) {
        setDraftText(key, swap.before.text);
        setDraftAttachments(key, swap.before.attachments);
        // Item 892: the comment chips the rewind put back go with it.
        withdrawComments(key, swap.commentIds ?? []);
      }
    },
    redo: async () => {
      if (!(await adoptOpen(call))) return;
      refill();
      marker = lastMarker("rewind");
      if (back) swap = fillBox(key, back);
      // Item 1087: redone as it was done — the files too.
      if (chosen.files) {
        app.rewoundWrites = null;
        app.rewindRestore = { ...chosen.restore, done: null, undo: null, undoMore: [], busy: false };
        mine = app.rewindRestore;
        await restoreRewound(chosen.ticked);
      }
    },
  });
  const filesOff = offReason(app.connection?.engine, "rewindFiles");
  const filesToo = chosen.files && app.rewindRestore?.done ? " · files restored" : filesOff ? `. ${filesOff}` : "";
  undoToast(
    (!back
      ? "Rewound to here"
      : swap?.kept
        ? back.text.trim()
          ? "Rewound — your draft stayed; the message is in drafts, above the box"
          : back.comments.length > 0
            ? "Rewound — your draft stayed; the message's comments joined it"
            : "Rewound — your draft stayed; the message's files joined it"
        : "Rewound — your message is back in the box") + filesToo,
    handle,
  );
}

/**
 * Set aside the rewound turn's files he ticked (item 259): moved into a
 * dated folder outside the project, never deleted. The card then names
 * the folder and anything that could not move.
 */
export async function setAsideRewound(paths: string[]): Promise<void> {
  const w = app.rewoundWrites;
  if (!w || paths.length === 0) return;
  try {
    const out = await setAsideFiles(w.session, w.workspace, paths);
    const skipped = out.skipped.map((s) => `${s.path}: ${s.why}`);
    w.done = out.folder
      ? `Moved ${out.moved.length} to ${out.folder}${skipped.length ? ` · not moved: ${skipped.join("; ")}` : ""}`
      : `Nothing moved${skipped.length ? `: ${skipped.join("; ")}` : ""}`;
  } catch (e) {
    addToast(`Could not set the files aside: ${String(e)}`);
  }
}

/** Item 765: each rewind, and each undo of one, bumps this; a plan that
 *  comes back after another bump is for a rewind no longer standing. */
let restoreGen = 0;

/** Item 765: read the rewound turns' snapshots and offer the restore. */
async function offerRestore(to: number, written: import("../rewoundFiles").RewoundWrite[], gen: number, known?: Plan): Promise<void> {
  const chat = app.activeSessionId;
  const workspace = app.connection?.workspace ?? null;
  if (!chat || !workspace) return;
  let plan;
  try {
    const slow = slowPlan && slowPlan.chat === chat && slowPlan.to === to ? slowPlan.reading : null;
    slowPlan = null;
    plan = known ?? (await (slow ?? rewindFiles(workspace, chat, to)));
  } catch {
    return;
  }
  if (app.activeSessionId !== chat || gen !== restoreGen) return;
  const card = restoreFrom(plan, chat, workspace, written, await canonOf(pathsToResolve(plan, workspace, written)));
  if (app.activeSessionId !== chat || gen !== restoreGen) return;
  if (card) {
    // This card replaces item 259's: a restore covers what setting aside did.
    app.rewoundWrites = null;
    app.rewindRestore = card;
  } else if (app.rewoundWrites && app.rewoundWrites.session === chat && plan.note && plan.files.length === 0) {
    // Item 1103: the card above this note says the turn wrote files, so a
    // plan's "changed no files" would contradict it: say what is true.
    app.rewoundWrites.note =
      app.rewoundWrites.files.length > 0 && /changed no files/i.test(plan.note)
        ? "No snapshot holds these files (a git-ignored folder, another folder, or over 50 MB), so they cannot be put back here."
        : plan.note;
  }
}

/** Item 765: put the ticked files back as they were before the rewound
 *  turns; files they made move aside. The card then says what happened,
 *  with an Undo. */
export async function restoreRewound(ticked: (f: RestoreFile) => boolean): Promise<void> {
  const r = app.rewindRestore;
  if (!r || r.busy || r.done !== null) return;
  // Item 1087: one call per repository (the folder's, then any nested in
  // it); a file changed since goes only when he ticked it.
  const parts: RestorePart[] = r.parts ?? [{ root: r.root, start: r.start, end: r.end, now: r.now }];
  const calls = splitParts(r.files, ticked);
  if (calls.length === 0) return;
  r.busy = true;
  try {
    const outs = [];
    const roots = [];
    const undos: { root: string; from: string; guard: string; paths: string[] }[] = [];
    for (const c of calls) {
      const part = parts[c.part];
      if (!part) continue;
      const out = await restoreRewoundFiles(r.chat, part.root, part.start, part.end, c.paths, c.added, c.overwrite);
      outs.push(out);
      roots.push(part.root);
      const { undoPaths } = restoredSummary(part.root, out);
      // The undo writes back the folder as the restore found it.
      if (out.after && undoPaths.length) undos.push({ root: part.root, from: out.before ?? part.now, guard: out.after, paths: undoPaths });
    }
    r.done = restoredSummary(r.root, mergeRestored([r.root, ...roots.filter((x) => x !== r.root)], reorder(r.root, roots, outs))).text;
    const first = undos.find((u) => u.root === r.root) ?? null;
    r.undo = first ? { from: first.from, guard: first.guard, paths: first.paths } : undos.length ? { from: "", guard: "", paths: [] } : null;
    r.undoMore = undos.filter((u) => u.root !== r.root);
  } catch (e) {
    addToast(`Could not restore the files: ${String(e)}`);
  } finally {
    r.busy = false;
  }
}

/** Item 765: put the files back as they were just before the restore;
 *  anything changed since the restore is left alone. */
export async function undoRestore(card?: RewindRestore | null): Promise<void> {
  // The card on screen, or (item 1087 review) the rewind's own when its
  // undo runs after another rewind replaced it.
  const r = card ?? app.rewindRestore;
  if (!r?.undo || r.busy) return;
  r.busy = true;
  try {
    const all = [...(r.undo.paths.length ? [{ root: r.root, ...r.undo }] : []), ...(r.undoMore ?? [])];
    const outs = [];
    for (const u of all) outs.push(await restoreRewoundFiles(r.chat, u.root, u.from, u.guard, u.paths, []));
    const out = mergeRestored([r.root, ...all.map((u) => u.root).filter((x) => x !== r.root)], reorder(r.root, all.map((u) => u.root), outs));
    const left = [...out.skipped, ...out.aside.skipped].map((s) => `${s.path}: ${s.why}`);
    const back = out.restored.length + out.aside.moved.length;
    r.done = `Restore undone: ${back === 1 ? "1 file" : `${back} files`} as they were before it${out.aside.folder ? ` (brought-back files moved to ${out.aside.folder})` : ""}${left.length ? ` · left alone: ${left.join("; ")}` : ""}`;
    r.undo = null;
    r.undoMore = [];
  } catch (e) {
    addToast(`Could not undo the restore: ${String(e)}`);
  } finally {
    r.busy = false;
  }
}

/** `mergeRestored` wants the chat's own folder first. */
function reorder<T>(top: string, roots: string[], outs: T[]): T[] {
  const i = roots.indexOf(top);
  return i <= 0 ? outs : [outs[i], ...outs.filter((_, j) => j !== i)];
}

/** Item 765: keep the files as the rewound turns left them. */
export function keepRewindFiles(): void {
  app.rewindRestore = null;
}

/** Leave the rewound turn's files where they are (item 259). */
export function keepRewound(): void {
  app.rewoundWrites = null;
}

/** A rewound message into the box (backlog 247, blocker 581): what was
 *  half-typed goes to the top of the draft history, with a toast saying
 *  so; its chips stay after the message's own. */
function fillBox(key: string, back: Back, offer = true): BoxSwap & { commentIds?: number[] } {
  const box = readDraft(key);
  // Item 892: its comments come back as chips, before any in the box —
  // into the box in both cases, as its file chips do (724's rule).
  const commentIds = restoreComments(key, back.comments);
  // Item 724: a draft in the box stays there; the message goes to the
  // drafts, offered alone above the drafts button, and its chips join his.
  if (keepsBox(box)) {
    const kept = keepIn(box, back);
    if (back.attachments.length > 0) setDraftAttachments(key, kept.after.attachments);
    if (back.text.trim()) {
      bumpDraft(key, back.text);
      if (offer) offerRewound(key, back.text);
    }
    return { ...kept, commentIds };
  }
  const swap = swapIn(box, back);
  if (swap.stashed) {
    recordDraft(key, swap.before.text, undefined, 1);
    addToast("Your half-typed message is in drafts, under the box");
  }
  setDraftText(key, swap.after.text);
  setDraftAttachments(key, swap.after.attachments);
  requestComposerFocus();
  return { ...swap, commentIds };
}

/** A rewound message as the box takes it back (item 892). */
type Back = { text: string; attachments: Attachment[]; comments: PassageComment[] };

/** Item 892: a message sent with passage comments comes back as what he
 *  typed plus its comments (`sentComments.ts`); any other as it reads. */
function withComments(m: { text: string; attachments: Attachment[] } | null): Back | null {
  if (!m) return null;
  const sc = sentComments(m.text);
  return sc ? { text: sc.typed, attachments: m.attachments, comments: sc.comments } : { ...m, comments: [] };
}

/** The log index of the newest event of `kind` — the marker an operation
 *  just recorded, for its inverse to name. */
function lastMarker(kind: SessionEvent["event"]): number {
  for (let i = app.events.length - 1; i >= 0; i--) {
    if (app.events[i].event === kind) return i;
  }
  return -1;
}
