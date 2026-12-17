/**
 * Item 1325: Settings → Accounts' sign-in terminal, drawn just below the row whose Sign in opened it (his
 * ask: "if just below that like Gemini section, in the settings itself, if the terminal opens up there").
 *
 * - The terminal is a loose shell (`terminal.svelte.ts` `openLooseShell`): a real pty and the Terminal
 *   tab's own xterm (`TerminalShell`), listed in no dock.
 * - It closes itself once the row reads Signed in (`settleSignIns`), and the row says so for a few seconds.
 * - Settings closing while it still runs never ends the sign-in: the shell becomes an ordinary terminal tab
 *   (`handOffSignIns`, from SettingsModal's teardown) with a toast saying where it went. Leaving Accounts
 *   for another Settings pane keeps it here, and coming back shows it again.
 * - A second Sign in while one is open goes to the open one (no second terminal).
 * - Codex (ChatGPT) signs in through the browser and never opens a terminal; no row's Install opens one
 *   (Nightloom does not install the CLIs — the rows show Copy buttons).
 */
import { addToast } from "../state.svelte";
import type { AccountId } from "./accountsPane";

export interface InlineSignIn {
  /** The loose shell's id. */
  shell: number;
  /** When it opened (ms), for the tests and the row's ordering. */
  at: number;
}

export const signInTerms = $state({
  open: { claude: null, codex: null, gemini: null } as Record<AccountId, InlineSignIn | null>,
  /** The short line a closed-on-success terminal leaves under its row. */
  done: { claude: null, codex: null, gemini: null } as Record<AccountId, string | null>,
  /** Bumped to ask the open terminal to take the keyboard (a second Sign in). */
  focusTick: 0,
});

const NAMES: Record<AccountId, string> = { claude: "Claude", codex: "ChatGPT", gemini: "Gemini" };
/** How long "Signed in" stays under the row after the terminal closes. */
export const DONE_LINE_MS = 6_000;
const doneTimers: Partial<Record<AccountId, ReturnType<typeof setTimeout>>> = {};

async function store() {
  // Loaded here, not at the top: `state.svelte` loads this file's importers at start-up, and the terminal
  // store reaches into `state.svelte` as it loads (the same reason `claudeAuth.svelte.ts` waits).
  return import("../terminal.svelte");
}

/** Whether `id`'s inline terminal is open and its shell still listed (not docked, not closed). */
export async function hasInline(id: AccountId): Promise<boolean> {
  const o = signInTerms.open[id];
  if (!o) return false;
  const { term } = await store();
  if (term.loose.some((s) => s.id === o.shell)) return true;
  signInTerms.open[id] = null;
  return false;
}

/** A second Sign in: the open terminal takes the keyboard. True when there was one. */
export async function focusInline(id: AccountId): Promise<boolean> {
  if (!(await hasInline(id))) return false;
  signInTerms.focusTick++;
  return true;
}

/**
 * Open `id`'s sign-in terminal below its row and type `line` into it. `at` is the folder it opens in
 * (the project's when there is one, else his home). False when the pty would not start or the line
 * could not be typed (the shell is then closed again).
 */
export async function openInline(id: AccountId, at: string | null, line: string): Promise<boolean> {
  if (await focusInline(id)) return true;
  const t = await store();
  const api = await import("../api");
  let cwd = t.terminalCwd() ?? at;
  if (!cwd) {
    try {
      const { homeDir } = await import("@tauri-apps/api/path");
      cwd = await homeDir();
    } catch {
      cwd = null;
    }
  }
  if (!cwd) {
    addToast("No folder to open the sign-in terminal in.");
    return false;
  }
  const row = await t.openLooseShell(cwd);
  if (!row) return false;
  try {
    // Enter is a carriage return, as xterm sends it.
    await api.terminalWrite(row.id, `${line}\r`);
  } catch (e) {
    t.closeLooseShell(row.id);
    addToast(`Could not type the sign-in into the terminal: ${String(e)}`);
    return false;
  }
  clearTimeout(doneTimers[id]);
  signInTerms.done[id] = null;
  signInTerms.open[id] = { shell: row.id, at: Date.now() };
  return true;
}

/** His Close on the inline terminal: the shell ends (a running sign-in is asked about first, in the view). */
export async function closeInline(id: AccountId): Promise<void> {
  const o = signInTerms.open[id];
  if (!o) return;
  signInTerms.open[id] = null;
  (await store()).closeLooseShell(o.shell);
}

/** His "Open as a tab": the sign-in carries on in a terminal tab. */
export async function dockInline(id: AccountId): Promise<boolean> {
  const o = signInTerms.open[id];
  if (!o) return false;
  if (!(await store()).dockLooseShell(o.shell)) return false;
  signInTerms.open[id] = null;
  return true;
}

/**
 * The rows read Signed in: each open inline terminal whose row is now signed in closes, and leaves a
 * short line. `signedIn` says, per row, whether its sign-in is done (the row's own reading).
 */
export async function settleSignIns(signedIn: Partial<Record<AccountId, boolean>>): Promise<void> {
  for (const id of Object.keys(signInTerms.open) as AccountId[]) {
    const o = signInTerms.open[id];
    if (!o || signedIn[id] !== true) continue;
    signInTerms.open[id] = null;
    (await store()).closeLooseShell(o.shell);
    signInTerms.done[id] = `Signed in to ${NAMES[id]}. The sign-in terminal closed.`;
    clearTimeout(doneTimers[id]);
    doneTimers[id] = setTimeout(() => (signInTerms.done[id] = null), DONE_LINE_MS);
  }
}

/**
 * Settings closed: never end a sign-in he has not finished. A terminal still running becomes an ordinary
 * terminal tab, said in a toast; one whose program already ended is closed (nothing left to finish).
 */
export async function handOffSignIns(): Promise<void> {
  const t = await store();
  for (const id of Object.keys(signInTerms.open) as AccountId[]) {
    const o = signInTerms.open[id];
    if (!o) continue;
    const row = t.term.loose.find((s) => s.id === o.shell);
    if (!row) {
      signInTerms.open[id] = null;
      continue;
    }
    if (row.exit) {
      signInTerms.open[id] = null;
      t.closeLooseShell(o.shell);
      continue;
    }
    if (t.dockLooseShell(o.shell)) {
      signInTerms.open[id] = null;
      addToast(`Your ${NAMES[id]} sign-in moved to a terminal tab, so it keeps going.`);
    } else {
      // No pane to dock it under: it stays here, running, and Settings → Accounts shows it again.
      addToast(`Your ${NAMES[id]} sign-in is still running; reopen Settings → Accounts to finish it.`);
    }
  }
}

/** For tests: back to the start. */
export function resetSignInTermsForTest(): void {
  for (const id of Object.keys(signInTerms.open) as AccountId[]) {
    signInTerms.open[id] = null;
    signInTerms.done[id] = null;
    clearTimeout(doneTimers[id]);
  }
  signInTerms.focusTick = 0;
}
