// Settings → Accounts (nightshift item 1120): every state of both rows, the
// confirm's words, the failure paths, Sign out off while a reply runs, and
// the search index's rows.
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  ReadGuard,
  RUNNING_REASON,
  claudeNotInstalled,
  claudeRow,
  codexLoginCommand,
  codexRow,
  confirmFor,
  errorSentence,
  installLines,
  navLine,
  signOutThenCheck,
  withDeadline,
  type RowInput,
} from "./accountsPane";
import { paneTitle, searchSettings, settingsIndex } from "./searchIndex";
import { settingsGroups } from "../settingsUsage";
import type { ClaudeAuthStatus, CodexStatus } from "../types";

const claude = (signed_in: boolean | null, binary = "/Users/x/.local/bin/claude"): ClaudeAuthStatus => ({
  binary,
  signed_in,
  home: "/Users/x",
});
const HINT = "npm install -g @openai/codex\nbrew install --cask codex\nOr download a release from GitHub: https://github.com/openai/codex/releases";
const codex = (installed: boolean, signed_in: boolean | null): CodexStatus => ({
  installed,
  binary: installed ? "/opt/homebrew/bin/codex" : null,
  version: installed ? "0.64.0" : null,
  signed_in,
  install_hint: HINT,
});
function input<T>(status: T | "checking" | "failed", over: Partial<RowInput<T>> = {}): RowInput<T> {
  const read = status === "checking" ? { at: "checking" as const } : status === "failed" ? { at: "failed" as const } : { at: "read" as const, status };
  return { read, running: false, working: null, error: null, phase: "idle", ...over };
}

describe("the Claude row", () => {
  it("says Checking… with no action before the first read", () => {
    const r = claudeRow(input<ClaudeAuthStatus>("checking"));
    expect(r.state).toBe("Checking…");
    expect(r.tone).toBe("checking");
    expect(r.actions).toEqual([]);
  });

  it("signed in: Sign out, enabled", () => {
    const r = claudeRow(input(claude(true)));
    expect(r.state).toBe("Signed in");
    expect(r.tone).toBe("ok");
    expect(r.actions.map((a) => [a.id, a.label, a.disabled])).toEqual([["sign-out", "Sign out", false]]);
    expect(r.hint).toBeNull();
  });

  it("signed in while a reply runs: Sign out off, with the reason", () => {
    const r = claudeRow(input(claude(true), { running: true }));
    expect(r.actions[0].disabled).toBe(true);
    expect(r.actions[0].tip.split("\n")[0]).toBe(RUNNING_REASON);
    expect(r.hint).toContain("A reply is running");
  });

  it("signed out: Sign in, saying a terminal opens below the row and the browser finishes", () => {
    const r = claudeRow(input(claude(false)));
    expect(r.state).toBe("Signed out");
    expect(r.tone).toBe("warn");
    expect(r.actions.map((a) => a.id)).toEqual(["sign-in"]);
    expect(r.actions[0].disabled).toBe(false);
    expect(r.hint).toContain("terminal below this row");
    expect(r.hint).toContain("your browser");
  });

  it("Sign in's phases: opening (off), typed, failed (the line to run by hand)", () => {
    const opening = claudeRow(input(claude(false), { phase: "opening" }));
    expect(opening.actions[0].disabled).toBe(true);
    expect(opening.actions[0].label).toBe("Opening…");
    expect(claudeRow(input(claude(false), { phase: "typed" })).hint).toContain("Finish in the terminal below");
    expect(claudeRow(input(claude(false), { phase: "failed" })).hint).toContain("claude auth login");
    // Sign in is not off while a reply runs: it cannot break a turn.
    expect(claudeRow(input(claude(false), { running: true })).actions[0].disabled).toBe(false);
  });

  it("not installed: an unresolved binary and no status", () => {
    expect(claudeNotInstalled(claude(null, "claude"))).toBe(true);
    expect(claudeNotInstalled(claude(null))).toBe(false);
    const r = claudeRow(input(claude(null, "claude")));
    expect(r.state).toBe("Claude Code is not installed");
    expect(r.actions).toEqual([]);
  });

  it("could not check: a failed or hung read, or an installed CLI whose status is unreadable", () => {
    for (const r of [claudeRow(input<ClaudeAuthStatus>("failed")), claudeRow(input(claude(null)))]) {
      expect(r.state).toBe("Could not check");
      expect(r.actions).toEqual([]);
      expect(r.hint).toContain("Check again");
    }
  });

  it("a sign-out failure's words replace the hint; the state is what the status says", () => {
    const r = claudeRow(input(claude(true), { error: "Signing out of Claude failed: claude exited 1" }));
    expect(r.state).toBe("Signed in");
    expect(r.hint).toBe("Signing out of Claude failed: claude exited 1");
  });

  it("while signing out, the button says so and is off (a second click does nothing)", () => {
    const a = claudeRow(input(claude(true), { working: "sign-out" })).actions[0];
    expect(a.label).toBe("Signing out…");
    expect(a.disabled).toBe(true);
  });
});

describe("the ChatGPT row", () => {
  it("Checking… first", () => {
    expect(codexRow(input<CodexStatus>("checking")).state).toBe("Checking…");
  });

  it("not installed: no action, says Nightloom does not install it, the hint as copyable commands", () => {
    const r = codexRow(input(codex(false, null)));
    expect(r.state).toBe("Not installed");
    expect(r.tone).toBe("muted");
    expect(r.actions).toEqual([]);
    expect(r.hint).toContain("Nightloom does not install it");
    expect(r.install).toEqual([
      { text: "npm install -g @openai/codex", command: true },
      { text: "brew install --cask codex", command: true },
      { text: "Or download a release from GitHub: https://github.com/openai/codex/releases", command: false },
    ]);
  });

  it("signed out: Sign in", () => {
    const r = codexRow(input(codex(true, false)));
    expect(r.state).toBe("Signed out");
    expect(r.actions.map((a) => a.id)).toEqual(["sign-in"]);
    // Item 1121 wave 2: in Nightloom, no terminal.
    expect(r.actions[0].tip).toContain("browser");
    expect(r.actions[0].tip).not.toContain("terminal");
    expect(r.hint).toContain("no terminal needed");
    expect(r.install).toEqual([]);
  });

  it("item 1121 wave 2: pressed, then waiting for the browser with Cancel, then a failure in words", () => {
    const opening = codexRow(input(codex(true, false), { phase: "opening" }));
    expect(opening.actions.map((a) => [a.id, a.label, a.disabled])).toEqual([["sign-in", "Opening…", true]]);
    expect(opening.hint).toBe("Starting the sign-in…");
    const waiting = codexRow(input(codex(true, false), { phase: "typed" }));
    expect(waiting.actions.map((a) => [a.id, a.label, a.disabled])).toEqual([["cancel", "Cancel", false]]);
    expect(waiting.hint).toContain("Waiting for the browser");
    const failed = codexRow(input(codex(true, false), { phase: "failed", error: "ChatGPT did not finish the sign-in: x" }));
    expect(failed.actions.map((a) => a.id)).toEqual(["sign-in"]);
    expect(failed.hint).toBe("ChatGPT did not finish the sign-in: x");
    expect(codexRow(input(codex(true, false), { phase: "failed" })).hint).toContain("try again");
  });

  it("signed in: Sign out; off while a reply runs", () => {
    expect(codexRow(input(codex(true, true))).actions.map((a) => [a.id, a.disabled])).toEqual([["sign-out", false]]);
    const busy = codexRow(input(codex(true, true), { running: true }));
    expect(busy.actions[0].disabled).toBe(true);
    expect(busy.actions[0].tip).toContain(RUNNING_REASON);
  });

  it("installed but unreadable, or a failed read: Could not check", () => {
    expect(codexRow(input(codex(true, null))).state).toBe("Could not check");
    expect(codexRow(input<CodexStatus>("failed")).state).toBe("Could not check");
  });

  it("installed mid-session: the next read moves Not installed to Signed out", () => {
    expect(codexRow(input(codex(false, null))).state).toBe("Not installed");
    expect(codexRow(input(codex(true, false))).state).toBe("Signed out");
  });

  it("types the absolute binary, quoted, as Claude's route does", () => {
    expect(codexLoginCommand("/opt/homebrew/bin/codex")).toBe("'/opt/homebrew/bin/codex' login");
    expect(codexLoginCommand("/a b/it's/codex")).toBe("'/a b/it'\\''s/codex' login");
  });
});

describe("the Sign out confirm", () => {
  it("says in one sentence what it does", () => {
    expect(confirmFor("claude")).toEqual({
      title: "Sign out of Claude?",
      lead: "Claude chats stop working until you sign in again. Chats and files are kept.",
      confirmLabel: "Sign out",
      busyLabel: "Signing out…",
    });
    expect(confirmFor("codex").lead).toBe("ChatGPT chats stop working until you sign in again. Chats and files are kept.");
  });
});

describe("failures", () => {
  afterEach(() => vi.useRealTimers());

  it("sign-out failure: the error in words, and the status is read again", async () => {
    const recheck = vi.fn(async () => {});
    const err = await signOutThenCheck("codex", async () => Promise.reject("codex logout exited with 1"), recheck);
    expect(err).toBe("Signing out of ChatGPT failed: codex logout exited with 1");
    expect(recheck).toHaveBeenCalledOnce();
  });

  it("sign-out success: no words, read again", async () => {
    const recheck = vi.fn(async () => {});
    expect(await signOutThenCheck("claude", async () => {}, recheck)).toBeNull();
    expect(recheck).toHaveBeenCalledOnce();
  });

  it("an error's words are one short line", () => {
    expect(errorSentence(new Error("a\nb"), "X")).toBe("X failed: a");
    expect(errorSentence("", "X")).toBe("X failed.");
    expect(errorSentence("z".repeat(300), "X").length).toBeLessThan(180);
  });

  it("a hung status read fails at the deadline", async () => {
    vi.useFakeTimers();
    const p = withDeadline(new Promise(() => {}), 10_000);
    const seen = p.catch((e: Error) => e.message);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(await seen).toBe("deadline");
  });

  it("a hung read becomes Could not check; a thrown one too; a null one too", async () => {
    vi.useFakeTimers();
    const g = new ReadGuard<number>();
    const got: string[] = [];
    const hung = g.run(() => new Promise<number>(() => {}), (r) => got.push(r.at), 10_000);
    await vi.advanceTimersByTimeAsync(10_000);
    await hung;
    await g.run(() => Promise.reject(new Error("x")), (r) => got.push(r.at));
    await g.run(async () => null, (r) => got.push(r.at));
    expect(got).toEqual(["failed", "failed", "failed"]);
  });

  it("a late answer to an older read never overwrites a newer one (two rapid Check agains)", async () => {
    const g = new ReadGuard<string>();
    let releaseOld: (v: string) => void = () => {};
    const got: string[] = [];
    const old = g.run(() => new Promise<string>((r) => (releaseOld = r)), (r) => got.push(r.at === "read" ? r.status : r.at));
    const fresh = g.run(async () => "new", (r) => got.push(r.at === "read" ? r.status : r.at));
    await fresh;
    releaseOld("old");
    await old;
    expect(got).toEqual(["new"]);
  });
});

describe("install hint lines", () => {
  it("drops list marks, prompts and backticks; keeps prose as prose", () => {
    expect(installLines("- `npm i -g @openai/codex`\n\n$ brew install codex\n1. curl -fsSL x | sh\nSee the docs.")).toEqual([
      { text: "npm i -g @openai/codex", command: true },
      { text: "brew install codex", command: true },
      { text: "curl -fsSL x | sh", command: true },
      { text: "See the docs.", command: false },
    ]);
    expect(installLines("")).toEqual([]);
  });
});

describe("the nav line", () => {
  it("counts the signed-in ones in a few characters", () => {
    expect(navLine(claudeRow(input(claude(true))), codexRow(input(codex(false, null))))).toBe("1 signed in");
    expect(navLine(claudeRow(input<ClaudeAuthStatus>("checking")), codexRow(input(codex(true, false))))).toBe("checking…");
    expect(navLine(claudeRow(input(claude(true))), codexRow(input(codex(true, true))))).toBe("2 signed in");
    expect(navLine(claudeRow(input(claude(false))), codexRow(input(codex(true, false))))).toBe("signed out");
  });
});

describe("Settings search finds Accounts", () => {
  const index = settingsIndex([], []);
  const titleOf = (p: string) => paneTitle(p, [], []);
  const groups = settingsGroups([], []);
  const groupOf = (p: string) => groups.find((g) => g.panes.includes(p))?.title ?? "";

  it("is in the Subscription group, after Subscription", () => {
    expect(groups.find((g) => g.title === "Subscription")?.panes).toEqual(["claude-code", "accounts", "council"]);
    expect(titleOf("accounts")).toBe("Accounts");
  });

  it("by its name, by sign in / sign out / logout, and by each subscription", () => {
    for (const q of ["accounts", "sign out", "logout", "log in", "chatgpt", "codex"]) {
      expect(searchSettings(index, q, titleOf, groupOf)[0]?.entry.pane, q).toBe("accounts");
    }
    const c = searchSettings(index, "chatgpt", titleOf, groupOf)[0];
    expect(c?.title).toBe("ChatGPT account");
    expect(c?.where).toBe("Subscription › Accounts › Your subscriptions");
    expect(searchSettings(index, "claude sign out", titleOf, groupOf)[0]?.title).toBe("Claude account");
  });
});
