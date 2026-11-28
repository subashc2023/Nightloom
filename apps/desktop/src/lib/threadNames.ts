/**
 * Item 1037 (blocker 2374, N2): the one-time offer to rename a thread's
 * existing chats as a series — "<Keyword> <N> (<what it did>)". The names
 * are worked out in Rust (`chat_series::rename_offer`); this module keeps
 * what the window remembers per thread (offered, put off, accepted with
 * an undo) and the calls.
 *
 * - Shown once per thread: Accept or Not now settles it; the thread's
 *   menu opens it again at any time.
 * - Accept writes each name only where the chat's title is still the one
 *   shown and still the namer's (a name he typed since is never touched).
 * - Undo writes the old names back on the same terms, from the record kept
 *   here, so it survives a reload.
 */
import { invoke } from "@tauri-apps/api/core";

export type Rename = { id: string; from: string; to: string };
export type Offer = { keyword: string; renames: Rename[] };
export type Retitled = { done: Rename[]; skipped: number };

/** Per thread: put off, or accepted (with what to undo, until undone). */
export type OfferMark = { state: "later" } | { state: "accepted"; undo: Rename[] };

const KEY = "nl.threadRenameOffer.v1";

type Store = Pick<Storage, "getItem" | "setItem">;

function store(): Store | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export function threadKey(project: string | null | undefined, slug: string): string {
  return `${project ?? "-"}/${slug}`;
}

export function readMarks(s: Store | null = store()): Record<string, OfferMark> {
  if (!s) return {};
  try {
    const v = JSON.parse(s.getItem(KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

export function writeMark(key: string, mark: OfferMark | null, s: Store | null = store()): void {
  if (!s) return;
  const all = readMarks(s);
  if (mark) all[key] = mark;
  else delete all[key];
  try {
    s.setItem(KEY, JSON.stringify(all));
  } catch {
    // best effort: the offer shows again next time
  }
}

/** Whether the nudge under a thread's head shows: never settled, and something to rename. */
export function offerDue(mark: OfferMark | undefined, offer: Offer | null): boolean {
  return !mark && !!offer && offer.renames.length > 0;
}

/** The undo of what was written: each rename with its two names swapped. */
export function undoOf(done: Rename[]): Rename[] {
  return done.map((r) => ({ id: r.id, from: r.to, to: r.from }));
}

/** The result line after Accept or Undo. */
export function resultLine(verb: "Renamed" | "Put back", r: Retitled): string {
  const n = r.done.length;
  const base = `${verb} ${n} chat${n === 1 ? "" : "s"}`;
  return r.skipped > 0
    ? `${base}; ${r.skipped} left as ${r.skipped === 1 ? "it was" : "they were"} (renamed since, or running a turn)`
    : base;
}

export function loadOffer(slug: string, keyword?: string | null): Promise<Offer> {
  return invoke("thread_rename_offer", { slug, keyword: keyword ?? null });
}

export function retitle(renames: Rename[]): Promise<Retitled> {
  return invoke("retitle_chats", { renames });
}
