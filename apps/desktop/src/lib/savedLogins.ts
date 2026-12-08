/**
 * Claude's browser's logins (nightshift item 1204): the tab's saved sites
 * and *Fill from Bitwarden*, the `use_saved_login` card, and the Model
 * panel's saved-logins section. Nothing here ever holds a password: the
 * backend reads Bitwarden and fills the page itself.
 */
import { invoke } from "@tauri-apps/api/core";
import type { BwReady } from "./secret";

export const LOGIN_TOOL = "mcp__nightloom__use_saved_login";

/** The card's title, his reference's words (2026-12-06). */
export const LOGIN_TITLE = "Fill saved credentials in Browser";

export function isLoginRequest(name: string): boolean {
  return name === LOGIN_TOOL;
}

export interface SavedSite {
  site: string;
  cookies: number;
  storage: number;
}

export interface LoginView {
  id: string;
  name: string;
  username: string;
  host: string;
}

export interface FillOptions {
  ready: BwReady;
  host: string;
  logins: LoginView[];
  why: string | null;
}

export interface Filled {
  user: boolean;
  pass: boolean;
}

export type Outcome = "allowed_once" | "always" | "by_always" | "denied" | "timed_out" | "failed";

export interface HistoryEntry {
  title: string;
  host: string;
  username: string;
  outcome: Outcome;
  at: string;
}

export interface LoginsPanel {
  ready: BwReady;
  logins: { host: string; username: string; name: string }[];
  always: { host: string; username: string }[];
  history: HistoryEntry[];
  why: string | null;
}

export const savedSites = (session: string): Promise<SavedSite[]> => invoke("claude_browser_logins", { session });
export const forgetSites = (session: string, site: string | null): Promise<SavedSite[]> =>
  invoke("claude_browser_forget_logins", { session, site });
export const fillOptions = (session: string): Promise<FillOptions> => invoke("claude_browser_fill_options", { session });
export const fillLogin = (session: string, itemId: string): Promise<Filled> => invoke("claude_browser_fill", { session, itemId });
export const loginsPanel = (session: string): Promise<LoginsPanel> => invoke("saved_logins_panel", { session });
export const revokeAlways = (session: string, host: string): Promise<null> => invoke("saved_login_revoke", { session, host });
export const loginsFor = (host: string): Promise<FillOptions> => invoke("saved_logins_for", { host });

/** The site the model named, as the card shows it. */
export function loginHost(input: unknown): string {
  const h = (input as { host?: unknown } | null)?.host;
  return typeof h === "string" ? h.trim() : "";
}

/** The account the model named, if any. */
export function loginUsername(input: unknown): string | null {
  const u = (input as { username?: unknown } | null)?.username;
  return typeof u === "string" && u.trim() ? u.trim() : null;
}

/** The card's one line, his reference's words. */
export function loginLine(host: string): string {
  return `The agent wants to sign in to ${host || "this site"} using your saved login details.`;
}

/** What a locked or missing vault tells him, and what to do. */
export function vaultWords(ready: BwReady): string | null {
  switch (ready) {
    case "missing":
      return "Bitwarden's bw is not installed on this Mac.";
    case "unauthenticated":
      return "Bitwarden is signed out: run bw login in Terminal.";
    case "locked":
      return "Bitwarden is locked. Unlock it to fill.";
    default:
      return null;
  }
}

/** A fill's answer, in words: which fields took the login. */
export function filledWords(f: Filled): string {
  if (f.user && f.pass) return "Filled the username and password. Press the page's sign-in button.";
  if (f.pass) return "Filled the password.";
  if (f.user) return "Filled the username. Press Next, then Fill again for the password.";
  return "Nothing was filled.";
}

/** History outcomes as his reference words them. */
export function outcomeWords(o: Outcome): string {
  switch (o) {
    case "allowed_once":
      return "Allowed once";
    case "always":
      return "Always for this site";
    case "by_always":
      return "Filled (always)";
    case "denied":
      return "Denied";
    case "timed_out":
      return "Timed out";
    case "failed":
      return "Allowed, not filled";
  }
}

/** "4d ago" under a week, else "Nov 27" (his reference's two forms). */
export function whenWords(at: string, now: Date = new Date()): string {
  const t = new Date(at);
  if (Number.isNaN(t.getTime())) return "";
  const s = (now.getTime() - t.getTime()) / 1000;
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  if (s < 7 * 86400) return `${Math.floor(s / 86400)}d ago`;
  return t.toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

/** The card's answer for an account pick: the allow carries the username. */
export function pickInput(input: unknown, username: string | null): Record<string, unknown> {
  const base = (input && typeof input === "object" ? { ...(input as Record<string, unknown>) } : {}) as Record<string, unknown>;
  if (username) base.username = username;
  return base;
}
