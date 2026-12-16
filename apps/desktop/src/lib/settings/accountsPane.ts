/**
 * Settings → Accounts (nightshift item 1120): one row per subscription the app
 * signs in to — Claude (Claude Code CLI) and ChatGPT (Codex CLI) — and what
 * each row says and offers. His words: "I dont see anywhere in settings where
 * i actually conrtol whether i'm logged into my cladue subscription".
 *
 * This module is the pure part: a status read → a row model (state label,
 * tone, actions, hint), the Sign out confirm's words, the install hint split
 * into copyable lines, and the read/sign-out plumbing with its deadline and
 * its stale-answer guard. `AccountsPane.svelte` is a thin view over it; the
 * usage pass is `nightshift-code/notes/runner-design/1120-usage-pass-accounts-2026-12-03.md`.
 *
 * Nothing here reads, keeps or shows an email, a token, a plan id or any
 * output of the status commands: only the booleans the contract gives
 * (`signed_in`, `installed`), the binary (typed into the Sign in tab, never
 * shown) and the static install hint.
 */
import type { ClaudeAuthStatus, CodexStatus, GeminiStatus } from "../types";
import { shellQuote, type SignInPhase } from "../claudeAuth";

export type AccountId = "claude" | "codex" | "gemini";

/** A status as the pane knows it: being read for the first time, read, or the read failed or hung. */
export type Read<T> =
  { at: "checking" } | { at: "read"; status: T } | { at: "failed" };

/** The pill's colour: ok (green), warn (amber), muted (grey), checking (grey, no claim). */
export type Tone = "ok" | "warn" | "muted" | "checking";

export interface ActionModel {
  id: "sign-in" | "sign-out" | "cancel";
  label: string;
  disabled: boolean;
  /** The tooltip: what it does, or why it is off. */
  tip: string;
}

/** One line of the install hint: a command gets a Copy button, prose does not. */
export interface InstallLine {
  text: string;
  command: boolean;
}

export interface RowModel {
  id: AccountId;
  /** "Claude", "ChatGPT". */
  name: string;
  /** What runs it: "Claude Code", "Codex". */
  via: string;
  state: string;
  tone: Tone;
  actions: ActionModel[];
  /** The line under the row, or null. */
  hint: string | null;
  /** The install hint's lines; empty unless the CLI is not installed (Codex). */
  install: InstallLine[];
}

/** What a row is built from. */
export interface RowInput<T> {
  read: Read<T>;
  /** Any reply running (foreground or background): Sign out waits for it. */
  running: boolean;
  /** An action of this row in flight. */
  working: null | "sign-in" | "sign-out";
  /** The last action's failure, in words, until the next action or Check again. */
  error: string | null;
  /** Where this row's Sign in stands (the terminal-tab route). */
  phase: SignInPhase;
}

/** A status read is given this long; past it the row says "Could not check". */
export const STATUS_DEADLINE_MS = 10_000;

export const RUNNING_REASON = "A reply is running";
const CHECK_FAILED = "The status check did not answer. Press Check again.";
const BROWSER = "your browser opens to finish";

/** Claude Code's status has no "installed" flag: a binary that resolved to no absolute path and a
 *  status that could not be read means there is no CLI (cli_auth.rs leaves an unresolved name as is). */
export function claudeNotInstalled(s: ClaudeAuthStatus): boolean {
  return s.signed_in === null && !s.binary.startsWith("/");
}

function signOutAction(
  running: boolean,
  working: RowInput<unknown>["working"],
  what: string,
): ActionModel {
  const busy = working === "sign-out";
  return {
    id: "sign-out",
    label: busy ? "Signing out…" : "Sign out",
    disabled: running || working !== null,
    tip: running
      ? `${RUNNING_REASON}\nSign out when it ends`
      : `Sign out of ${what}\nAsks first`,
  };
}

function signInAction(
  working: RowInput<unknown>["working"],
  phase: SignInPhase,
  line: string,
): ActionModel {
  const opening = working === "sign-in" || phase === "opening";
  return {
    id: "sign-in",
    label: opening ? "Opening…" : "Sign in",
    disabled: working !== null || phase === "opening",
    tip: `Opens a terminal tab with ${line}\nThen ${BROWSER}`,
  };
}

/** The hint under a signed-out row, by where its Sign in stands. */
function signInHint(phase: SignInPhase, line: string): string {
  switch (phase) {
    case "opening":
      return "Opening a terminal…";
    case "typed":
      return `Finish in the terminal tab (close Settings to see it); ${BROWSER}. This row updates when you are signed in.`;
    case "failed":
      return `Could not open a terminal. In any terminal, run: ${line}`;
    default:
      return `Sign in opens a terminal tab with ${line} typed in; ${BROWSER}.`;
  }
}

function checking(id: AccountId, name: string, via: string): RowModel {
  return {
    id,
    name,
    via,
    state: "Checking…",
    tone: "checking",
    actions: [],
    hint: null,
    install: [],
  };
}

function failed(
  id: AccountId,
  name: string,
  via: string,
  error: string | null,
): RowModel {
  return {
    id,
    name,
    via,
    state: "Could not check",
    tone: "warn",
    actions: [],
    hint: error ?? CHECK_FAILED,
    install: [],
  };
}

/** The Claude row (Claude Code CLI, `claude_auth_status`). */
export function claudeRow(i: RowInput<ClaudeAuthStatus>): RowModel {
  const name = "Claude";
  const via = "Claude Code";
  if (i.read.at === "checking") return checking("claude", name, via);
  if (i.read.at === "failed") return failed("claude", name, via, i.error);
  const s = i.read.status;
  const line = "claude auth login";
  if (claudeNotInstalled(s)) {
    return {
      id: "claude",
      name,
      via,
      state: "Claude Code is not installed",
      tone: "warn",
      actions: [],
      hint: "Nightloom runs your Claude plan through Claude Code. Install it, then press Check again.",
      install: [],
    };
  }
  if (s.signed_in === true) {
    return {
      id: "claude",
      name,
      via,
      state: "Signed in",
      tone: "ok",
      actions: [signOutAction(i.running, i.working, "Claude")],
      hint:
        i.error ??
        (i.running ? `${RUNNING_REASON} — sign out when it ends.` : null),
      install: [],
    };
  }
  if (s.signed_in === false) {
    return {
      id: "claude",
      name,
      via,
      state: "Signed out",
      tone: "warn",
      actions: [signInAction(i.working, i.phase, line)],
      hint: i.error ?? signInHint(i.phase, line),
      install: [],
    };
  }
  return failed("claude", name, via, i.error);
}

/** The ChatGPT row (Codex CLI, `codex_status`). */
export function codexRow(i: RowInput<CodexStatus>): RowModel {
  const name = "ChatGPT";
  const via = "Codex";
  if (i.read.at === "checking") return checking("codex", name, via);
  if (i.read.at === "failed") return failed("codex", name, via, i.error);
  const s = i.read.status;
  if (!s.installed) {
    return {
      id: "codex",
      name,
      via,
      state: "Not installed",
      tone: "muted",
      actions: [],
      hint: "Nightloom does not install it for you. In a terminal, run one of these, then press Check again:",
      install: installLines(s.install_hint),
    };
  }
  if (s.signed_in === true) {
    return {
      id: "codex",
      name,
      via,
      state: "Signed in",
      tone: "ok",
      actions: [signOutAction(i.running, i.working, "ChatGPT")],
      hint:
        i.error ??
        (i.running ? `${RUNNING_REASON} — sign out when it ends.` : null),
      install: [],
    };
  }
  if (s.signed_in === false) {
    return {
      id: "codex",
      name,
      via,
      state: "Signed out",
      tone: "warn",
      actions: [codexSignInAction(i.working, i.phase)],
      hint: i.error ?? codexSignInHint(i.phase),
      install: [],
    };
  }
  return failed("codex", name, via, i.error);
}

/**
 * Item 1121 wave 2 (his "shouldnt this be done thru the nightloom app tho?"): ChatGPT's Sign in runs inside
 * Nightloom — Codex's own login opens the browser, no terminal. "opening" is the press until Codex answers;
 * "typed" is reused as "waiting for the browser" (the Codex row has no terminal tab).
 */
function codexSignInAction(working: RowInput<unknown>["working"], phase: SignInPhase): ActionModel {
  if (phase === "typed") {
    return { id: "cancel", label: "Cancel", disabled: false, tip: "Stop waiting for the browser\nYou stay signed out" };
  }
  const opening = working === "sign-in" || phase === "opening";
  return {
    id: "sign-in",
    label: opening ? "Opening…" : "Sign in",
    disabled: working !== null || phase === "opening",
    tip: `Opens ChatGPT's sign-in in your browser\nThis row updates when you finish`,
  };
}

function codexSignInHint(phase: SignInPhase): string {
  switch (phase) {
    case "opening":
      return "Starting the sign-in…";
    case "typed":
      return "Waiting for the browser… Finish signing in to ChatGPT there; this row updates by itself.";
    case "failed":
      return "The sign-in did not finish. Press Sign in to try again.";
    default:
      return `Sign in opens ChatGPT's sign-in page in ${BROWSER_NAME}; no terminal needed.`;
  }
}

const BROWSER_NAME = "your browser";

/** The Sign out confirm: one sentence of what it does. */
export function confirmFor(id: AccountId): {
  title: string;
  lead: string;
  confirmLabel: string;
  busyLabel: string;
} {
  const who = id === "claude" ? "Claude" : id === "gemini" ? "Gemini" : "ChatGPT";
  return {
    title: `Sign out of ${who}?`,
    lead: `${who} chats stop working until you sign in again. Chats and files are kept.`,
    confirmLabel: "Sign out",
    busyLabel: "Signing out…",
  };
}

const COMMAND =
  /^(npm|npx|pnpm|yarn|bun|brew|curl|wget|sudo|sh|bash|cargo|pip|pipx|uv|winget|scoop|codex)\b/;

/** The install hint as lines: each non-empty line, with list marks, a `$ ` prompt and wrapping backticks
 *  taken off; a line that starts with a package manager or shell tool is a command (copyable). */
export function installLines(hint: string): InstallLine[] {
  return hint
    .split(/\r?\n/)
    .map((l) =>
      l
        .trim()
        .replace(/^([-*•]|\d+[.)])\s+/, "")
        .replace(/^\$\s+/, "")
        .replace(/^`(.*)`$/, "$1")
        .trim(),
    )
    .filter((l) => l.length > 0)
    .map((text) => ({ text, command: COMMAND.test(text) }));
}

/** The nav row's short status (it shares the row with "Accounts", so a few characters): "1 signed in". */
export function navLine(claude: RowModel, codex: RowModel): string {
  if (claude.tone === "checking" || codex.tone === "checking") return "checking…";
  const n = [claude, codex].filter((r) => r.state === "Signed in").length;
  return n === 0 ? "signed out" : `${n} signed in`;
}

/** The line Codex's Sign in types: `'<absolute codex>' login` (the Claude route's shape, `claudeAuth.ts`). */
export function codexLoginCommand(binary: string): string {
  return `${shellQuote(binary)} login`;
}

/** A failure in words: the backend's sentence (a Tauri command's Err is a string), cut to one short line. */
export function errorSentence(e: unknown, what: string): string {
  const raw =
    (typeof e === "string"
      ? e
      : e instanceof Error
        ? e.message
        : String(e ?? "")
    )
      .trim()
      .split(/\r?\n/)[0] ?? "";
  const cut = raw.length > 160 ? `${raw.slice(0, 157)}…` : raw;
  return cut ? `${what} failed: ${cut}` : `${what} failed.`;
}

/** `p`, or a rejection once `ms` passes first. */
export function withDeadline<T>(
  p: Promise<T>,
  ms = STATUS_DEADLINE_MS,
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const t = setTimeout(() => reject(new Error("deadline")), ms);
    p.then(
      (v) => {
        clearTimeout(t);
        resolve(v);
      },
      (e) => {
        clearTimeout(t);
        reject(e);
      },
    );
  });
}

/**
 * A status read that a newer one supersedes: `run` reads under the deadline
 * and hands the result to `apply` only when no later read has started — a
 * late answer to an old Check again never overwrites a fresher one.
 */
export class ReadGuard<T> {
  private seq = 0;
  async run(
    read: () => Promise<T | null>,
    apply: (r: Read<T>) => void,
    ms = STATUS_DEADLINE_MS,
  ): Promise<void> {
    const mine = ++this.seq;
    let out: Read<T>;
    try {
      const v = await withDeadline(read(), ms);
      out = v === null ? { at: "failed" } : { at: "read", status: v };
    } catch {
      out = { at: "failed" };
    }
    if (mine === this.seq) apply(out);
  }
}

/**
 * Sign out after his confirm: run the logout, then re-read the status
 * whatever happened (the state shown is what the CLI now says). The
 * failure's words, or null when it signed out.
 */
export async function signOutThenCheck(
  id: AccountId,
  logout: () => Promise<void>,
  recheck: () => Promise<void>,
): Promise<string | null> {
  let error: string | null = null;
  try {
    await logout();
  } catch (e) {
    error = errorSentence(
      e,
      `Signing out of ${id === "claude" ? "Claude" : id === "gemini" ? "Gemini" : "ChatGPT"}`,
    );
  }
  await recheck();
  return error;
}

// ---- the Gemini row (item 1125): Google AI Pro through the Antigravity CLI ----

/** Why Sign in is greyed before the CLI is installed (blocker 2469 held: Nightloom does not install it). */
export const GEMINI_INSTALL_FIRST = "Install the Antigravity CLI first\nNightloom does not install it";
/** Item 1326: an Antigravity CLI that offers no ACP `logout` gets no Sign out button (a dead one confused
 *  him); this line says how instead. */
export const GEMINI_SIGN_OUT_OFF =
  "This Antigravity CLI has no sign-out Nightloom can run; update it (or sign out in the Antigravity app) to sign out.";

/** The line Gemini's Sign in types: the CLI itself, which signs in interactively with Google. */
export function geminiSignInCommand(binary: string): string {
  return shellQuote(binary);
}

/** The Gemini row (Antigravity CLI, `gemini_account_status`). Item 1326: `signed_in` is read (ACP, no
 *  prompt) — Signed in shows Sign out alone (when the CLI can), Signed out shows Sign in, and an answer
 *  that could not be read says "Not checked yet" with Sign in still there. */
export function geminiRow(i: RowInput<GeminiStatus>): RowModel {
  const name = "Gemini";
  const via = "Antigravity";
  if (i.read.at === "checking") return checking("gemini", name, via);
  if (i.read.at === "failed") return failed("gemini", name, via, i.error);
  const s = i.read.status;
  if (!s.installed) {
    return {
      id: "gemini",
      name,
      via,
      state: "Not installed",
      tone: "muted",
      actions: [{ id: "sign-in", label: "Sign in", disabled: true, tip: GEMINI_INSTALL_FIRST }],
      hint: i.error ?? `Nightloom does not install it for you. ${s.install_hint} Then press Check again.`,
      install: [],
    };
  }
  if (s.signed_in === true) {
    const canOut = s.can_sign_out === true;
    return {
      id: "gemini",
      name,
      via,
      state: "Signed in",
      tone: "ok",
      actions: canOut ? [signOutAction(i.running, i.working, "Gemini")] : [],
      hint:
        i.error ??
        (!canOut
          ? GEMINI_SIGN_OUT_OFF
          : i.running
            ? `${RUNNING_REASON} — sign out when it ends.`
            : null),
      install: [],
    };
  }
  const line = geminiSignInCommand(s.binary ?? "agy");
  const opening = i.working === "sign-in" || i.phase === "opening";
  const signIn: ActionModel = {
    id: "sign-in",
    label: opening ? "Opening…" : "Sign in",
    disabled: i.working !== null || i.phase === "opening",
    tip: `Opens a terminal tab running ${line}\nIt signs in with Google`,
  };
  const known = s.signed_in === false;
  const hint =
    i.error ??
    (i.phase === "typed"
      ? "Finish in the terminal tab (close Settings to see it). This row updates when you are signed in."
      : i.phase === "failed"
        ? `Could not open a terminal. In any terminal, run: ${line}`
        : known
          ? "Sign in opens a terminal tab running the Antigravity CLI; it signs in with Google."
          : "Nightloom could not ask the Antigravity CLI whether you are signed in. Press Check again.");
  return {
    id: "gemini",
    name,
    via,
    state: known ? "Signed out" : "Not checked yet",
    tone: known ? "warn" : "muted",
    actions: [signIn],
    hint,
    install: [],
  };
}
