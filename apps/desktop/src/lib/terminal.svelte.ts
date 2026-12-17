/**
 * The terminal pane's store (nightshift backlog 113, boards 12a–12c,
 * 2026-09-17): the docks' open/collapsed state, their shared height, the
 * shells in their strips, which one is in front in each, which dock has
 * the focus — and the calls that change them.
 *
 * Docks (blocker 155, his answer 2026-09-22): **one dock for the window by
 * default** — New terminal, ⌃` and the strip's + all add to the dock that
 * is there, under the pane it was opened from (`term.pane`). **Dragging a
 * shell's tab onto the other pane gives that pane its own dock** holding
 * that shell, so two terminals can be on screen at once ("often times i
 * have like two diff things working and they got two diff terminals i
 * need"). Dragging the only shell of a dock moves the dock; dragging a
 * shell onto a pane that has a dock adds it to that strip, which is also
 * how two docks become one again. A dock is keyed by its pane's id; each
 * shell names its pane (`ShellRow.pane`).
 *
 * The pty's bytes do not pass through here as state: each shell's
 * `TerminalShell` registers a sink and the `terminal-data` listener hands
 * bytes straight to it, buffering only what arrives before the sink
 * exists (a shell's first prompt beats its component's mount).
 */
import { listen } from "@tauri-apps/api/event";
import * as api from "./api";
import { app, addToast, menuInterceptors, registerTerminalHooks, sidebarShown } from "./state.svelte";
import { TERM_DRAG } from "./tabs";
import {
  TERM_DEFAULT_HEIGHT,
  TERM_HEIGHT_KEY,
  clampHeight,
  decodeBase64,
  droppedMarker,
  trimPending,
  MarkScanner,
  applyMark,
  canHost,
  hostedInput,
  newPromptState,
  noteKeysIn,
  runEnded,
  type LiveShell,
  type PromptState,
  type RunState,
  type ShellRow,
} from "./terminal";
import { RunCapture } from "./shellRun";

function loadHeight(): number {
  try {
    const v = Number(localStorage.getItem(TERM_HEIGHT_KEY));
    return Number.isFinite(v) && v > 0 ? v : TERM_DEFAULT_HEIGHT;
  } catch {
    return TERM_DEFAULT_HEIGHT;
  }
}

/** One pane's dock: whether it is on screen, folded, and its front shell. */
export interface Dock {
  /** On screen (its shells kept while it is not). */
  open: boolean;
  /** Folded to its 32px strip (12c). */
  collapsed: boolean;
  /** The shell in front; null with none. */
  active: number | null;
}

export const term = $state({
  /** Every dock's height in px, the grip's; kept per machine. One height
   *  for both docks, so two side by side line up. */
  height: loadHeight(),
  /** Every shell of every dock, in strip order; `pane` says whose. */
  shells: [] as ShellRow[],
  /** The docks, by pane id. A pane with no shells has none. */
  docks: {} as Record<string, Dock>,
  /** The dock whose front shell's xterm has the keyboard focus — ⌘T / ⌘W
   *  act on that dock's shells only then (12c); null when none has. */
  focused: null as string | null,
  /** A request from the store to focus the front shell of `focusDock`;
   *  the component answers it. Bumped, not set, so two in a row both land. */
  focusTick: 0,
  focusDock: null as string | null,
  /** The folder the shells open in — the project's at the time the first
   *  opened. Compared to the open chat's folder for the notice row. */
  cwd: null as string | null,
  /** The window's dock: where New terminal and ⌃` go when the focused
   *  pane has no dock of its own — the first dock opened, or, when that
   *  one empties, another still there; null with no shells. */
  pane: null as string | null,
  /** The shell whose tab is being dragged, for the drop zones' captions
   *  (`dataTransfer` is unreadable during `dragover`). */
  dragging: null as number | null,
  /** Item 1325: shells drawn outside any dock — Settings → Accounts' sign-in terminal under its row. No
   *  dock lists them; `dockLooseShell` makes one an ordinary tab (Settings closed mid-sign-in). */
  loose: [] as ShellRow[],
});

/** The shells of one pane's dock, in strip order. */
export function shellsIn(pane: string): ShellRow[] {
  return term.shells.filter((s) => s.pane === pane);
}

/** A pane's dock, if it has one. */
export function dockAt(pane: string | null | undefined): Dock | undefined {
  return pane ? term.docks[pane] : undefined;
}

/** Whether any dock is on screen — the top bar's button lights. */
export function anyOpen(): boolean {
  return Object.values(term.docks).some((d) => d.open);
}

/**
 * The dock New terminal and ⌃` act on: the focused pane's, if it has one
 * — else the window's (`term.pane`) — else none yet (a new one opens
 * under the focused pane).
 */
export function targetDock(): string | null {
  const f = app.tabs.focused;
  if (f && term.docks[f]) return f;
  if (term.pane && term.docks[term.pane]) return term.pane;
  return null;
}

function requestFocus(pane: string): void {
  term.focusDock = pane;
  term.focusTick++;
}

/**
 * Where a new shell starts: the project's folder. Null — and the button
 * dim — for an unfiled chat or a project about no folder (12c: "no
 * terminal without a folder"; 113's not-to-do). A Chat inside a folder
 * project gets the folder (blocker 190).
 */
export function terminalCwd(): string | null {
  const p = app.project;
  if (!p || !p.root || !p.exists) return null;
  return p.root;
}

// ---- the bytes ------------------------------------------------------------

type Sink = (bytes: Uint8Array | string) => void;
const sinks = new Map<number, Sink>();
/** What each running block has printed (item 503): read here, at the event,
 *  so a tab nobody is looking at still has it whole. */
const captures = new Map<number, RunCapture>();
/** Ends reported before `terminal_run` had answered: a `true` can finish
 *  first, and its row must still learn of it. */
const earlyExits = new Map<number, ShellRow["exit"]>();
/** Set by `shellRun.svelte.ts`, which this file cannot import: a run ended. */
let onRunEnd: ((row: ShellRow) => void) | null = null;
export function registerRunEnd(fn: (row: ShellRow) => void): void {
  onRunEnd = fn;
}
/** A run's capture, for the message. */
export function runCapture(id: number): RunCapture | undefined {
  return captures.get(id);
}
/** Bytes that arrived before a shell's component had a sink, capped at
 *  `PENDING_MAX_BYTES` (backlog 137) — the oldest go, and `dropped`
 *  counts them for the marker the replay writes first. */
const pending = new Map<number, { chunks: Uint8Array[]; dropped: number }>();

/** A shell's component takes its bytes from here; what arrived before it
 *  mounted is replayed first, behind a marker if some of it was dropped. */
export function registerSink(id: number, sink: Sink): () => void {
  sinks.set(id, sink);
  const early = pending.get(id);
  if (early) {
    pending.delete(id);
    if (early.dropped > 0) sink(droppedMarker(early.dropped));
    for (const b of early.chunks) sink(b);
  }
  return () => {
    if (sinks.get(id) === sink) sinks.delete(id);
  };
}

/** Item 1202: his marked shells' prompt state, and a block typed into one. */
interface Prompted {
  scanner: MarkScanner;
  st: PromptState;
  /** A block typed at the prompt: `started` once its command line began,
   *  from when its output is captured. */
  hosting: { started: boolean } | null;
}
const prompted = new Map<number, Prompted>();

function promptedFor(id: number): Prompted {
  let p = prompted.get(id);
  if (!p) {
    p = { scanner: new MarkScanner(), st: newPromptState(), hosting: null };
    prompted.set(id, p);
  }
  return p;
}

/** His shell's bytes, read for its marks: a hosted block's output is what
 *  lies between its start and its end, without the marks themselves. */
function readMarks(id: number, bytes: Uint8Array): void {
  const row = term.shells.find((s) => s.id === id);
  // A block's own pty (a Run tab) has no marks to read.
  if (row && (!row.mark || (row.run && !row.run.hosted))) return;
  const p = promptedFor(id);
  const { buf, safe, marks } = p.scanner.feed(bytes);
  let from = 0;
  const take = (to: number) => {
    if (p.hosting?.started && to > from) captures.get(id)?.add(buf.slice(from, to));
  };
  for (const m of marks) {
    take(m.start);
    from = m.end;
    const before = p.st.token;
    applyMark(p.st, m, row?.mark);
    // A mark of another token changed nothing, and ends nothing.
    if (m.kind !== "P" && (row?.mark ? m.token !== row.mark : before !== null && m.token !== before)) continue;
    if (!p.hosting || !row) continue;
    if (m.kind === "C") p.hosting.started = true;
    else if (m.kind === "D" && p.hosting.started) endHosted(row, { code: Number(m.arg), signal: null });
    // A prompt with no command started: the line never ran (⌃C at it, say).
    else if (m.kind === "A") endHosted(row, { code: null, signal: null });
  }
  take(safe);
}

/** A hosted block's end: the chat gets its message, the tab is his shell again. */
function endHosted(row: ShellRow, ended: NonNullable<RunState["ended"]>): void {
  const p = prompted.get(row.id);
  if (p) p.hosting = null;
  if (!row.run?.hosted || row.run.ended || row.run.finished) return;
  row.run.ended = ended;
  onRunEnd?.(row);
  // The message has read the capture (`send` does before its first await);
  // his shell's later output is his own.
  if (!prompted.get(row.id)?.hosting) captures.delete(row.id);
}

/** Keys he typed into a shell (its component calls this): a prompt with them
 *  is not empty, and Run never types over it. */
export function noteKeys(id: number, data: string): void {
  const p = prompted.get(id);
  if (p) noteKeysIn(p.st, data);
}

/** Whether a block from `cwd` can be typed into this shell now (item 1202). */
export function hostable(row: ShellRow | undefined, cwd: string): boolean {
  return !!row && canHost(row, prompted.get(row.id)?.st, cwd) && !prompted.get(row.id)?.hosting;
}

/** How long a queued block waits for his shell to come back to its prompt. */
export const HOST_WAIT_MS = 3000;

/**
 * Item 1202 (blocker 2503, his answer): a block typed into his own idle shell,
 * as if he had pasted it and pressed Return. The tab names the block while it
 * runs and has the Run tab's controls; its prompt mark ends it. `wait`: a
 * queued block, whose shell is coming back to its prompt. Null if the shell
 * is not idle and empty at a prompt in `cwd` (then the caller opens a tab).
 */
export async function hostRun(id: number, cwd: string, run: RunState, wait = 0): Promise<ShellRow | null> {
  const t0 = Date.now();
  for (;;) {
    const row = term.shells.find((s) => s.id === id);
    if (!row || row.exit) return null;
    if (hostable(row, cwd)) break;
    if (Date.now() - t0 >= wait) return null;
    await new Promise((r) => setTimeout(r, 50));
  }
  const row = term.shells.find((s) => s.id === id)!;
  const p = promptedFor(id);
  p.hosting = { started: false };
  captures.set(id, new RunCapture());
  const queue = row.queue;
  row.run = { ...run, hosted: true, ended: null };
  if (queue) row.queue = queue;
  try {
    await api.terminalWrite(id, hostedInput(run.command));
  } catch (e) {
    p.hosting = null;
    row.run = undefined;
    captures.delete(id);
    addToast(`Could not type the block into the shell: ${String(e)}`);
    return null;
  }
  showShell(row);
  return row;
}

/** Stop past its grace on a block in his shell: the shell is never killed;
 *  the block is let go as "stopped", with what it printed. */
export function releaseHosted(row: ShellRow): void {
  if (!row.run?.hosted) return;
  endHosted(row, { code: null, signal: null });
}

function deliver(id: number, bytes: Uint8Array) {
  const row = term.shells.find((s) => s.id === id);
  // His marked shells, and a shell not known yet (its first prompt can beat
  // `terminal_open`'s answer): read for marks, a hosted block's output taken
  // there. A block's own pty: all of it is the block's.
  if (!row || row.mark) readMarks(id, bytes);
  else captures.get(id)?.add(bytes);
  const sink = sinks.get(id);
  if (sink) sink(bytes);
  else {
    const q = pending.get(id) ?? { chunks: [], dropped: 0 };
    q.chunks.push(bytes);
    const trimmed = trimPending(q.chunks);
    q.chunks = trimmed.chunks;
    q.dropped += trimmed.dropped;
    pending.set(id, q);
  }
}

// ---- the instances ---------------------------------------------------------

/** Each shell's xterm, kept across its component's mounts (113's
 *  scrollback): a move of the dock to another pane, or the dock hiding
 *  and showing, re-attaches the same instance rather than drawing a new
 *  one over an empty grid. Disposed only with the shell. */
const lives = new Map<number, LiveShell>();

/** The instance a mounting component takes back, if the shell has one. */
export function liveShell(id: number): LiveShell | undefined {
  return lives.get(id);
}

/** A component's freshly built instance, kept for its next mount. */
export function keepLive(id: number, live: LiveShell): void {
  lives.set(id, live);
}

/** The shell is gone: its instance with it. */
function dropLive(id: number): void {
  const live = lives.get(id);
  if (!live) return;
  lives.delete(id);
  live.host.remove();
  live.dispose();
}

/** For the suite: how many instances the store holds. */
export function liveCount(): number {
  return lives.size;
}

/** For the suite: what a shell holds undrawn. */
export function pendingFor(id: number): { bytes: number; dropped: number } {
  const q = pending.get(id);
  if (!q) return { bytes: 0, dropped: 0 };
  let bytes = 0;
  for (const c of q.chunks) bytes += c.length;
  return { bytes, dropped: q.dropped };
}

/** For the suite: a `terminal-data` event's bytes, as the listener hands
 *  them on. */
export function deliverForTest(id: number, bytes: Uint8Array): void {
  deliver(id, bytes);
}

let listening = false;

/** The three events, listened for once — from the dock's mount. */
export async function initTerminalEvents(): Promise<void> {
  if (listening) return;
  listening = true;
  await listen<{ id: number; data: string }>("terminal-data", (e) => {
    deliver(e.payload.id, decodeBase64(e.payload.data));
  });
  await listen<{ id: number; code: number | null; signal: string | null }>("terminal-exit", (e) => {
    const row = term.shells.find((s) => s.id === e.payload.id) ?? term.loose.find((s) => s.id === e.payload.id);
    const exit = { code: e.payload.code, signal: e.payload.signal };
    if (row) {
      row.exit = exit;
      const p = prompted.get(row.id);
      if (p) p.hosting = null;
      if (row.run) onRunEnd?.(row);
    } else earlyExits.set(e.payload.id, exit);
  });
  await listen<{ id: number; title: string }>("terminal-title", (e) => {
    const row = term.shells.find((s) => s.id === e.payload.id) ?? term.loose.find((s) => s.id === e.payload.id);
    if (row) row.title = e.payload.title;
  });
}

// ---- the calls ------------------------------------------------------------

/**
 * The grid a shell is opened at, before its component has measured: the
 * dock's column width and the pane's height over the 13px mono cell
 * (about 7.8 × 15.6 px), so the shell's first lines — a prompt, a
 * warning from a profile — wrap where the fitted grid will; the fit on
 * mount corrects the odd column. The column is the dock's pane's
 * (`.pane-dock`'s parent), or the window's less the sidebar.
 */
function firstGrid(pane: string | null): { cols: number; rows: number } {
  let width = window.innerWidth - (app.layout.sidebarCollapsed ? 0 : sidebarShown());
  try {
    const slot = document.querySelector<HTMLElement>(`.pane-dock[data-pane="${pane ?? app.tabs.focused}"]`);
    const column = slot?.parentElement ?? document.querySelector<HTMLElement>(".main");
    if (column && column.clientWidth > 0) width = column.clientWidth;
  } catch {
    /* no DOM — the estimate stands */
  }
  return {
    cols: Math.max(20, Math.floor((width - 12) / 7.8)),
    rows: Math.max(3, Math.floor((term.height - 36) / 15.6)),
  };
}

/**
 * A new shell. `pane` names the dock (the strip's +, ⌘T in a focused
 * dock); without one it goes to `targetDock()` — the focused pane's dock,
 * else the window's — or opens the window's dock under the focused pane
 * (one dock for the window by default, blocker 155). Opens the dock if it
 * was hidden. `at` is where it opens when the project has no folder.
 */
export async function newShell(pane?: string | null, at?: string | null): Promise<ShellRow | null> {
  // `at`: a folder of the caller's (backlog 409's Sign in tab, which needs
  // no project and opens in the home folder when the chat has none).
  const cwd = terminalCwd() ?? at ?? null;
  if (!cwd) {
    addToast("No folder to open a shell in — a terminal needs a project with a folder.");
    return null;
  }
  const key = pane ?? targetDock() ?? app.tabs.focused ?? "main";
  try {
    const grid = firstGrid(key);
    const info = await api.terminalOpen(cwd, grid.cols, grid.rows);
    const row: ShellRow = { ...info, title: info.shell, exit: null, pane: key };
    term.shells.push(row);
    // Read back through the store: the assignment's value is the plain
    // object, not the reactive one.
    term.docks[key] ??= { open: true, collapsed: false, active: null };
    const dock = term.docks[key];
    dock.active = row.id;
    dock.open = true;
    dock.collapsed = false;
    if (cwd === terminalCwd()) term.cwd ??= cwd;
    term.pane ??= key;
    requestFocus(key);
    return row;
  } catch (e) {
    addToast(`Could not open a shell: ${String(e)}`);
    return null;
  }
}

/**
 * A block run from a reply (item 503): a tab of its own in `pane`'s dock, in
 * front, a new pty under his login shell. What printed before this line has
 * the row is in the pending queue, and is read into the capture here.
 */
export async function openRunShell(pane: string, cwd: string, run: RunState): Promise<ShellRow | null> {
  try {
    const grid = firstGrid(pane);
    const info = await api.terminalRun(cwd, grid.cols, grid.rows, run.command);
    return adoptRun(pane, info, run);
  } catch (e) {
    addToast(`Could not run the block: ${String(e)}`);
    return null;
  }
}

/**
 * Item 1197: a block in a tab that has nothing running (a block's that ended,
 * or a shell of his that ended): a new pty under his login shell takes the
 * same tab — its place in the strip, its xterm and scrollback, the `$ command`
 * line under what was there. Null if the tab cannot take it (gone, running, a
 * view) or the pty would not start; a tab closed while the pty started gets
 * a tab of its own in the same dock instead, so the block is never lost.
 */
export async function reuseRunShell(id: number, cwd: string, run: RunState): Promise<ShellRow | null> {
  const first = term.shells.find((s) => s.id === id);
  if (!first || !first.exit || first.agentChat) return null;
  const pane = first.pane ?? "";
  let info: Awaited<ReturnType<typeof api.terminalRun>>;
  try {
    const grid = lives.get(id)?.size?.() ?? firstGrid(pane);
    info = await api.terminalRun(cwd, grid.cols, grid.rows, run.command);
  } catch (e) {
    addToast(`Could not run the block: ${String(e)}`);
    return null;
  }
  const row = term.shells.find((s) => s.id === id);
  if (!row) return adoptRun(pane, info, run);
  // The old pty has ended; forgetting it on the Rust side cannot fail.
  void api.terminalClose(id).catch(() => {});
  const sink = sinks.get(id);
  sinks.delete(id);
  pending.delete(id);
  captures.delete(id);
  continuedTo.delete(id);
  earlyExits.delete(id);
  const live = lives.get(id);
  if (live) {
    lives.delete(id);
    lives.set(info.id, live);
    live.exitWritten = false;
    live.announce?.(run.command);
  }
  const capture = new RunCapture();
  for (const c of pending.get(info.id)?.chunks ?? []) capture.add(c);
  captures.set(info.id, capture);
  // In place: the component's handlers hold this row and read its id at each call.
  Object.assign(row, { id: info.id, pid: info.pid, shell: info.shell, cwd: info.cwd, title: info.shell, exit: null, run, mark: info.mark ?? null });
  prompted.delete(id);
  // What printed before now is replayed into the same xterm, after the header.
  if (sink) registerSink(info.id, sink);
  const dock = (term.docks[pane] ??= { open: true, collapsed: false, active: null });
  dock.active = info.id;
  dock.open = true;
  dock.collapsed = false;
  requestFocus(pane);
  return settleEarly(row);
}

/** A pty's answer for a block, as a new tab in `pane`'s dock, in front. */
function adoptRun(pane: string, info: Awaited<ReturnType<typeof api.terminalRun>>, run: RunState): ShellRow {
  const row: ShellRow = { ...info, title: info.shell, exit: null, pane, run };
  const capture = new RunCapture();
  for (const c of pending.get(row.id)?.chunks ?? []) capture.add(c);
  captures.set(row.id, capture);
  term.shells.push(row);
  term.docks[pane] ??= { open: true, collapsed: false, active: null };
  const dock = term.docks[pane];
  dock.active = row.id;
  dock.open = true;
  dock.collapsed = false;
  term.pane ??= pane;
  term.cwd ??= info.cwd;
  requestFocus(pane);
  return settleEarly(term.shells.find((s) => s.id === row.id)!);
}

/** An end reported before `terminal_run` had answered reaches the row now. */
function settleEarly(live: ShellRow): ShellRow {
  const early = earlyExits.get(live.id);
  if (early) {
    earlyExits.delete(live.id);
    live.exit = early;
    onRunEnd?.(live);
  }
  return live;
}

/** The ended run the store could not see end itself (Stop past its grace):
 *  the pty is gone, and the tab stays. */
export function markRunEnded(row: ShellRow, exit: NonNullable<ShellRow["exit"]>): void {
  if (row.exit) return;
  row.exit = exit;
  onRunEnd?.(row);
}

function tabTitle(row: ShellRow): string {
  return row.run?.title ?? row.title;
}

// ---- Agent commands (item 503) --------------------------------------------

/** The strip's view-only tabs have ids of their own, below every pty's. */
let nextAgentTab = -1;

/**
 * The Agent commands tabs to bring back, per project, by the pane's place: a
 * rebuilt workspace numbers its panes afresh, and the shell count it keeps
 * (`tabsStore.ts`) says only how many. In strip order.
 */
const AGENT_TABS_KEY = "nightloom.term.agentTabs";
type AgentTabs = Record<string, Record<string, string[]>>;

function loadAgentTabs(): AgentTabs {
  try {
    const v = JSON.parse(localStorage.getItem(AGENT_TABS_KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

function saveAgentTabs(): void {
  const here: Record<string, string[]> = {};
  for (const s of term.shells) {
    const at = app.tabs.panes.findIndex((p) => p.id === s.pane);
    if (s.agentChat && at >= 0) (here[at] ??= []).push(s.agentChat);
  }
  try {
    const all = loadAgentTabs();
    all[app.project?.id ?? ""] = here;
    localStorage.setItem(AGENT_TABS_KEY, JSON.stringify(all));
  } catch {
    /* no storage — the tabs last the session */
  }
}

/**
 * Item 1275's follow-up: the open Agent commands tabs, told to the app once
 * per change (a restore opens several in one go), so a chat's `terminals`
 * lists them and `read_terminal` reads a chat's recorded shell calls.
 */
let agentSyncQueued = false;
export function syncAgentTabs(): void {
  if (agentSyncQueued) return;
  agentSyncQueued = true;
  queueMicrotask(() => {
    agentSyncQueued = false;
    const tabs = term.shells.filter((s) => s.agentChat).map((s) => ({ chat: s.agentChat!, cwd: s.cwd }));
    try {
      void Promise.resolve(api.terminalAgentTabs(tabs)).catch(() => {});
    } catch {
      /* no app behind the window (a test's mock) */
    }
  });
}

/** The chat a pane shows now. */
export function chatOfPane(pane: string | null | undefined): string | null {
  const p = app.tabs.panes.find((x) => x.id === pane);
  const tab = p?.tabs.find((t) => t.id === p.active);
  return tab?.content.kind === "chat" ? (tab.content.session ?? null) : null;
}

/**
 * The view-only tab of a chat's commands: one per chat. Opened already, it
 * comes to the front wherever it is; otherwise it joins `pane`'s dock, or
 * the dock New terminal would use, or a new one under the focused pane.
 */
export function openAgentTab(chat: string, pane?: string | null, front = true, save = true): ShellRow {
  const known = term.shells.find((s) => s.agentChat === chat);
  if (known) {
    if (front) showShell(known);
    return known;
  }
  const key = pane ?? targetDock() ?? app.tabs.focused ?? "main";
  const row: ShellRow = {
    id: nextAgentTab--,
    shell: "Agent commands",
    title: "Agent commands",
    cwd: terminalCwd() ?? "",
    pid: null,
    exit: null,
    pane: key,
    agentChat: chat,
  };
  term.shells.push(row);
  term.docks[key] ??= { open: true, collapsed: false, active: null };
  const dock = term.docks[key];
  if (front || dock.active === null) {
    dock.active = row.id;
    dock.open = true;
    dock.collapsed = false;
  }
  term.pane ??= key;
  // The restore passes false: a save part way through would overwrite the
  // entries of the docks it has not reached.
  if (save) saveAgentTabs();
  syncAgentTabs();
  return term.shells.find((s) => s.id === row.id)!;
}

/** A tab to the front, its dock on screen. */
function showShell(row: ShellRow): void {
  const dock = dockAt(row.pane);
  if (!dock) return;
  dock.open = true;
  dock.collapsed = false;
  dock.active = row.id;
  requestFocus(row.pane!);
}

/**
 * ⌃` and the top bar's button (12c), on `targetDock()`: no dock → open
 * one with a shell; hidden → show it; collapsed → expand; not focused →
 * focus it; focused → hide it, shells kept.
 */
export async function toggleTerminal(): Promise<void> {
  const key = targetDock();
  const dock = dockAt(key);
  if (!key || !dock) {
    await newShell();
    return;
  }
  if (!dock.open) {
    dock.open = true;
    requestFocus(key);
    return;
  }
  if (dock.collapsed) {
    dock.collapsed = false;
    requestFocus(key);
    return;
  }
  if (term.focused !== key) {
    requestFocus(key);
    return;
  }
  hidePane(key);
}

/** The top bar's button and the palette's row: open the dock with the
 *  pane hidden or absent; a second click adds a shell (12a's tooltip). */
export async function openTerminalFromBar(): Promise<void> {
  const key = targetDock();
  const dock = dockAt(key);
  if (!key || !dock) {
    await newShell();
  } else if (dock.open && !dock.collapsed) {
    await newShell(key);
  } else {
    dock.open = true;
    dock.collapsed = false;
    requestFocus(key);
  }
}

/** Hide a dock; its shells keep running — and keep their screens: the
 *  dock stays mounted and is only not displayed (backlog 137), so the
 *  scrollback, and a `vim` or `less` in front, come back as they were.
 *  The composer gets the focus back through the normal tab order, not
 *  forced. */
export function hidePane(pane: string): void {
  const dock = term.docks[pane];
  if (dock) dock.open = false;
  if (term.focused === pane) term.focused = null;
}

/** A dock emptied: it goes, and the window's dock passes to one still
 *  there. */
function dropDockIfEmpty(pane: string): void {
  if (term.shells.some((s) => s.pane === pane)) return;
  delete term.docks[pane];
  if (term.focused === pane) term.focused = null;
  if (term.pane === pane) term.pane = Object.keys(term.docks)[0] ?? null;
  if (term.shells.length === 0) term.cwd = null;
}

/** The front shell of a dock after `gone` left it: its neighbour in the
 *  strip, or none. */
function nextActive(pane: string, gone: number, at: number): void {
  const dock = term.docks[pane];
  if (!dock || dock.active !== gone) return;
  const rest = shellsIn(pane);
  const next = rest[Math.min(at, rest.length - 1)];
  dock.active = next ? next.id : null;
}

/** The strip's × on a tab, ⌘W with the terminal focused: the shell ends
 *  (the running dot was the warning; nothing is asked, blocker 041's
 *  rule). Closing a dock's last shell closes the dock. */
export function closeShell(id: number): void {
  const i = term.shells.findIndex((s) => s.id === id);
  if (i < 0) return;
  const pane = term.shells[i].pane ?? "";
  const at = shellsIn(pane).findIndex((s) => s.id === id);
  const gone = term.shells[i];
  term.shells.splice(i, 1);
  sinks.delete(id);
  pending.delete(id);
  captures.delete(id);
  prompted.delete(id);
  continuedTo.delete(id);
  dropLive(id);
  // A view-only tab has no pty to close.
  // Gone with its pane (a project switch) it is still wanted on the way back.
  if (gone.agentChat) {
    if (app.tabs.panes.some((p) => p.id === pane)) saveAgentTabs();
    syncAgentTabs();
  } else void api.terminalClose(id).catch(() => {});
  // Nothing is asked (blocker 041), but nothing goes half-way unsaid either.
  if (gone.run && !runEnded(gone)) addToast(`Closed "${gone.run.title}" while it ran: it was ended, and nothing was sent to the chat.`);
  // Item 1197: what waited on this tab goes with it, said aloud.
  const waiting = gone.queue?.length ?? 0;
  if (waiting > 0) addToast(`Closed "${tabTitle(gone)}": ${waiting === 1 ? "the command queued after it was" : `the ${waiting} commands queued after it were`} not run.`);
  nextActive(pane, id, at);
  if (shellsIn(pane).length === 0) dropDockIfEmpty(pane);
  else requestFocus(pane);
}

/**
 * Item 1325: a shell of its own outside every dock — Settings → Accounts draws it under the row whose Sign in
 * opened it. `cwd` must be a folder. Null (and a toast) when the pty would not start.
 */
export async function openLooseShell(cwd: string, cols = 80, rows = 12): Promise<ShellRow | null> {
  void initTerminalEvents();
  try {
    const info = await api.terminalOpen(cwd, cols, rows);
    const row: ShellRow = { ...info, title: info.shell, exit: earlyExits.get(info.id) ?? null };
    earlyExits.delete(info.id);
    term.loose.push(row);
    return term.loose[term.loose.length - 1];
  } catch (e) {
    addToast(`Could not open a shell: ${String(e)}`);
    return null;
  }
}

/** Item 1325 review: whether the keyboard is in a loose shell's terminal (Settings' sign-in terminal), which then
 *  owns the keys Settings and the window would otherwise take. */
export function looseFocused(active: Element | null = typeof document !== "undefined" ? document.activeElement : null): boolean {
  if (!active) return false;
  return term.loose.some((s) => lives.get(s.id)?.host.contains(active) ?? false);
}

/** Item 1325: a loose shell ends — its pty, its xterm, its queued bytes. */
export function closeLooseShell(id: number): void {
  const i = term.loose.findIndex((s) => s.id === id);
  if (i < 0) return;
  term.loose.splice(i, 1);
  sinks.delete(id);
  pending.delete(id);
  prompted.delete(id);
  dropLive(id);
  void api.terminalClose(id).catch(() => {});
}

/**
 * Item 1325: a loose shell becomes an ordinary tab in the window's dock (or a new one under the focused
 * pane), in front, the dock open — the pty, the program and the xterm's scrollback all carry on. False when
 * it is not a loose shell or there is no pane to dock it under.
 */
export function dockLooseShell(id: number): boolean {
  const i = term.loose.findIndex((s) => s.id === id);
  if (i < 0) return false;
  const key = targetDock() ?? app.tabs.focused ?? app.tabs.panes[0]?.id ?? null;
  if (!key) return false;
  const [row] = term.loose.splice(i, 1);
  row.pane = key;
  term.shells.push(row);
  term.docks[key] ??= { open: true, collapsed: false, active: null };
  const dock = term.docks[key];
  dock.active = row.id;
  dock.open = true;
  dock.collapsed = false;
  term.pane ??= key;
  requestFocus(key);
  return true;
}

/** A dock's own ×: its shells end, the dock goes. */
export function closePane(pane: string): void {
  for (const s of shellsIn(pane)) closeShell(s.id);
}

/**
 * A dock's pane went (its last tab closed, board 9d): its shells end,
 * nothing is asked — the running dot was the warning (blocker 041). Called
 * whenever the workspace changes; a no-op while every dock's pane is
 * still there.
 */
export function dockPaneCheck(): void {
  for (const pane of Object.keys(term.docks)) {
    if (app.tabs.panes.some((p) => p.id === pane)) continue;
    // A running block outlives the chat's tab (item 503): its output still
    // goes to its chat, so its tab moves to a pane that is still there.
    const stay = app.tabs.panes[0]?.id;
    if (stay) {
      for (const s of shellsIn(pane)) {
        if (s.run && !s.run.finished) moveShell(s.id, stay);
      }
    }
    if (term.docks[pane]) closePane(pane);
  }
}

/**
 * A shell's tab dropped on a pane (blocker 155): the shell goes to that
 * pane's dock — a new dock there if it has none, so two terminals stand
 * side by side; the dock it left keeps its other shells, or goes if it
 * was the last (then the drag moved the dock, blocker 189's 12b). The pty
 * and the process run on; the xterm is kept across the re-mount.
 */
export function moveShell(id: number, to: string): void {
  const row = term.shells.find((s) => s.id === id);
  if (!row || row.pane === to) return;
  const from = row.pane ?? "";
  const at = shellsIn(from).findIndex((s) => s.id === id);
  // Last in its strip, whichever dock it lands in; the dock it lands in
  // shows, expanded, with it in front.
  term.shells.splice(
    term.shells.findIndex((s) => s.id === id),
    1,
  );
  row.pane = to;
  term.shells.push(row);
  term.docks[to] ??= { open: true, collapsed: false, active: null };
  const dock = term.docks[to];
  dock.active = id;
  dock.open = true;
  dock.collapsed = false;
  nextActive(from, id, at);
  const wasWindows = term.pane === from;
  dropDockIfEmpty(from);
  if (wasWindows && !term.docks[from]) term.pane = to;
  if (row.agentChat) saveAgentTabs();
  requestFocus(to);
}

/** A drop of a shell's tab on a pane or its strip: which shell (the
 *  drag's data, or the mirror when a synthetic event carries none), into
 *  that pane's dock. */
export function draggedShell(e: DragEvent, pane: string): void {
  const raw = e.dataTransfer?.getData(TERM_DRAG);
  const id = raw ? Number(raw) : term.dragging;
  term.dragging = null;
  if (id !== null && Number.isFinite(id)) moveShell(id, pane);
}

/** The drop zone's caption over a pane while a shell's tab is dragged. */
export function dropLabel(pane: string): string {
  const row = term.shells.find((s) => s.id === term.dragging);
  if (!row) return "dock the terminal here";
  if (row.pane === pane) return "the terminal is here";
  if (term.docks[pane]) return "add to this pane's terminal";
  return shellsIn(row.pane ?? "").length > 1 ? "a second terminal here" : "dock the terminal here";
}

/** A click on an exited tab restarts the shell in the same folder (12c),
 *  in the same slot of the same strip. Resolves with the new shell's id. */
export async function restartShell(id: number): Promise<number | null> {
  const i = term.shells.findIndex((s) => s.id === id);
  if (i < 0) return null;
  const old = term.shells[i];
  if (!old.exit) {
    selectShell(id);
    return null;
  }
  const pane = old.pane ?? "";
  try {
    const grid = firstGrid(pane);
    const info = await api.terminalOpen(old.cwd, grid.cols, grid.rows);
    const row: ShellRow = { ...info, title: info.shell, exit: null, pane };
    // The dead one's pty is already gone; forgetting it on the Rust side
    // is a courtesy that can never fail.
    void api.terminalClose(old.id).catch(() => {});
    sinks.delete(old.id);
    pending.delete(old.id);
    prompted.delete(old.id);
    dropLive(old.id);
    const j = term.shells.findIndex((s) => s.id === id);
    term.shells.splice(j < 0 ? term.shells.length : j, j < 0 ? 0 : 1, row);
    const dock = term.docks[pane];
    if (dock) dock.active = row.id;
    requestFocus(pane);
    return row.id;
  } catch (e) {
    addToast(`Could not restart the shell: ${String(e)}`);
    return null;
  }
}

/** Keys typed into an ended tab while its new shell opens, by the ended id. */
const continuing = new Map<number, string[]>();
/** A block's ended tab → the shell opened beside it, for the keys after. */
const continuedTo = new Map<number, number>();

/** What `terminal_write` says when the program has ended (terminal.rs
 *  `GONE`): the keys are carried to a new shell, not toasted (529). */
export const SHELL_GONE = "the shell's terminal is gone";

/** How long a write that found the pty dead waits for its exit event. */
const EXIT_WAIT_MS = 2000;

async function exited(id: number): Promise<ShellRow | undefined> {
  const t0 = Date.now();
  for (;;) {
    const row = term.shells.find((s) => s.id === id);
    if (!row || row.exit || Date.now() - t0 >= EXIT_WAIT_MS) return row;
    await new Promise((r) => setTimeout(r, 25));
  }
}

/**
 * Keys typed into a tab whose shell has ended (backlog 529: he typed after
 * a `cd` block and got "the shell's terminal is gone"). A plain shell's tab
 * restarts in place, as its click does; a block's tab keeps its output and
 * a new shell opens beside it, in the folder the block ended in (the
 * block's own when it left no record). Every key goes to the new shell, in
 * order, the first included — also when it was the write that found the
 * pty dead before the exit event came (`SHELL_GONE`); keys typed into the
 * block's tab later go to the same shell while it lives.
 */
export async function continueEnded(id: number, data: string): Promise<void> {
  const held = continuing.get(id);
  if (held) {
    held.push(data);
    return;
  }
  const keys = [data];
  continuing.set(id, keys);
  try {
    const old = await exited(id);
    if (!old || old.agentChat) return;
    if (!old.exit) {
      addToast(`${old.title}: ${SHELL_GONE}`);
      return;
    }
    let to: number | null = null;
    const before = continuedTo.get(id);
    const next = before !== undefined ? term.shells.find((s) => s.id === before && !s.exit) : undefined;
    if (next) {
      to = next.id;
      selectShell(to);
    } else if (!old.run || old.run.hosted) to = await restartShell(id);
    else {
      const pane = old.pane ?? "";
      const cwd = (await api.terminalRunCwd(id).catch(() => null)) ?? old.cwd;
      try {
        const grid = firstGrid(pane);
        const info = await api.terminalOpen(cwd, grid.cols, grid.rows);
        const row: ShellRow = { ...info, title: info.shell, exit: null, pane };
        const i = term.shells.findIndex((s) => s.id === id);
        term.shells.splice(i < 0 ? term.shells.length : i + 1, 0, row);
        const dock = term.docks[pane];
        if (dock) dock.active = row.id;
        requestFocus(pane);
        to = row.id;
        continuedTo.set(id, to);
      } catch (e) {
        addToast(`Could not open a shell: ${String(e)}`);
      }
    }
    // `keys` grows while these are awaited; the loop reads its length.
    if (to !== null) for (const k of keys) await api.terminalWrite(to, k).catch(() => {});
  } finally {
    continuing.delete(id);
  }
}

export function selectShell(id: number): void {
  const row = term.shells.find((s) => s.id === id);
  const dock = dockAt(row?.pane);
  if (!row || !dock) return;
  dock.active = id;
  dock.collapsed = false;
  requestFocus(row.pane!);
}

/** ⌘⇧] / ⌘⇧[ — the next or previous tab of a dock, wrapping. */
export function stepShell(pane: string, dir: 1 | -1): void {
  const list = shellsIn(pane);
  const n = list.length;
  if (n === 0) return;
  const i = list.findIndex((s) => s.id === term.docks[pane]?.active);
  const j = ((i < 0 ? 0 : i) + dir + n) % n;
  selectShell(list[j].id);
}

export function setHeight(px: number, columnHeight: number): void {
  term.height = clampHeight(px, columnHeight);
}

/** The grip's release: keep the height. Double-click: back to the default. */
export function saveHeight(): void {
  try {
    localStorage.setItem(TERM_HEIGHT_KEY, String(term.height));
  } catch {
    /* no storage — the height lasts the session */
  }
}

export function resetHeight(): void {
  term.height = TERM_DEFAULT_HEIGHT;
  try {
    localStorage.removeItem(TERM_HEIGHT_KEY);
  } catch {
    /* as above */
  }
}

/**
 * The tab chords while a terminal has the keyboard (board 12c): ⌘T a
 * new shell, ⌘W close this one, ⌘⇧] / ⌘⇧[ the next and previous — in the
 * focused dock. On macOS they are File and View menu items (099's tabs)
 * and arrive as `menu` commands, so this takes them there — before the
 * tab flow — whenever a front shell has the focus; elsewhere the dock's
 * own key handler does the same from the keydown.
 */
export function takeMenuCommand(id: string): boolean {
  // Item 1325 review: Settings' inline sign-in terminal has the keyboard — the tab chords are its, never the chat
  // tabs' behind Settings (⌘W must not close a chat tab there).
  if (looseFocused()) return id === "new_tab" || id === "close_tab" || id === "next_tab" || id === "prev_tab";
  const pane = term.focused;
  const dock = dockAt(pane);
  if (!pane || !dock || !dock.open || dock.collapsed) return false;
  switch (id) {
    case "new_tab":
      void newShell(pane);
      return true;
    case "close_tab":
      if (dock.active !== null) closeShell(dock.active);
      return true;
    case "next_tab":
      stepShell(pane, 1);
      return true;
    case "prev_tab":
      stepShell(pane, -1);
      return true;
    default:
      return false;
  }
}
menuInterceptors.push(takeMenuCommand);

export function toggleCollapsed(pane: string): void {
  const dock = term.docks[pane];
  if (!dock) return;
  dock.collapsed = !dock.collapsed;
  if (!dock.collapsed) requestFocus(pane);
  else if (term.focused === pane) term.focused = null;
}

/**
 * The workspace's keeper counts each pane's shells into the stored
 * workspace, and a launch reopens them — fresh shells in the project's
 * folder, the old ones having died with the app (nightshift backlog 201).
 * Registered, since `state.svelte.ts` cannot import this module.
 */
registerTerminalHooks({
  // A run's tab does not come back: its process died with the app, and a
  // bare shell in its place would be a tab he never opened (item 503).
  count: (pane) => shellsIn(pane).filter((s) => !s.run).length,
  any: () => term.shells.length > 0,
  open: async (pane, n) => {
    // The Agent commands tabs first: they rebuild from the chats' logs.
    const place = app.tabs.panes.findIndex((p) => p.id === pane);
    const agents = (loadAgentTabs()[app.project?.id ?? ""]?.[place] ?? []).slice(0, n);
    for (const chat of agents) openAgentTab(chat, pane, false, false);
    for (let i = agents.length; i < n; i++) {
      if (!(await newShell(pane))) return;
    }
  },
});
