/**
 * Settings → Accounts' state and actions (nightshift item 1120). The rules
 * are `accountsPane.ts`; the view is `AccountsPane.svelte`.
 *
 * - Claude's status is the app's own sign-in store (`claudeAuth.svelte.ts`):
 *   the pane reads it through `probeAuth`, so the engine chip and the
 *   signed-out notice see the same answer, and its Sign in is that store's
 *   `signIn`, typed into Settings' own inline terminal under the row (item 1325).
 * - Codex's status is `codex_status`; its Sign in runs inside Nightloom
 *   (item 1121 wave 2): `codex_sign_in` starts Codex's own login, which
 *   opens his browser; `codex-login` events move the row; Cancel stops it.
 * - Both are re-read when the pane opens, on Check again, and when the
 *   window regains focus (he signs in in a terminal or a browser and comes
 *   back). Kept at module level, so a reopened pane shows the last answer
 *   while it reads again.
 */
import * as api from "../api";
import { auth, probeAuth, signIn as claudeSignIn } from "../claudeAuth.svelte";
import {
  SIGN_IN_POLL_LIMIT_MS,
  SIGN_IN_POLL_MS,
  type SignInPhase,
} from "../claudeAuth";
import { app, refreshCodexPlan, turnsRunning } from "../state.svelte";
import type { ClaudeAuthStatus, CodexStatus, GeminiStatus } from "../types";
import {
  ReadGuard,
  claudeRow,
  codexRow,
  errorSentence,
  geminiRow,
  geminiSignInCommand,
  signOutThenCheck,
  type AccountId,
  type Read,
  type RowModel,
} from "./accountsPane";
import { focusInline, openInline, settleSignIns } from "./inlineSignIn.svelte";

export const accounts = $state({
  /** Whether the pane's own read of Claude's status came back (the status itself is `auth`). */
  claudeAt: "checking" as "checking" | "read" | "failed",
  codex: { at: "checking" } as Read<CodexStatus>,
  /** Item 1125: the Antigravity CLI's status (`gemini_status`). */
  gemini: { at: "checking" } as Read<GeminiStatus>,
  working: { claude: null, codex: null, gemini: null } as Record<
    AccountId,
    null | "sign-in" | "sign-out"
  >,
  errors: { claude: null, codex: null, gemini: null } as Record<AccountId, string | null>,
  codexPhase: "idle" as SignInPhase,
  /** Item 1125: where Gemini's terminal-tab Sign in stands. */
  geminiPhase: "idle" as SignInPhase,
  /** A Check again is reading. */
  checking: false,
});

const claudeGuard = new ReadGuard<true>();
const codexGuard = new ReadGuard<CodexStatus>();
const geminiGuard = new ReadGuard<GeminiStatus>();

function claudeRead(): Read<ClaudeAuthStatus> {
  if (accounts.claudeAt !== "read") return { at: accounts.claudeAt };
  return {
    at: "read",
    status: {
      binary: auth.binary ?? "",
      signed_in: auth.signedIn,
      home: auth.home,
    },
  };
}

/** The two rows, as the pane shows them now. */
export function rows(): { claude: RowModel; codex: RowModel; gemini: RowModel } {
  const running = turnsRunning();
  return {
    claude: claudeRow({
      read: claudeRead(),
      running,
      working: accounts.working.claude,
      error: accounts.errors.claude,
      phase: auth.phase === "signed-in" ? "idle" : auth.phase,
    }),
    codex: codexRow({
      read: accounts.codex,
      running,
      working: accounts.working.codex,
      error: accounts.errors.codex,
      phase: accounts.codexPhase,
    }),
    gemini: geminiRow({
      read: accounts.gemini,
      running,
      working: accounts.working.gemini,
      error: accounts.errors.gemini,
      phase: accounts.geminiPhase,
    }),
  };
}

async function readClaude(): Promise<void> {
  await claudeGuard.run(
    async () => ((await probeAuth()) ? true : null),
    (r) => (accounts.claudeAt = r.at),
  );
  await settleInline();
}

/** Item 1325: what each row's inline sign-in terminal waits for — Claude's store moved to "signed-in"
 *  (only from a Sign in it typed), Gemini's sign-in back to idle with the CLI saying Signed in. */
export function signInsDone(): Partial<Record<AccountId, boolean>> {
  const g = accounts.gemini;
  return {
    // Review: also once Claude reads signed in after being signed out when the terminal opened, whatever the
    // phase (its own poll may have timed out before he finished).
    claude: auth.phase === "signed-in" || (claudeWasOut && auth.signedIn === true),
    gemini: accounts.geminiPhase === "idle" && g.at === "read" && g.status.signed_in === true,
  };
}

/** Item 1325 review: Claude read signed out when its inline terminal opened. */
let claudeWasOut = false;

/** Item 1325: close each inline sign-in terminal whose row now reads Signed in. */
export function settleInline(): Promise<void> {
  return settleSignIns(signInsDone());
}

/** Item 1325: an inline sign-in terminal's program ended — read that row now rather than at the poll. */
export async function recheck(id: AccountId): Promise<void> {
  if (id === "claude") await readClaude();
  else if (id === "gemini") await readGemini();
  else await readCodex();
}

async function readCodex(): Promise<void> {
  await codexGuard.run(
    () => api.codexStatus(),
    (r) => {
      accounts.codex = r;
      if (
        r.at === "read" &&
        r.status.signed_in === true &&
        accounts.codexPhase !== "idle"
      )
        accounts.codexPhase = "idle";
      // 1121w2 review: the ChatGPT plan chip follows the sign-in at once — signed out drops the reading (no old
      // figure shown as current); signed in with none yet reads it (it waited for the five-minute clock).
      if (r.at === "read" && r.status.signed_in === false) app.codexPlan = null;
      else if (r.at === "read" && r.status.signed_in === true && !app.codexPlan) void refreshCodexPlan();
    },
  );
}

/** Item 1326: Gemini's read asks `agy acp` (start, greet, an empty session, close it: ~1–2 s, up to the
 *  backend's own 10 s version + 20 s greeting + 15 s request limits), so it gets longer than the others. */
export const GEMINI_DEADLINE_MS = 45_000;

/** Item 1326 review: Settings opening re-asks Gemini at most this often (Check again always asks). */
export const GEMINI_CACHE_MS = 10 * 60_000;
/** Item 1326 review: the sign-in poll's pace and length (it stops at the first Signed in). */
export const GEMINI_POLL_MS = 15_000;
export const GEMINI_POLL_LIMIT_MS = 3 * 60_000;

/** When the last Gemini answer was read (0: never). */
let geminiReadAt = 0;

/** Whether a refresh for `why` asks Gemini: Check again yes, window focus no, Settings opening only when
 *  there is no answer yet or the last read is older than GEMINI_CACHE_MS. */
export function geminiDue(why: "check" | "open" | "focus", now: number, readAt = geminiReadAt, have = accounts.gemini.at === "read"): boolean {
  if (why === "check") return true;
  if (why === "focus") return false;
  return !have || now - readAt >= GEMINI_CACHE_MS;
}

async function readGemini(): Promise<void> {
  await geminiGuard.run(
    () => api.geminiAccountStatus(),
    (r) => {
      accounts.gemini = r;
      if (r.at === "read") geminiReadAt = Date.now();
      if (r.at === "read" && r.status.signed_in === true && accounts.geminiPhase !== "idle") {
        accounts.geminiPhase = "idle";
        stopGeminiPoll();
      }
    },
    GEMINI_DEADLINE_MS,
  );
  await settleInline();
}

let geminiPoll: ReturnType<typeof setTimeout> | null = null;

/** Item 1326: while Gemini's sign-in terminal is open, ask again every 15 s for at most 3 min, stopping at
 *  the first Signed in (each ask is one short `agy acp`, no prompt). */
function pollGemini(started: number): void {
  stopGeminiPoll();
  geminiPoll = setTimeout(async () => {
    geminiPoll = null;
    await readGemini();
    const s = accounts.gemini;
    if (s.at === "read" && s.status.signed_in === true) return;
    if (accounts.geminiPhase === "typed" && Date.now() - started < GEMINI_POLL_LIMIT_MS) pollGemini(started);
  }, GEMINI_POLL_MS);
}

export function stopGeminiPoll(): void {
  if (geminiPoll) clearTimeout(geminiPoll);
  geminiPoll = null;
}

/** Item 1125: Gemini's Sign in — a terminal running the Antigravity CLI, which signs in with Google
 *  interactively (`agy acp --login` wants a pasted code, so the CLI's own screen is the honest route).
 *  Item 1325: the terminal opens inside Settings, under the row. */
async function geminiSignIn(): Promise<void> {
  accounts.geminiPhase = "opening";
  // Item 1326: the binary from the quick install read (the signed-in ask takes a second or two).
  const s = await api.geminiStatus().catch(() => null);
  if (!s?.installed || !s.binary) {
    accounts.geminiPhase = "idle";
    accounts.errors.gemini = "Could not find the Antigravity CLI to sign in with. Press Check again.";
    return;
  }
  if (!(await openInline("gemini", null, geminiSignInCommand(s.binary)))) {
    accounts.geminiPhase = "failed";
    return;
  }
  accounts.geminiPhase = "typed";
  pollGemini(Date.now());
}

/** Read every status. `explicit` (Check again) clears the last failure's words and shows the button busy. */
/*  Item 1326 (review): Gemini's ask starts `agy acp`, so it is asked only on Check again (`explicit`), on
 *  Settings opening when the last answer is older than GEMINI_CACHE_MS (`"open"`), never on window focus
 *  (`"focus"`), and by the sign-in poll. */
export async function refreshAccounts(
  explicit = false,
  why: "open" | "focus" = "open",
): Promise<void> {
  if (explicit) {
    if (accounts.checking) return;
    accounts.checking = true;
    accounts.errors.claude = null;
    accounts.errors.codex = null;
    accounts.errors.gemini = null;
  }
  try {
    const gemini = geminiDue(explicit ? "check" : why, Date.now()) ? readGemini() : Promise.resolve();
    await Promise.all([readClaude(), readCodex(), gemini]);
  } finally {
    if (explicit) accounts.checking = false;
  }
}

let codexPoll: ReturnType<typeof setTimeout> | null = null;

/** While a Codex Sign in tab is open, look again every few seconds (Claude's store polls its own). */
function pollCodex(started: number): void {
  stopCodexPoll();
  codexPoll = setTimeout(async () => {
    codexPoll = null;
    await readCodex();
    const s = accounts.codex;
    if (s.at === "read" && s.status.signed_in === true) {
      accounts.codexPhase = "idle";
      return;
    }
    if (Date.now() - started < SIGN_IN_POLL_LIMIT_MS) pollCodex(started);
  }, SIGN_IN_POLL_MS);
}

export function stopCodexPoll(): void {
  if (codexPoll) clearTimeout(codexPoll);
  codexPoll = null;
}

/** Where a `codex-login` event says the sign-in stands (item 1121 wave 2). */
export function applyCodexLogin(e: {
  phase: string;
  message: string | null;
}): void {
  switch (e.phase) {
    case "waiting":
      accounts.codexPhase = "typed";
      return;
    case "signed-in":
      accounts.codexPhase = "idle";
      stopCodexPoll();
      void readCodex();
      return;
    case "canceled":
      accounts.codexPhase = "idle";
      stopCodexPoll();
      return;
    default:
      accounts.codexPhase = "failed";
      accounts.errors.codex = e.message ?? null;
      stopCodexPoll();
  }
}

let loginListening = false;

/** Hear the sign-in's events once, and pick up one that already waits (a reopened pane). */
export async function followCodexLogin(): Promise<void> {
  if (!loginListening) {
    loginListening = true;
    try {
      const { listen } = await import("@tauri-apps/api/event");
      await listen<{ phase: string; message: string | null }>(
        "codex-login",
        (ev) => applyCodexLogin(ev.payload),
      );
    } catch {
      loginListening = false;
    }
  }
  try {
    if (await api.codexSignInWaiting()) accounts.codexPhase = "typed";
  } catch {
    /* an older backend: nothing waits */
  }
}

async function codexSignIn(): Promise<void> {
  accounts.codexPhase = "opening";
  await readCodex();
  const s = accounts.codex.at === "read" ? accounts.codex.status : null;
  if (!s?.installed) {
    accounts.codexPhase = "idle";
    accounts.errors.codex =
      "Could not find Codex to sign in with. Press Check again.";
    return;
  }
  if (s.signed_in === true) {
    accounts.codexPhase = "idle";
    return;
  }
  await followCodexLogin();
  try {
    await api.codexSignIn();
  } catch (e) {
    accounts.codexPhase = "failed";
    accounts.errors.codex = errorSentence(e, "Signing in to ChatGPT");
    return;
  }
  // The event sets "waiting"; a status poll is the backstop if an event is missed.
  if (accounts.codexPhase === "opening") accounts.codexPhase = "typed";
  pollCodex(Date.now());
}

/** Stop waiting for the browser (the row's Cancel). */
export async function cancelCodexSignIn(): Promise<void> {
  try {
    await api.codexSignInCancel();
  } finally {
    accounts.codexPhase = "idle";
    stopCodexPoll();
  }
}

/** Sign in: a terminal under the row with the CLI's login typed in (item 1325). A second press while one
 *  opens does nothing; a press while one is open gives it the keyboard instead of a second terminal. */
export async function signInTo(id: AccountId): Promise<void> {
  if (accounts.working[id] !== null) return;
  if (id !== "codex" && (await focusInline(id))) return;
  accounts.working[id] = "sign-in";
  accounts.errors[id] = null;
  try {
    if (id === "claude") {
      await claudeSignIn((at, line) => {
        claudeWasOut = auth.signedIn === false;
        return openInline("claude", at, line);
      });
    } else if (id === "gemini") {
      await geminiSignIn();
    } else {
      await codexSignIn();
    }
  } finally {
    accounts.working[id] = null;
  }
}

/** Sign out, after his confirm. Refused while a reply runs (the button is off then too). */
export async function signOutOf(id: AccountId): Promise<void> {
  if (accounts.working[id] !== null || turnsRunning()) return;
  accounts.working[id] = "sign-out";
  accounts.errors[id] = null;
  try {
    // Item 1326: Gemini signs out through ACP `logout` (its button shows only when the CLI offers it).
    const logout =
      id === "claude"
        ? () => api.claudeAuthLogout(auth.binary)
        : id === "gemini"
          ? () => api.geminiSignOut()
          : () => api.codexSignOut();
    const recheck = id === "claude" ? readClaude : id === "gemini" ? readGemini : readCodex;
    accounts.errors[id] = await signOutThenCheck(id, logout, recheck);
  } finally {
    accounts.working[id] = null;
  }
}
