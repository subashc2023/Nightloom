/**
 * The terminal pane (nightshift backlog 113, boards 12a–12c, 2026-09-17):
 * the pure part — what a strip tab says and in which state, which chords
 * the pane takes, how the pty's bytes are decoded, what the notice row
 * under the strip counts while a Claude Code turn works in the same
 * folder — so the suite can pin it without a DOM. `terminal.svelte.ts`
 * holds the reactive store and the calls; `TerminalDock.svelte` and
 * `TerminalShell.svelte` draw it.
 */
import type { Segment } from "./state.svelte";
import type { SessionEvent } from "./types";
import { shortToolName } from "./activity";

/**
 * A shell's xterm and the element it draws in, kept by the store across
 * the component's mounts (backlog 113's scrollback, 2026-09-17): the dock
 * draws in whichever pane `term.pane` names, so a drag to another pane
 * unmounts `TerminalShell` there and mounts it here — and a fresh xterm
 * per mount lost the drawn scrollback. The component takes the instance
 * back instead and re-attaches the host. `dispose` is the xterm's, called
 * only when the shell itself goes. Typed loosely so the store never
 * imports xterm.
 */
export interface LiveShell<X = unknown, F = unknown> {
  host: HTMLElement;
  xterm: X;
  fit: F;
  /** The "[zsh exit 0 — …]" line was written: once, not per mount. */
  exitWritten: boolean;
  dispose: () => void;
  /** What the Agent commands view has written so far (item 503). */
  written?: string;
  /** Item 1197: the grid as drawn, so a block reusing this tab opens at it. */
  size?: () => { cols: number; rows: number };
  /** Item 1197: a block reusing this tab writes its `$ command` line first. */
  announce?: (command: string) => void;
}

/** A block queued on a busy Run tab (item 1197): it starts in that tab when the running one ends. */
export interface QueuedRun {
  key: number;
  command: string;
  title: string;
}

/**
 * A block of a reply's, running in this tab (item 503): what it ran, whom
 * its output goes to, and what the tab says about that. Absent on his own
 * shells. The output itself is `RunCapture`'s, beside the store.
 */
export interface RunState {
  command: string;
  /** The tab's name. */
  title: string;
  /** The row under the strip: where the output went, or why it did not. */
  note: string | null;
  /** He pressed Stop: the message says so. */
  stopped: boolean;
  /** Its end has been handled; a late report does nothing. */
  finished: boolean;
  /** Item 1202: typed into his own idle shell, not a pty of its own. Its end
   *  is the shell's prompt mark, and the tab is his shell again after it. */
  hosted?: boolean;
  /** A hosted block's end, from the mark (the shell itself goes on). */
  ended?: { code: number | null; signal: string | null } | null;
}

/** What `terminal_open` answers, plus what the events add. */
export interface ShellRow {
  id: number;
  /** The program's name — `zsh` — the tab's title while nothing runs. */
  shell: string;
  /** The foreground process group's name, as `terminal-title` reports it;
   *  the shell's own name when it is in front. */
  title: string;
  cwd: string;
  pid: number | null;
  /** Set once the shell ended: the code, or the signal that ended it. */
  exit: { code: number | null; signal: string | null } | null;
  /** The pane (099's) whose dock this shell sits in — set by the store
   *  when the shell opens, changed by a drag onto another pane (blocker
   *  155, 2026-09-22: one dock by default, a drag makes a second). */
  pane?: string;
  /** The Agent commands view of this chat (item 503): a view-only tab with
   *  no pty; its id is negative, so it can never meet a shell's. */
  agentChat?: string;
  /** A block run from a reply (item 503). */
  run?: RunState;
  /** Blocks queued to run in this tab after the running one (item 1197), in order. */
  queue?: QueuedRun[];
  /** Item 1202: the token his zsh's prompt marks carry; absent on any other shell. */
  mark?: string | null;
}

/** The pane's default height (the boards' 220–260px), its floor, and the
 *  share of the column it may take at most. */
export const TERM_DEFAULT_HEIGHT = 240;
export const TERM_MIN_HEIGHT = 96;
export const TERM_MAX_SHARE = 0.8;
/** The key the dragged height is kept under — per machine, like the
 *  composer's cap. */
export const TERM_HEIGHT_KEY = "nightloom.term.height";

export function clampHeight(px: number, columnHeight: number): number {
  const max = Math.max(TERM_MIN_HEIGHT, Math.floor(columnHeight * TERM_MAX_SHARE));
  return Math.min(max, Math.max(TERM_MIN_HEIGHT, Math.round(px)));
}

/** Item 1202: a block typed into his own shell is still running there. */
function hostedRunning(row: ShellRow): boolean {
  return !!row.run?.hosted && !row.run.finished && row.exit === null;
}

/** Whether the tab's block has ended: its pty's exit, or, typed into his own
 *  shell (item 1202), its prompt mark. */
export function runEnded(row: ShellRow): boolean {
  if (row.run?.hosted) return row.run.finished || !!row.run.ended || row.exit !== null;
  return row.exit !== null;
}

/** A foreground process other than the shell itself — the blue dot. */
export function isRunning(row: ShellRow): boolean {
  if (row.agentChat) return false;
  if (hostedRunning(row)) return true;
  if (row.run && !row.run.hosted) return row.exit === null;
  return row.exit === null && row.title !== "" && row.title !== row.shell;
}

/** The tab's text: the shell, then the running command (12c). */
export function tabLabel(row: ShellRow): string {
  if (row.agentChat) return row.shell;
  if (hostedRunning(row)) return row.run!.title;
  if (row.run && !row.run.hosted) return row.run.title;
  if (row.exit) return row.shell;
  return isRunning(row) ? row.title : row.shell;
}

/** `exit 1` in red, or `ended` for a signal (12c's exited state). */
export function exitLabel(row: ShellRow): string | null {
  if (!row.exit) return null;
  if (row.exit.code !== null) return `exit ${row.exit.code}`;
  return row.exit.signal ? `ended (${row.exit.signal})` : "ended";
}

/** A click on the tab starts a new shell: only his own shells; a run's tab
 *  stays, showing how it ended (item 503). */
export function restartsOnClick(row: ShellRow): boolean {
  return !!row.exit && (!row.run || !!row.run.hosted) && !row.agentChat;
}

// ---- his zsh's prompt marks (item 1202) ------------------------------------

/**
 * A mark his own zsh prints (terminal.rs `ZSH_FILES`): `A` before a prompt,
 * with the folder; `C` as a command line starts; `D` when it ended, with its
 * status. `P` is zsh's line editor switching bracketed paste on (`h`, it is
 * reading a line) or off (`l`). `start`/`end` index the scanner's `buf`.
 */
export interface PromptMark {
  kind: "A" | "C" | "D" | "P";
  token: string;
  arg: string;
  start: number;
  end: number;
}

const MARK_HEAD = "\x1b]1202;";
const PASTE_ON = "\x1b[?2004h";
const PASTE_OFF = "\x1b[?2004l";
/** A mark longer than this is not one of ours (a folder is never this long). */
const MARK_MAX = 8192;

function startsWithAt(buf: Uint8Array, at: number, text: string): "yes" | "no" | "short" {
  for (let k = 0; k < text.length; k++) {
    if (at + k >= buf.length) return "short";
    if (buf[at + k] !== text.charCodeAt(k)) return "no";
  }
  return "yes";
}

/**
 * Finds the marks in a shell's bytes as they arrive, a mark split across two
 * reads included: the bytes from a mark's unfinished start are held (`safe`
 * says where they begin) and read again with the next chunk. The bytes
 * themselves still go to xterm whole; this only reads them.
 */
export class MarkScanner {
  private carry = new Uint8Array(0);
  private decoder = new TextDecoder();

  feed(chunk: Uint8Array): { buf: Uint8Array; safe: number; marks: PromptMark[] } {
    let buf = chunk;
    if (this.carry.length) {
      buf = new Uint8Array(this.carry.length + chunk.length);
      buf.set(this.carry);
      buf.set(chunk, this.carry.length);
    }
    const marks: PromptMark[] = [];
    let safe = buf.length;
    for (let i = buf.indexOf(0x1b); i >= 0 && i < buf.length; i = buf.indexOf(0x1b, i + 1)) {
      const head = startsWithAt(buf, i, MARK_HEAD);
      if (head === "short") {
        safe = i;
        break;
      }
      if (head === "yes") {
        const bel = buf.indexOf(0x07, i + MARK_HEAD.length);
        if (bel < 0) {
          if (buf.length - i < MARK_MAX) safe = i;
          if (buf.length - i < MARK_MAX) break;
          continue;
        }
        const body = this.decoder.decode(buf.subarray(i + MARK_HEAD.length, bel));
        const [token, kind, ...rest] = body.split(";");
        if (kind === "A" || kind === "C" || kind === "D") {
          marks.push({ kind, token, arg: rest.join(";"), start: i, end: bel + 1 });
        }
        i = bel;
        continue;
      }
      for (const [text, arg] of [
        [PASTE_ON, "h"],
        [PASTE_OFF, "l"],
      ] as const) {
        const m = startsWithAt(buf, i, text);
        if (m === "short") safe = Math.min(safe, i);
        if (m === "yes") marks.push({ kind: "P", token: "", arg, start: i, end: i + text.length });
      }
      if (safe === i) break;
    }
    this.carry = buf.slice(safe);
    return { buf, safe, marks };
  }
}

/** What a shell's marks say about it now (item 1202). */
export interface PromptState {
  /** The token of the marks read so far (checked against the row's). */
  token: string | null;
  /** At a prompt: an `A`, no `C` since. */
  prompt: boolean;
  /** zsh's line editor is reading a line (bracketed paste on since the prompt). */
  reading: boolean;
  /** He typed at this prompt: a line of his may be half-written. */
  dirty: boolean;
  /** Keys went in since the last command started (typeahead, or a program's input). */
  keysSinceStart: boolean;
  /** A command started since the last prompt. */
  started: boolean;
  /** The shell's folder at its last prompt. */
  cwd: string | null;
}

export function newPromptState(): PromptState {
  return { token: null, prompt: false, reading: false, dirty: false, keysSinceStart: false, started: false, cwd: null };
}

/** A mark changes the state. Marks of another token (a program's forgery, a
 *  nested shell's) are not his shell's and change nothing. */
export function applyMark(st: PromptState, m: PromptMark, mark: string | null | undefined): void {
  if (m.kind === "P") {
    if (st.prompt) st.reading = m.arg === "h";
    return;
  }
  if (mark ? m.token !== mark : st.token !== null && m.token !== st.token) return;
  st.token = m.token;
  if (m.kind === "A") {
    // Keys typed while a command ran may be typeahead the new prompt shows.
    st.dirty = st.started && st.keysSinceStart;
    st.prompt = true;
    st.reading = false;
    st.started = false;
    st.cwd = m.arg || st.cwd;
  } else if (m.kind === "C") {
    st.prompt = false;
    st.reading = false;
    st.started = true;
    st.keysSinceStart = false;
  }
}

/** Data xterm sends that is not his typing: its answers to a program's queries
 *  (cursor position, device attributes, focus, colour queries). */
export function isTerminalReply(data: string): boolean {
  return /^(?:\x1b\[[\d;?>]*[Rcn]|\x1b\[[IO]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\))+$/.test(data);
}

/** Keys went to the shell: a prompt with them is no longer empty. */
export function noteKeysIn(st: PromptState, data: string): void {
  if (!data || isTerminalReply(data)) return;
  st.keysSinceStart = true;
  if (st.prompt) st.dirty = true;
}

/** Whether a block can be typed into the shell now: an idle, empty prompt of
 *  his marked zsh, in `cwd` (blocker 2529), with nothing of a block's in it. */
export function canHost(row: ShellRow | undefined, st: PromptState | undefined, cwd: string): boolean {
  if (!row || !st || row.agentChat || row.exit || !row.mark) return false;
  if (row.run && !(row.run.hosted && row.run.finished)) return false;
  if (st.token !== row.mark || !st.prompt || !st.reading || st.dirty) return false;
  return samePath(st.cwd ?? row.cwd, cwd);
}

function samePath(a: string, b: string): boolean {
  const norm = (p: string) => p.replace(/\/+$/, "") || "/";
  return norm(a) === norm(b);
}

/** What is written to type a block at his prompt: a bracketed paste, so a
 *  block of many lines is one command line (one start, one end, one code),
 *  then Return. */
export function hostedInput(command: string): string {
  return `\x1b[200~${command.replace(/\r\n?/g, "\n").replace(/\n+$/, "")}\x1b[201~\r`;
}

/**
 * The folder as the boards write it: `~/…/Value-Generalization` — the
 * home shortened, the middle elided, the last segment whole. A path
 * outside the home keeps its first segment instead of the tilde.
 */
export function shortCwd(path: string, home: string | null): string {
  let p = path.replace(/\/+$/, "");
  let head = "";
  if (home && (p === home || p.startsWith(home + "/"))) {
    p = p.slice(home.length);
    head = "~";
  }
  const parts = p.split("/").filter(Boolean);
  if (parts.length === 0) return head || "/";
  if (head === "" ) head = "/" + parts.shift();
  if (parts.length === 0) return head;
  if (parts.length === 1) return `${head}/${parts[0]}`;
  return `${head}/…/${parts[parts.length - 1]}`;
}

/**
 * ⌃` on every platform (12c: "the editors' convention; blocker 035's set
 * has no ⌃ chord"): opens the pane, focuses it, hides it. Matched on the
 * physical key so a layout cannot move it; no other modifier, so ⌘⌃`
 * and the like stay free.
 */
export function terminalChord(e: {
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}): boolean {
  return e.code === "Backquote" && e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey;
}

export type FocusedChord = "new" | "close" | "next" | "prev";

/**
 * The chords that act on shells only while the terminal has the focus
 * (12c): ⌘T a new shell in the dock, ⌘W close this one, ⌘⇧] / ⌘⇧[ the
 * next and previous tab. macOS only — elsewhere the primary key is Ctrl,
 * and Ctrl+T, Ctrl+W are the shell's own (transpose, delete a word), so
 * there the strip's buttons do it.
 */
export function focusedChord(
  e: { code: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean },
  isMac: boolean,
): FocusedChord | null {
  if (!isMac || !e.metaKey || e.ctrlKey || e.altKey) return null;
  if (e.shiftKey) {
    if (e.code === "BracketRight") return "next";
    if (e.code === "BracketLeft") return "prev";
    return null;
  }
  if (e.code === "KeyT") return "new";
  if (e.code === "KeyW") return "close";
  return null;
}

/** The pty's bytes, out of the event's base64. */
export function decodeBase64(s: string): Uint8Array {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/**
 * The most a shell's undrawn output may hold (backlog 137): bytes that
 * arrive before the shell's component has a sink — its first prompt,
 * mostly — queue in the store; past this the oldest go and a marker says
 * how much. The Rust side stops sending past 256 KB unacknowledged, but
 * releases that every 2 s when nothing answers, so without a cap a shell
 * with no component for an hour would hold hundreds of megabytes.
 */
export const PENDING_MAX_BYTES = 1024 * 1024;

/**
 * The queue trimmed to the cap from the front — whole chunks, oldest
 * first — and how many bytes went. Pure, for the suite.
 */
export function trimPending(chunks: Uint8Array[], max: number = PENDING_MAX_BYTES): { chunks: Uint8Array[]; dropped: number } {
  let total = 0;
  for (const c of chunks) total += c.length;
  let dropped = 0;
  let i = 0;
  while (total > max && i < chunks.length) {
    total -= chunks[i].length;
    dropped += chunks[i].length;
    i++;
  }
  return { chunks: i === 0 ? chunks : chunks.slice(i), dropped };
}

/** The line xterm shows where dropped output would have been. */
export function droppedMarker(bytes: number): string {
  const kb = Math.round(bytes / 1024);
  return `\r\n\x1b[2m[${kb} KB of output not shown — it arrived while this shell was not drawn]\x1b[0m\r\n`;
}

/** The tools that change a file, by their short name (`mcp__…__` peeled). */
const FILE_TOOLS = new Set(["Edit", "Write", "MultiEdit", "NotebookEdit", "edit", "write", "multi_edit"]);

function inputPath(input: unknown): string | null {
  if (!input || typeof input !== "object") return null;
  const o = input as Record<string, unknown>;
  for (const k of ["file_path", "path", "notebook_path"]) {
    if (typeof o[k] === "string" && o[k]) return o[k] as string;
  }
  return null;
}

/**
 * How many distinct files the live turn has changed so far — the notice
 * row's `2 files so far` (12c). Counted from the calls in the live
 * reply's segments, and a subagent's calls under its parent's.
 */
export function filesChanged(segs: readonly Segment[]): number {
  const seen = new Set<string>();
  const walk = (list: readonly Segment[]) => {
    for (const s of list) {
      if (s.kind !== "tool") continue;
      if (FILE_TOOLS.has(shortToolName(s.call.name))) {
        const p = inputPath(s.call.input);
        if (p) seen.add(p);
      }
      if (s.call.children) walk(s.call.children);
    }
  };
  walk(segs);
  return seen.size;
}

/**
 * The turn's latest call, as the activity block's row names it: the tool,
 * then its file or its command — `Edit notes/ace/q5-depth.md`, `Bash git
 * diff --stat`. Null before the first call.
 */
export function latestCall(segs: readonly Segment[], root: string | null): string | null {
  for (let i = segs.length - 1; i >= 0; i--) {
    const s = segs[i];
    if (s.kind !== "tool") continue;
    const name = shortToolName(s.call.name);
    const input = s.call.input;
    let arg = inputPath(input);
    if (arg && root && arg.startsWith(root + "/")) arg = arg.slice(root.length + 1);
    if (!arg && input && typeof input === "object") {
      const o = input as Record<string, unknown>;
      const cmd = o.command ?? o.pattern ?? o.query;
      if (typeof cmd === "string") arg = cmd.length > 48 ? cmd.slice(0, 47) + "…" : cmd;
    }
    return arg ? `${name} ${arg}` : name;
  }
  return null;
}

/**
 * When the live turn was sent (ms since epoch): the newest user message's
 * time, as the transcript counts its `working · 41 s` from. Null when
 * the log has none.
 */
export function turnStartedAt(events: readonly SessionEvent[]): number | null {
  for (let i = events.length - 1; i >= 0; i--) {
    const e = events[i];
    if (e.event === "user_message") {
      const t = new Date(e.at).getTime();
      return Number.isNaN(t) ? null : t;
    }
  }
  return null;
}

/** `41 s`, `2 min 3 s` — the notice row's clock. */
export function clockLabel(elapsedMs: number): string {
  const s = Math.max(0, Math.floor(elapsedMs / 1000));
  if (s < 60) return `${s} s`;
  return `${Math.floor(s / 60)} min ${s % 60} s`;
}
