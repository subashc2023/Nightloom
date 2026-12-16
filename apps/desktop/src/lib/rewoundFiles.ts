/**
 * The files a rewound turn wrote (nightshift item 259).
 *
 * A rewind takes a turn out of the conversation but not off the disk: on
 * 2026-09-28 Stuart 9's re-run read the rewound turn's brainstorm notes,
 * its HANDOFF.md and its appends to the memory files as real, and did the
 * wrong thing. So a rewind lists what the turns it removes wrote, read off
 * the log's tool calls before the rewind supersedes them, and offers to set
 * the files it *created* aside — moved to a dated folder, never deleted.
 *
 * What can be known: Write, Edit, MultiEdit and NotebookEdit name their
 * file, and Write's result says whether it created the file or replaced
 * one. A Bash command's writes can only be guessed from its text
 * (`> f`, `>> f`, `tee f`); those are listed as guesses. A subagent's own
 * calls are not in this chat's log and are not listed.
 */
import { invoke } from "@tauri-apps/api/core";
import type { SessionEvent } from "./types";
import { isCommandCall } from "./agentCommands";

/** How a file was written: made by the turn, changed by it, or named by a
 *  shell command that looks like it wrote there. */
export type WriteKind = "created" | "edited" | "shell";

export interface RewoundWrite {
  path: string;
  how: WriteKind;
  /** The tool that wrote it last in the rewound turns. */
  tool: string;
}

/** What the transcript's card shows after a rewind that removed writes. */
export interface RewoundWrites {
  session: string | null;
  workspace: string | null;
  files: RewoundWrite[];
  /** Set once he chose: the folder the files went to, or "kept". */
  done: string | null;
  /** Item 765: why the files cannot be restored instead (not a git
   *  folder, or no snapshot of the turn). */
  note?: string | null;
  /** Item 1153: where the card's trash went, and how its Undo puts them back. */
  folder?: string | null;
  back?: PutBack[];
  /** Item 1192d: the aside whose rewind left them (its `uid`) — the card shows in that aside, not the chat. */
  aside?: string;
}

const FILE_TOOLS = new Set(["Write", "Edit", "MultiEdit", "NotebookEdit"]);

function inputPath(input: unknown): string | null {
  if (!input || typeof input !== "object") return null;
  const o = input as Record<string, unknown>;
  const p = o.file_path ?? o.notebook_path ?? o.path;
  return typeof p === "string" && p.trim() ? p.trim() : null;
}

function inputCommand(input: unknown): string | null {
  if (!input || typeof input !== "object") return null;
  const c = (input as Record<string, unknown>).command;
  return typeof c === "string" ? c : null;
}

/** A shell command without its heredoc bodies (their text is data, and a
 *  `>` in it is not a redirect) and without `-c`/`-e` script arguments. */
function commandText(command: string): string {
  const kept: string[] = [];
  let until: string | null = null;
  for (const line of command.split("\n")) {
    if (until !== null) {
      if (line.trim() === until) until = null;
      continue;
    }
    kept.push(line);
    const h = line.match(/<<-?\s*(?:'([^']+)'|"([^"]+)"|\\?([A-Za-z_][A-Za-z0-9_]*))/);
    if (h) until = h[1] ?? h[2] ?? h[3];
  }
  return kept
    .join("\n")
    .replace(/\s-[ce]\s+("(?:[^"\\]|\\.)*"|'[^']*')/g, " -c ''");
}

/** A command split at its unquoted `&&`, `||`, `;` and newlines — a `;`
 *  inside a quoted sed script is not a break. */
function segments(text: string): string[] {
  const out: string[] = [];
  let cur = "";
  let quote: string | null = null;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quote) {
      if (c === "\\" && quote === '"' && i + 1 < text.length) {
        cur += c + text[++i];
        continue;
      }
      if (c === quote) quote = null;
      cur += c;
      continue;
    }
    if (c === "'" || c === '"') {
      quote = c;
      cur += c;
      continue;
    }
    if (c === "\\" && i + 1 < text.length) {
      cur += c + text[++i];
      continue;
    }
    const two = text.slice(i, i + 2);
    if (two === "&&" || two === "||") {
      out.push(cur);
      cur = "";
      i++;
      continue;
    }
    if (c === ";" || c === "\n") {
      out.push(cur);
      cur = "";
      continue;
    }
    cur += c;
  }
  out.push(cur);
  return out;
}

/** `a/./b/../c` → `a/c`, for an absolute path. */
function normalize(path: string): string {
  const out: string[] = [];
  for (const part of path.split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") out.pop();
    else out.push(part);
  }
  return `/${out.join("/")}`;
}

/**
 * The files a shell command's text redirects or tees into — a guess, and
 * a conservative one: `/dev/*`, `&1`-style descriptors and anything with a
 * `$` or a `~` in it are left out, since no path can be named for them.
 * A relative target after `cd <absolute folder>` in the same command is
 * read against that folder; otherwise it is left relative (to the chat's
 * folder, which is where the shell starts).
 */
export function shellTargets(command: string): string[] {
  const out: string[] = [];
  let cwd: string | null = null;
  const add = (raw: string) => {
    let p = raw.replace(/^["']|["']$/g, "");
    if (!p || p.startsWith("&") || p.startsWith("/dev/") || p.includes("$") || p.startsWith("~")) return;
    if (p.startsWith("/")) p = normalize(p);
    else if (cwd !== null) p = normalize(`${cwd}/${p}`);
    if (!out.includes(p)) out.push(p);
  };
  for (const segment of segments(commandText(command))) {
    const cd = segment.match(/^\s*cd\s+("[^"]+"|'[^']+'|[^\s]+)\s*$/);
    if (cd) {
      const dir = cd[1].replace(/^["']|["']$/g, "");
      if (dir.startsWith("/")) cwd = normalize(dir);
      else if (cwd !== null && !dir.includes("$") && !dir.startsWith("~")) cwd = normalize(`${cwd}/${dir}`);
      else cwd = null;
      continue;
    }
    // `> file`, `>> file`, `1> file`; not `2>&1`, not `>=`/`=>` in text.
    for (const m of segment.matchAll(/(?:^|[\s|(])\d?>>?\s*("[^"]+"|'[^']+'|[^\s;|&<>()]+)/g)) {
      add(m[1]);
    }
    // `sed -i '' 's/…/' file` (and perl -pi): the file it edits in place is
    // its last word once the quoted script is out.
    if (/^\s*(?:sed\s+(?:-[a-zA-Z]*\s+)*-i|perl\s+-[a-z]*i)/.test(segment)) {
      const words = segment
        .replace(/"(?:[^"\\]|\\.)*"|'[^']*'/g, " ")
        .trim()
        .split(/\s+/);
      const last = words[words.length - 1];
      if (words.length > 2 && last && !last.startsWith("-")) add(last);
    }
    // `tee file`, `tee -a file other`.
    for (const m of segment.matchAll(/\btee((?:\s+-[a-z]+)*)((?:\s+(?:"[^"]+"|'[^']+'|[^\s;|&<>()-][^\s;|&<>()]*))+)/g)) {
      for (const f of m[2].trim().split(/\s+/)) add(f);
    }
  }
  return out;
}

/**
 * The files the live turns from event `to` on wrote, in the order first
 * written; a file written twice keeps its first kind, since what matters
 * is whether it existed before the turn. Failed calls are left out; a Write
 * with no result (a stopped turn) is listed as edited, not created, so it
 * is never moved without his tick.
 */
export function rewoundWrites(events: SessionEvent[], live: boolean[], to: number): RewoundWrite[] {
  const results = new Map<string, { content: string; error: boolean }>();
  for (let i = to; i < events.length; i++) {
    const e = events[i];
    if (live[i] && e.event === "tool_result") {
      results.set(e.tool_use_id, { content: e.content, error: e.is_error === true });
    }
  }
  const out: RewoundWrite[] = [];
  const seen = new Map<string, RewoundWrite>();
  const note = (path: string, how: WriteKind, tool: string) => {
    const had = seen.get(path);
    if (had) {
      had.tool = tool;
      return;
    }
    const w = { path, how, tool };
    seen.set(path, w);
    out.push(w);
  };
  for (let i = to; i < events.length; i++) {
    const e = events[i];
    if (!live[i] || e.event !== "assistant_message") continue;
    for (const b of e.blocks) {
      if (b.type !== "tool_use") continue;
      const r = results.get(b.id);
      if (r?.error) continue;
      if (FILE_TOOLS.has(b.name)) {
        const path = inputPath(b.input);
        if (!path) continue;
        const created = b.name === "Write" && r !== undefined && /^File created/i.test(r.content);
        note(path, created ? "created" : "edited", b.name);
      } else if (isCommandCall(b.name)) {
        // Item 1302b: any engine's command (ChatGPT's and Gemini's `shell` too).
        const cmd = inputCommand(b.input);
        if (!cmd) continue;
        for (const p of shellTargets(cmd)) note(p, "shell", b.name);
      }
    }
  }
  return out;
}

/** What `set_aside_files` did: the folder, what moved, what did not and why. */
export interface SetAsideResult {
  folder: string | null;
  moved: { from: string; to: string }[];
  skipped: { path: string; why: string }[];
}

/** Move `paths` into a dated folder outside the project (never deleted). */
export function setAsideFiles(chat: string | null, workspace: string | null, paths: string[]): Promise<SetAsideResult> {
  return invoke("set_aside_files", { chat, workspace, paths });
}

/** Item 1153: Nightloom's own bookkeeping — a chat's thread notes and logs
 *  under `.agents/threads/`, and anything under `~/.nightloom/`. Rewound
 *  with the turn like any file when a snapshot holds it; never put to him
 *  as a question. */
export function isBookkeeping(path: string): boolean {
  return /(^|\/)\.agents\/threads\//.test(path) || /(^|\/)\.nightloom\//.test(path);
}

/** One Edit a rewound turn made, as its tool call named it (item 1153). */
export interface ToolEdit {
  path: string;
  old: string;
  new: string;
  all: boolean;
}

/**
 * Item 1153: the rewound turns' Edit and MultiEdit calls in the order they
 * ran (failed calls left out), and the files a Write or NotebookEdit
 * replaced — those cannot be undone from the calls, which do not carry the
 * text that was there.
 */
export function rewoundEdits(events: SessionEvent[], live: boolean[], to: number): { edits: ToolEdit[]; whole: string[] } {
  const failed = new Set<string>();
  for (let i = to; i < events.length; i++) {
    const e = events[i];
    if (live[i] && e.event === "tool_result" && e.is_error === true) failed.add(e.tool_use_id);
  }
  const edits: ToolEdit[] = [];
  const whole: string[] = [];
  for (let i = to; i < events.length; i++) {
    const e = events[i];
    if (!live[i] || e.event !== "assistant_message") continue;
    for (const b of e.blocks) {
      if (b.type !== "tool_use" || failed.has(b.id) || !FILE_TOOLS.has(b.name)) continue;
      const path = inputPath(b.input);
      if (!path) continue;
      const o = (b.input ?? {}) as Record<string, unknown>;
      const one = (x: Record<string, unknown>) =>
        typeof x.old_string === "string" && typeof x.new_string === "string"
          ? { path, old: x.old_string, new: x.new_string, all: x.replace_all === true }
          : null;
      if (b.name === "Edit") {
        const ed = one(o);
        if (ed) edits.push(ed);
        else if (!whole.includes(path)) whole.push(path);
      } else if (b.name === "MultiEdit" && Array.isArray(o.edits)) {
        for (const x of o.edits) {
          const ed = x && typeof x === "object" ? one(x as Record<string, unknown>) : null;
          if (ed) edits.push(ed);
          else if (!whole.includes(path)) whole.push(path);
        }
      } else if (!whole.includes(path)) whole.push(path);
    }
  }
  return { edits, whole };
}

/** What a rewind with no snapshot does with the files (item 1153). */
export interface FallbackPlan {
  /** Made by the turn: moved to the trash. */
  trash: string[];
  /** Edited by the turn's Edit calls: undone from them. */
  undo: ToolEdit[];
  /** His files nothing can put back: the card asks about these only. */
  left: RewoundWrite[];
}

/** Whether `path` is in the chat's folder (a relative path is). */
function inside(path: string, workspace: string | null): boolean {
  if (!path.startsWith("/")) return true;
  if (!workspace) return false;
  const w = workspace.replace(/\/+$/, "");
  return path === w || path.startsWith(`${w}/`);
}

/**
 * Item 1153: with no snapshot of the turn, what can still be rewound from
 * the transcript: files the turn made go to the trash; files its Edit
 * calls changed are undone from them. What is left — a file a Write
 * replaced, or one a shell command looks like it wrote — is his to decide,
 * unless it is Nightloom's own bookkeeping (left alone, never asked about).
 * A shell guess outside the chat's folder is not listed.
 */
export function fallbackPlan(written: RewoundWrite[], edits: { edits: ToolEdit[]; whole: string[] }, workspace: string | null): FallbackPlan {
  const trash: string[] = [];
  const undo: ToolEdit[] = [];
  const left: RewoundWrite[] = [];
  for (const w of written) {
    if (w.how === "created") {
      trash.push(w.path);
      continue;
    }
    const mine = edits.edits.filter((e) => e.path === w.path);
    if (w.how === "edited" && mine.length > 0 && !edits.whole.includes(w.path)) {
      undo.push(...mine);
      continue;
    }
    if (isBookkeeping(w.path)) continue;
    if (w.how === "shell" && !inside(w.path, workspace)) continue;
    left.push(w);
  }
  return { trash, undo, left };
}

/** What `undo_tool_edits` did (item 1153). */
export interface UndoneEdits {
  restored: string[];
  skipped: { path: string; why: string }[];
  /** Each file's text before the undo, kept (its own undo's source). */
  kept?: { from: string; to: string }[];
}

/** Item 1153: one file the rewind's Undo puts back — `copy` to `to`;
 *  `over` writes over what is there (an undone edit's kept text). */
export interface PutBack {
  to: string;
  copy: string;
  over: boolean;
}

export function putBackFiles(items: PutBack[]): Promise<UndoneEdits> {
  return invoke("put_back_files", { items });
}

export function undoToolEdits(chat: string | null, workspace: string | null, edits: ToolEdit[]): Promise<UndoneEdits> {
  return invoke("undo_tool_edits", { chat, workspace, edits });
}

/** Item 1153: a file as the card shows it — its name, and the folder it is
 *  in (the full path rides on hover). */
export function shortName(path: string): { name: string; folder: string } {
  const parts = path.replace(/\/+$/, "").split("/").filter(Boolean);
  const name = parts.pop() ?? path;
  return { name, folder: parts.pop() ?? "" };
}

/** Item 1153: the card's one sentence — what happened, and what each
 *  choice does. No jargon. */
export function leftSentence(n: number): string {
  const files = n === 1 ? "1 file" : `${n} files`;
  const them = n === 1 ? "it" : "them";
  return `The undone turn changed ${files} Nightloom can't put back. Keep ${them} as ${n === 1 ? "it is" : "they are"}, or move ${them} to the trash (kept 30 days)?`;
}

/** Item 1153: the rewind's quiet line — what happened to the files. */
export function filesLine(put: number, trashed: number): string {
  const out: string[] = [];
  if (put > 0) out.push(put === 1 ? "1 file put back" : `${put} files put back`);
  if (trashed > 0) out.push(trashed === 1 ? "1 new file to the trash" : `${trashed} new files to the trash`);
  return out.join(", ");
}
