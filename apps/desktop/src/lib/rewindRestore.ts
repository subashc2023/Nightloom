/**
 * Rewind's "restore files too" (nightshift item 765, the 762 survey's
 * draft 2). Each agent turn's start and end are saved as hidden git
 * snapshots of the chat's folder (`turn_snapshot.rs`); after a rewind the
 * transcript's card lists what the rewound turns changed and offers
 * Restore or Keep. A restore writes each ticked file back as it was before
 * the first rewound turn, moves a file the turns made aside (item 259's
 * dated folder, never deleted), and leaves alone any file changed since
 * the last rewound turn ended. Its Undo puts the files back as they were
 * just before the restore.
 *
 * Without a snapshot of the turn, the item-259 card stands as before and
 * says why files cannot be restored.
 *
 * Item 1087: the restore is the default. A rewind whose turns changed files
 * asks first (`RewindDialog.svelte`): "Rewind messages and files" (the
 * primary answer) or "Messages only". A folder outside git is snapshotted
 * in Nightloom's own store, and a repository nested in the folder in its
 * own `.git` — each is a `RestorePart` here. A file changed after the turn
 * is never written over unless he ticks it, and then a copy of it is kept.
 */
import { invoke } from "@tauri-apps/api/core";
import type { RewoundWrite } from "./rewoundFiles";

export interface Plan {
  git: boolean;
  root: string | null;
  start: string | null;
  end: string | null;
  now: string | null;
  files: { path: string; how: "added" | "modified" | "deleted"; since: boolean }[];
  note: string | null;
  /** Item 1087: his HEAD moved while the turns ran — they committed. */
  moved?: HeadMove | null;
  /** Item 1087: the same plan for each repository nested in the folder
   *  that the turns changed; its files are relative to its own root. */
  nested?: Plan[];
}

export interface HeadMove {
  from: string;
  to: string;
  commits: number | null;
}

/** One repository a restore writes in (item 1087): the chat's folder
 *  (part 0), or a repository nested in it. */
export interface RestorePart {
  root: string;
  start: string;
  end: string;
  now: string;
}

export interface RestoreFile {
  /** Relative to its part's root. */
  path: string;
  how: "added" | "modified" | "deleted";
  /** Changed again after the turn ended: left alone unless he ticks it
   *  (item 1087), and then a copy of it as it is now is kept. */
  since: boolean;
  /** Named by one of the rewound turns' own file tools. */
  named: boolean;
  /** Item 1087: which of the card's parts it is in (absent: the first). */
  part?: number;
  /** Item 1087: its path as shown and ticked — relative to the chat's
   *  folder's top, so a nested repository's file reads `.agents/x.md`
   *  (absent: `path`). */
  show?: string;
}

/** A file's name on the card and its tick's key. */
export const shown = (f: RestoreFile): string => f.show ?? f.path;

/** The card after a rewind whose turns' snapshots exist. */
export interface RewindRestore {
  session: string | null;
  chat: string;
  root: string;
  start: string;
  end: string;
  now: string;
  /** Item 1087: every repository the files are in; the first is
   *  `root`/`start`/`end`/`now` above (absent: only that one). */
  parts?: RestorePart[];
  files: RestoreFile[];
  /** What the restore did, once he chose; "kept" when he kept them. */
  done: string | null;
  /** The restore's undo, while it can be offered. */
  undo: { from: string; guard: string; paths: string[] } | null;
  /** Item 1087: the undo for the nested repositories' files. */
  undoMore?: { root: string; from: string; guard: string; paths: string[] }[];
  busy: boolean;
  /** Item 1153: what the restore put back, and what it moved to the trash. */
  counts?: { put: number; trashed: number };
  /** Item 1153: restored at once by the rewind, never drawn as a card. */
  auto?: boolean;
}

export interface Restored {
  restored: string[];
  aside: { folder: string | null; moved: { from: string; to: string }[]; skipped: { path: string; why: string }[] };
  skipped: { path: string; why: string }[];
  after: string | null;
  /** Item 1087: the folder just before the restore — its undo's source. */
  before?: string | null;
  /** Item 1087: copies kept of files changed since that he overwrote. */
  kept?: { from: string; to: string }[];
}

export function rewindFiles(workspace: string, chat: string, to: number): Promise<Plan> {
  return invoke("rewind_files", { workspace, chat, to });
}

export function restoreRewoundFiles(
  chat: string | null,
  root: string,
  from: string,
  guard: string,
  paths: string[],
  added: string[],
  overwrite: string[] = [],
): Promise<Restored> {
  // Item 1087: `overwrite` rides only when he ticked a file changed since.
  return invoke("restore_rewound_files", overwrite.length > 0 ? { chat, root, from, guard, paths, added, overwrite } : { chat, root, from, guard, paths, added });
}

const join = (a: string, b: string) => (b.startsWith("/") ? b : `${a.replace(/\/+$/, "")}/${b.replace(/^\.\//, "")}`);

/** Item 1102: a path with its symlinks resolved (identity when unknown). */
export type Canon = (p: string) => string;
const same: Canon = (p) => p;

/** Item 1102: the paths `abs` resolve to, read by the Rust side
 *  (`canonical_paths`); a map that answers `Canon`. Any failure (no backend,
 *  a short answer) leaves a path as written. */
export async function canonOf(paths: string[]): Promise<Canon> {
  const uniq = [...new Set(paths.filter(Boolean))];
  if (uniq.length === 0) return same;
  try {
    const got = await invoke<string[] | null>("canonical_paths", { paths: uniq });
    if (!Array.isArray(got) || got.length !== uniq.length) return same;
    const map = new Map(uniq.map((p, i) => [p, typeof got[i] === "string" && got[i] ? got[i] : p]));
    // A path not asked about (a snapshot file) is resolved through the
    // longest asked folder it sits under.
    return (p) => {
      const hit = map.get(p);
      if (hit !== undefined) return hit;
      let best = "";
      for (const k of map.keys()) if (p.startsWith(`${k}/`) && k.length > best.length) best = k;
      return best ? `${map.get(best)}${p.slice(best.length)}` : p;
    };
  } catch {
    return same;
  }
}

/** Item 1102: every absolute path `plan` (and the folder) and the rewound
 *  turns' writes name, for `canonOf` to resolve once. */
export function pathsToResolve(plan: Plan, workspace: string | null, written: RewoundWrite[]): string[] {
  // Nothing the tools wrote: nothing to compare, nothing to ask the backend.
  const wrote = written.filter((w) => w.how !== "shell").map((w) => join(workspace ?? plan.root ?? "", w.path));
  if (wrote.length === 0) return [];
  const out: string[] = [];
  for (const p of [plan, ...(plan.nested ?? [])]) if (p.root) out.push(p.root.replace(/\/+$/, ""));
  return [...out, ...wrote];
}

/** Whether `a` and `b` are one path, as written or with symlinks resolved. */
const sameFile = (canon: Canon, a: string, b: string): boolean => a === b || canon(a) === canon(b);

/** The card's files from a plan, each marked when the rewound turns' own
 *  tools named it (a file only a shell command, a helper or another chat
 *  changed is listed as such). */
export function restoreFiles(plan: Plan, workspace: string | null, written: RewoundWrite[], canon: Canon = same): RestoreFile[] {
  const named = written.filter((w) => w.how !== "shell").map((w) => join(workspace ?? plan.root ?? "", w.path));
  return plan.files.map((f) => ({ ...f, named: named.some((n) => sameFile(canon, n, join(plan.root ?? "", f.path))) }));
}

/** Item 1087: a plan's repositories that can be restored, the chat's
 *  folder first, and their files in one list (`part`, `show`). `null` when
 *  the folder itself has no snapshot of the turn. */
export function planParts(plan: Plan, workspace: string | null, written: RewoundWrite[], canon: Canon = same): { parts: RestorePart[]; files: RestoreFile[] } | null {
  if (!plan.root || !plan.start || !plan.end || !plan.now) return null;
  const top = plan.root.replace(/\/+$/, "");
  const parts: RestorePart[] = [{ root: plan.root, start: plan.start, end: plan.end, now: plan.now }];
  const files: RestoreFile[] = restoreFiles(plan, workspace, written, canon);
  for (const n of plan.nested ?? []) {
    if (!n.root || !n.start || !n.end || !n.now || n.files.length === 0) continue;
    const part = parts.length;
    parts.push({ root: n.root, start: n.start, end: n.end, now: n.now });
    const under = n.root.startsWith(`${top}/`) ? n.root.slice(top.length + 1) : n.root;
    for (const f of restoreFiles(n, n.root, written, canon)) files.push({ ...f, part, show: `${under}/${f.path}` });
  }
  return { parts, files };
}

/** Item 1087: what the rewound turns' own tools named that no snapshot
 *  can put back — outside the folder, ignored by git, or over 50 MB.
 *  Shell guesses are left out (a guess is not a claim). */
export function notRestorable(parts: RestorePart[], files: RestoreFile[], workspace: string | null, written: RewoundWrite[], canon: Canon = same): string[] {
  // Item 1102: compared with symlinks resolved — a folder reached through
  // a symlink (/tmp, his PersonalProjects links) is the same folder.
  const have = files.map((f) => join(parts[f.part ?? 0]?.root ?? "", f.path));
  const out: string[] = [];
  for (const w of written) {
    if (w.how === "shell") continue;
    const abs = join(workspace ?? parts[0]?.root ?? "", w.path);
    if (!have.some((h) => sameFile(canon, h, abs)) && !out.includes(w.path)) out.push(w.path);
  }
  return out;
}

/** Item 1087: "2 commits (a1b2c3d → d4e5f6a)" for each repository whose
 *  HEAD the turns moved; a restore does not undo a commit. */
export function commitsMade(plan: Plan): string[] {
  const out: string[] = [];
  const top = (plan.root ?? "").replace(/\/+$/, "");
  for (const p of [plan, ...(plan.nested ?? [])]) {
    const m = p.moved;
    if (!m) continue;
    const n = m.commits === null ? "HEAD moved" : m.commits === 1 ? "1 commit" : `${m.commits} commits`;
    const where = p === plan || !p.root ? "" : ` in ${p.root.startsWith(`${top}/`) ? p.root.slice(top.length + 1) : p.root}`;
    out.push(`${n}${where} (${m.from} → ${m.to})`);
  }
  return out;
}

/** Item 1087: one restore call per repository — what goes back, what the
 *  turns made (moved aside), and which of those he ticked although they
 *  changed since (overwritten only with a copy kept). */
export function splitParts(
  files: RestoreFile[],
  ticked: (f: RestoreFile) => boolean,
): { part: number; paths: string[]; added: string[]; overwrite: string[] }[] {
  const by = new Map<number, { part: number; paths: string[]; added: string[]; overwrite: string[] }>();
  for (const f of files) {
    if (!ticked(f)) continue;
    const part = f.part ?? 0;
    let b = by.get(part);
    if (!b) by.set(part, (b = { part, paths: [], added: [], overwrite: [] }));
    (f.how === "added" ? b.added : b.paths).push(f.path);
    if (f.since) b.overwrite.push(f.path);
  }
  return [...by.values()].sort((a, b) => a.part - b.part);
}

/** Ticked to start with: every file not changed since. */
export const tickedAtFirst = (f: RestoreFile): boolean => !f.since;

/** The restore's two lists: written back, and made by the turns (moved aside). */
export function split(files: RestoreFile[], ticked: (f: RestoreFile) => boolean): { paths: string[]; added: string[] } {
  const chosen = files.filter((f) => !f.since && ticked(f));
  return {
    paths: chosen.filter((f) => f.how !== "added").map((f) => f.path),
    added: chosen.filter((f) => f.how === "added").map((f) => f.path),
  };
}

/** What the card says after a restore, and the paths its undo puts back. */
export function restoredSummary(root: string, out: Restored): { text: string; undoPaths: string[] } {
  const rel = (p: string) => (p.startsWith(`${root}/`) ? p.slice(root.length + 1) : p);
  const moved = out.aside.moved.map((m) => rel(m.from));
  const skipped = [...out.skipped, ...out.aside.skipped].map((s) => `${s.path}: ${s.why}`);
  const parts: string[] = [];
  parts.push(out.restored.length === 1 ? "Restored 1 file" : `Restored ${out.restored.length} files`);
  if (moved.length) parts.push(`moved ${moved.length} the turns made to ${out.aside.folder}`);
  if (out.kept?.length) parts.push(`${out.kept.length === 1 ? "1 changed-since copy" : `${out.kept.length} changed-since copies`} kept in ${out.kept[0].to.replace(/\/overwritten\/.*$/, "/overwritten")}`);
  if (skipped.length) parts.push(`left alone: ${skipped.join("; ")}`);
  return { text: parts.join(" · "), undoPaths: [...out.restored, ...moved] };
}

/** Item 1087: several repositories' restores as one line and one count. */
export function mergeRestored(roots: string[], outs: Restored[]): Restored {
  const top = (roots[0] ?? "").replace(/\/+$/, "");
  const under = (root: string, p: string) => (root === roots[0] || !root.startsWith(`${top}/`) ? p : `${root.slice(top.length + 1)}/${p}`);
  const all: Restored = { restored: [], aside: { folder: null, moved: [], skipped: [] }, skipped: [], after: null, kept: [] };
  outs.forEach((o, i) => {
    const root = roots[i];
    all.restored.push(...o.restored.map((p) => under(root, p)));
    all.aside.folder ??= o.aside.folder;
    all.aside.moved.push(...o.aside.moved);
    all.aside.skipped.push(...o.aside.skipped.map((s) => ({ ...s, path: under(root, s.path) })));
    all.skipped.push(...o.skipped.map((s) => ({ ...s, path: under(root, s.path) })));
    all.kept!.push(...(o.kept ?? []));
  });
  return all;
}

export const HOW_RESTORE: Record<RestoreFile["how"], string> = {
  modified: "edited — goes back",
  deleted: "deleted — comes back",
  added: "made by the turn — moved aside, not deleted",
};
