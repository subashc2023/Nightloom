/**
 * Run on a reply's command block (nightshift item 503, 2026-11-04): the calls.
 * A click opens the dock under the chat's pane, a tab named for the command,
 * and runs the block in a new pty under his login shell. When it ends the chat
 * it came from gets a message with the command, the code and the output, drawn
 * as a card (`RanCard.svelte`); `shellRun.ts` holds the pure rules, and its
 * `routeRun` says where the message goes. His click is the approval: nothing
 * asks first and nothing previews (his words: "sent directly to the model").
 *
 * Quitting the app while a block runs: the pty dies with the app, nothing is
 * sent, and no tab comes back. A half-run's output never reaches a chat
 * unless he asked, with Send output so far or Stop.
 */
import * as api from "./api";
import {
  addToast,
  app,
  asideAsking,
  asideOf,
  followUpAside,
  injectIntoTurn,
  runDrainNow,
  sendQueuedInBackground,
  turnChatRef,
} from "./state.svelte";
import { chatName } from "./notify";
import { asideDraftKey } from "./asides";
import { enqueueMessage, readDraft } from "./drafts.svelte";
import {
  chatOfPane,
  dockAt,
  HOST_WAIT_MS,
  hostable,
  hostRun,
  markRunEnded,
  releaseHosted,
  openRunShell,
  registerRunEnd,
  reuseRunShell,
  runCapture,
  term,
  terminalCwd,
} from "./terminal.svelte";
import { auth, probeAuth } from "./claudeAuth.svelte";
import type { ShellRow } from "./terminal";
import { pickRunTab, ranMessage, routeRun, runStatus, runTabTitle, type TabPick } from "./shellRun";

/** How long Stop's ⌃C has before the tab's process is killed. */
export const STOP_GRACE_MS = 1500;
/** When Stop sends its ⌃C a second time (item 861): a ⌃C that lands as a
 *  looping block starts its next command can be lost (bash 3.2, item 852),
 *  and a second one lets the block's own ⌃C handling run before the kill. */
export const STOP_RESEND_MS = 750;

/** Where a block came from, read when he clicks and held by the run. */
export interface RunFrom {
  chat: string | null;
  /** The aside thread it was drawn in, if any. */
  aside?: number | null;
}

interface Source extends RunFrom {
  /** A New chat's first turn has no id yet: the turn learns it. */
  turnChat: () => string | null;
  /** The engine and project it ran under. */
  engine: string | null;
  project: string | null;
  projectName: string | null;
  name: string | null;
}
const sources = new Map<number, Source>();

/** The pane to open under: the one showing that chat, else the focused one. */
function paneFor(chat: string | null): string {
  const shown = chat ? app.tabs.panes.find((p) => chatOfPane(p.id) === chat) : null;
  return shown?.id ?? app.tabs.focused ?? app.tabs.panes[0]?.id ?? "main";
}

/** The chat's folder, or, as the Sign in tab does, the home folder. */
async function folder(): Promise<string | null> {
  const cwd = terminalCwd();
  if (cwd) return cwd;
  return auth.home ?? (await probeAuth())?.home ?? null;
}

/** Where a block came from and where it runs, fixed at his click (a queued one keeps them). */
interface Held {
  source: Source;
  cwd: string;
}

async function hold(from: RunFrom): Promise<Held | null> {
  const cwd = await folder();
  if (!cwd) {
    addToast("No folder to run this in: the chat has none, and the home folder could not be read.");
    return null;
  }
  const session = app.sessions.find((s) => s.id === from.chat);
  const source: Source = {
    ...from,
    turnChat: turnChatRef(),
    engine: app.connection?.engine ?? null,
    project: app.project?.id ?? null,
    projectName: app.project?.name ?? null,
    name: session ? chatName(session.title, session.first_user) : null,
  };
  return { source, cwd };
}

/** Item 1197: Runs taking a tab right now (the pty is starting), by the tab's id. */
const claiming = new Set<number>();

/** The tab a block from `chat` would go to, and what it would do there (item
 *  1197); with the block's folder, whether his idle shell takes it (1202). */
function pickFor(chat: string | null, cwd: string | null = null): { pane: string; pick: TabPick } {
  const pane = paneFor(chat);
  const active = dockAt(pane)?.active;
  const row = active == null ? undefined : term.shells.find((s) => s.id === active);
  return { pane, pick: pickRunTab(row, row ? claiming.has(row.id) : false, cwd !== null && hostable(row, cwd)) };
}

/** Whether a block from `chat` gets Queue: the tab it would go to is running a block (item 1197). */
export function canQueue(chat: string | null): boolean {
  return pickFor(chat).pick.kind === "busy";
}

/** A block into a tab: the one named (reused), else a new tab in `pane`'s dock. */
async function start(command: string, held: Held, pane: string, reuse: number | null): Promise<ShellRow | null> {
  const state = { command, title: runTabTitle(command), note: null, stopped: false, finished: false };
  let row: ShellRow | null;
  if (reuse !== null) {
    claiming.add(reuse);
    try {
      const tab = term.shells.find((s) => s.id === reuse);
      // Item 1202: a live shell of his takes the block at its prompt (a queued
      // one waits for the prompt to come back); an ended tab gets a new pty.
      const live = !!tab && !tab.exit && !!tab.mark;
      row =
        (live ? await hostRun(reuse, held.cwd, state, tab.run?.hosted ? HOST_WAIT_MS : 0) : await reuseRunShell(reuse, held.cwd, state)) ??
        (await openRunShell(pane, held.cwd, state));
    } finally {
      claiming.delete(reuse);
    }
  } else row = await openRunShell(pane, held.cwd, state);
  if (row) sources.set(row.id, held.source);
  // A `true` can have ended before the source was recorded.
  if (row?.run && (row.exit || row.run.ended) && !row.run.finished) void finish(row);
  return row;
}

/** The click on Run: the front tab when nothing runs in it (item 1197), else a new tab, as before. */
export async function runBlock(command: string, from: RunFrom): Promise<ShellRow | null> {
  const held = await hold(from);
  if (!held) return null;
  const { pane, pick } = pickFor(from.chat, held.cwd);
  return start(command, held, pane, pick.kind === "reuse" || pick.kind === "host" ? pick.id : null);
}

/** Queued blocks' sources, by their key; the rows themselves sit on the tab (`ShellRow.queue`). */
const waiting = new Map<number, Held>();
let nextKey = 1;

/**
 * The click on Queue (item 1197, his words: "queues it by sending it in the
 * terminal that's alr running to make it happen after"). Not typed ahead into
 * the pty, where the running program could read it: held here, on the tab, and
 * started in that tab when its block ends. If the tab stopped being busy by the
 * click, it is a Run.
 */
export async function queueBlock(command: string, from: RunFrom): Promise<void> {
  const held = await hold(from);
  if (!held) return;
  const { pane, pick } = pickFor(from.chat, held.cwd);
  if (pick.kind !== "busy") {
    await start(command, held, pane, pick.kind === "reuse" || pick.kind === "host" ? pick.id : null);
    return;
  }
  const row = term.shells.find((s) => s.id === pick.id);
  if (!row) return;
  const key = nextKey++;
  waiting.set(key, held);
  (row.queue ??= []).push({ key, command, title: runTabTitle(command) });
  // Seen queued: its dock comes up with the busy tab in front.
  const dock = dockAt(row.pane);
  if (dock) {
    dock.open = true;
    dock.collapsed = false;
    dock.active = row.id;
  }
}

/** The × on a queued command: it is dropped, never run. */
export function cancelQueued(id: number, key: number): void {
  const row = term.shells.find((s) => s.id === id);
  if (!row?.queue) return;
  row.queue = row.queue.filter((q) => q.key !== key);
  waiting.delete(key);
}

/** A block ended in `row`: the next queued one starts in the same tab; Stop cancels them all. */
function startNext(row: ShellRow): void {
  const q = row.queue;
  if (!q?.length) return;
  if (row.run?.stopped) {
    for (const r of q) waiting.delete(r.key);
    row.queue = [];
    addToast(`Stopped "${row.run.title}": ${q.length === 1 ? "the command queued after it was" : `the ${q.length} commands queued after it were`} not run.`);
    return;
  }
  const next = q[0];
  const held = waiting.get(next.key);
  row.queue = q.slice(1);
  waiting.delete(next.key);
  if (!held) return startNext(row);
  void start(next.command, held, row.pane ?? paneFor(held.source.chat), row.id);
}

/**
 * Whether the chat is still there. Only the project open now is listed here,
 * so a chat of another project counts as there: he switched, he did not delete.
 */
function chatExists(chat: string, src: Source): boolean {
  if (src.project !== (app.project?.id ?? null)) return true;
  return (
    chat === app.activeSessionId ||
    !!app.background[chat] ||
    app.parked?.session === chat ||
    app.sessions.some((s) => s.id === chat)
  );
}

function chatLabel(s: Source): string {
  return s.name ? `"${s.name}"` : "its chat";
}

/** The message to the chat the block came from; the tab says what became of it. */
async function send(row: ShellRow, how: Parameters<typeof runStatus>[0]): Promise<void> {
  const run = row.run;
  const src = sources.get(row.id);
  if (!run || !src) return;
  const capture = runCapture(row.id);
  const output = capture ? capture.take() : "";
  const text = ranMessage({ command: run.command, status: runStatus(how), output });
  const chat = src.chat ?? src.turnChat();
  const exists = chat ? chatExists(chat, src) : false;
  const aside = chat && src.aside != null ? asideOf(chat, src.aside) : null;
  const route = routeRun({
    chat,
    exists,
    aside: aside !== null,
    asideGone: src.aside != null && aside === null,
    queued: !!chat && readDraft(chat).queue.length > 0,
    open: app.activeSessionId,
    busy: app.busy && !app.parked,
    runningElsewhere: !!chat && (!!app.background[chat] || app.parked?.session === chat),
    engine: src.engine,
  });
  switch (route.kind) {
    case "gone":
      // The tab keeps what the grid drew; the capture is spent, so the words
      // are kept for nothing but what is on screen, and it says so.
      run.note = "Not sent: the chat this came from is gone. The output stays in this tab.";
      addToast(`"${run.title}" ended, but the chat it came from is gone: its output stays in the terminal tab.`);
      return;
    case "aside-gone":
      run.note = "Not sent: the aside this came from is gone. The output stays in this tab.";
      addToast(`"${run.title}" ended, but the aside it came from is gone: its output stays in the terminal tab.`);
      return;
    case "aside": {
      const key = asideDraftKey(aside!);
      if (app.activeSessionId === chat && !asideAsking(aside) && !aside!.draft) {
        run.note = "Sent to the aside.";
        await followUpAside(text, aside);
      } else {
        enqueueMessage(key, text, []);
        run.note = "Waiting in the aside's queue.";
      }
      return;
    }
    case "send": {
      const q = enqueueMessage(chat!, text, []);
      const waiting = "Waiting in this chat's queue: a turn can't start right now.";
      const queuedStill = () => readDraft(chat!).queue.some((r) => r.id === q.id);
      // A drain takes its row at once, then awaits the whole send.
      const drained = runDrainNow();
      run.note = queuedStill() ? waiting : "Sent to this chat.";
      await drained;
      // A failed send gives the row back.
      if (queuedStill()) run.note = waiting;
      return;
    }
    case "inject": {
      const q = enqueueMessage(chat!, text, []);
      run.note = "Queued for the running turn.";
      void injectIntoTurn(chat!, q);
      return;
    }
    case "background": {
      enqueueMessage(chat!, text, []);
      const went = await sendQueuedInBackground(
        { chat, pendingKey: null },
        { pendingMode: "normal", pendingKind: app.pendingKind, project: src.project, projectName: src.projectName, name: src.name },
        true,
      );
      const still = readDraft(chat!).queue.some((q) => q.text === text);
      run.note = went && !still ? `Sent to ${chatLabel(src)}.` : `Waiting in the queue of ${chatLabel(src)}.`;
      if (still) addToast(`"${run.title}" ended: its output is waiting in the queue of ${chatLabel(src)}.`);
      return;
    }
    case "queue":
      enqueueMessage(chat!, text, []);
      run.note = `Waiting in the queue of ${chatLabel(src)}, behind what is already there or the turn it is running.`;
      return;
  }
}

/** The block ended, however: once. */
async function finish(row: ShellRow): Promise<void> {
  const run = row.run;
  // Its source is written just after `terminal_run` answers; a block that
  // ended first is finished by `runBlock`.
  if (!run || run.finished || !sources.has(row.id)) return;
  run.finished = true;
  // `send` reads the capture and the source before its first await; the next
  // queued block (item 1197) may take the tab while the message is on its way.
  const id = row.id;
  const sent = send(row, { stopped: run.stopped, exit: run.hosted ? (run.ended ?? row.exit) : row.exit });
  sources.delete(id);
  startNext(row);
  await sent;
}
registerRunEnd((row) => void finish(row));

/** The tab's Send output so far: the message goes, the block runs on, and its
 *  end sends only what came after. */
export async function sendSoFar(id: number): Promise<void> {
  const row = term.shells.find((s) => s.id === id);
  if (!row?.run || row.run.finished) return;
  // Nothing since the last one, a double click among them: not a turn's worth.
  if (runCapture(id)?.empty) {
    row.run.note = "Nothing new to send yet.";
    return;
  }
  await send(row, { soFar: true });
}

/** The tab's Stop: ⌃C, again at `STOP_RESEND_MS` if it is still running, and
 *  past the grace the process is killed. What ran is sent, with "stopped by
 *  you"; the tab stays. */
export async function stopRun(id: number): Promise<void> {
  const row = term.shells.find((s) => s.id === id);
  if (!row?.run || row.run.finished || row.exit || row.run.ended) return;
  row.run.stopped = true;
  void api.terminalWrite(id, "\u0003").catch(() => {});
  setTimeout(() => {
    const now = term.shells.find((s) => s.id === id);
    // A block in his shell that has ended: a second ⌃C would hit his prompt.
    if (!now || now.exit || now.run?.ended || now.run?.finished) return;
    void api.terminalWrite(id, "\u0003").catch(() => {});
  }, STOP_RESEND_MS);
  setTimeout(() => {
    const now = term.shells.find((s) => s.id === id);
    if (!now || now.exit) return;
    // Item 1202: a block typed into his own shell is never ended by killing
    // the shell; past the grace it is let go, "stopped by you", and what it
    // printed goes to the chat.
    if (now.run?.hosted) {
      if (!now.run.ended && !now.run.finished) releaseHosted(now);
      return;
    }
    void api.terminalClose(id).catch(() => {});
    markRunEnded(now, { code: null, signal: "SIGKILL" });
  }, STOP_GRACE_MS);
}
