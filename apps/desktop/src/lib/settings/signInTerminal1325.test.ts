// Item 1325 (his ask): Sign in on an Accounts row opens the terminal just below that row, inside Settings; it
// closes itself once the row reads Signed in; Settings closing mid-sign-in never ends the sign-in (it becomes
// a terminal tab). On the old code the first case failed: Sign in opened a dock tab behind Settings.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "svelte/server";

const be = {
  next: 40,
  typed: [] as [number, string][],
  closed: [] as number[],
  geminiSignedIn: false as boolean | null,
  claudeSignedIn: false as boolean | null,
};
const handlers = new Map<string, (e: { payload: unknown }) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, fn: (e: { payload: unknown }) => void) => {
    handlers.set(name, fn);
    return () => {};
  },
  emit: async () => {},
}));
vi.mock("@tauri-apps/api/path", () => ({ homeDir: async () => "/Users/me" }));
vi.mock("../api", async (orig) => ({
  ...(await orig<typeof import("../api")>()),
  terminalOpen: vi.fn(async (cwd: string) => ({ id: be.next++, shell: "zsh", cwd, pid: 1 })),
  terminalWrite: vi.fn(async (id: number, data: string) => {
    be.typed.push([id, data]);
    return null;
  }),
  terminalClose: vi.fn(async (id: number) => {
    be.closed.push(id);
  }),
  terminalResize: vi.fn(async () => {}),
  claudeAuthStatus: vi.fn(async () => ({ binary: "/x/claude", signed_in: be.claudeSignedIn, home: "/Users/me" })),
  codexStatus: vi.fn(async () => ({ installed: true, binary: "/x/codex", version: "1", signed_in: true, install_hint: "" })),
  codexSignInWaiting: vi.fn(async () => false),
  geminiStatus: vi.fn(async () => ({ installed: true, binary: "/x/agy", version: "1", signed_in: null, install_hint: "" })),
  geminiAccountStatus: vi.fn(async () => ({
    installed: true,
    binary: "/x/agy",
    version: "1",
    signed_in: be.geminiSignedIn,
    can_sign_out: true,
    install_hint: "",
  })),
}));

const { app } = await import("../state.svelte");
const { term, keepLive, looseFocused, takeMenuCommand } = await import("../terminal.svelte");
const { resetAuthForTest } = await import("../claudeAuth.svelte");
const store = await import("./accounts.svelte");
const inline = await import("./inlineSignIn.svelte");
const { default: AccountsPane } = await import("./AccountsPane.svelte");

function reset() {
  inline.resetSignInTermsForTest();
  resetAuthForTest();
  store.stopGeminiPoll();
  term.loose.splice(0);
  term.shells.splice(0);
  for (const k of Object.keys(term.docks)) delete term.docks[k];
  term.pane = null;
  be.typed.length = 0;
  be.closed.length = 0;
  be.geminiSignedIn = false;
  be.claudeSignedIn = false;
  store.accounts.geminiPhase = "idle";
  store.accounts.gemini = { at: "checking" };
  app.toasts.splice(0);
}

describe("item 1325: the sign-in terminal inside Settings", () => {
  beforeEach(reset);

  it("Gemini's Sign in opens a terminal below its row, in no dock, with the CLI typed in", async () => {
    await store.signInTo("gemini");
    expect(term.loose).toHaveLength(1);
    expect(term.shells).toHaveLength(0);
    expect(Object.keys(term.docks)).toEqual([]);
    const id = term.loose[0].id;
    expect(inline.signInTerms.open.gemini?.shell).toBe(id);
    expect(be.typed).toEqual([[id, "'/x/agy'\r"]]);
    expect(store.accounts.geminiPhase).toBe("typed");
    // Drawn just below the Gemini row: after its group opens, before the Check again foot.
    store.accounts.gemini = { at: "read", status: { installed: true, binary: "/x/agy", version: "1", signed_in: false, install_hint: "" } };
    const html = render(AccountsPane).body;
    const row = html.indexOf('aria-label="Gemini account"');
    const termAt = html.indexOf('aria-label="Gemini sign-in terminal"');
    expect(row).toBeGreaterThan(-1);
    expect(termAt).toBeGreaterThan(row);
    expect(termAt).toBeLessThan(html.indexOf("Check again"));
    expect(html).toContain("Finish in the terminal below");
  });

  it("a second Sign in gives the open terminal the keyboard instead of opening another", async () => {
    await store.signInTo("gemini");
    const tick = inline.signInTerms.focusTick;
    await store.signInTo("gemini");
    expect(term.loose).toHaveLength(1);
    expect(inline.signInTerms.focusTick).toBe(tick + 1);
  });

  it("closes itself once the row reads Signed in, and leaves a short line", async () => {
    vi.useFakeTimers();
    try {
      await store.signInTo("gemini");
      const id = term.loose[0].id;
      be.geminiSignedIn = true;
      await vi.advanceTimersByTimeAsync(store.GEMINI_POLL_MS);
      expect(store.accounts.geminiPhase).toBe("idle");
      expect(term.loose).toHaveLength(0);
      expect(be.closed).toContain(id);
      expect(inline.signInTerms.open.gemini).toBeNull();
      expect(inline.signInTerms.done.gemini).toMatch(/Signed in to Gemini/);
      expect(render(AccountsPane).body).toContain("Signed in to Gemini");
      await vi.advanceTimersByTimeAsync(inline.DONE_LINE_MS);
      expect(inline.signInTerms.done.gemini).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("Claude's Sign in types its login below the row too, and closes when Claude says signed in", async () => {
    await store.signInTo("claude");
    expect(term.loose).toHaveLength(1);
    expect(be.typed[0][1]).toMatch(/auth login\r$/);
    be.claudeSignedIn = true;
    await store.refreshAccounts();
    expect(term.loose).toHaveLength(0);
    expect(inline.signInTerms.done.claude).toMatch(/Signed in to Claude/);
  });

  it("the program ending with no sign-in leaves the terminal there, with its exit", async () => {
    await store.signInTo("gemini");
    const id = term.loose[0].id;
    handlers.get("terminal-exit")?.({ payload: { id, code: 1, signal: null } });
    expect(term.loose[0].exit).toEqual({ code: 1, signal: null });
    await store.settleInline();
    expect(term.loose).toHaveLength(1);
    expect(inline.signInTerms.open.gemini?.shell).toBe(id);
  });

  it("Settings closing mid-sign-in: the sign-in carries on as a terminal tab, never ended", async () => {
    await store.signInTo("gemini");
    const id = term.loose[0].id;
    await inline.handOffSignIns();
    expect(be.closed).not.toContain(id);
    expect(term.loose).toHaveLength(0);
    const row = term.shells.find((s) => s.id === id);
    expect(row).toBeTruthy();
    const dock = term.docks[row!.pane!];
    expect(dock).toMatchObject({ open: true, collapsed: false, active: id });
    expect(inline.signInTerms.open.gemini).toBeNull();
    expect(app.toasts.some((t) => /Gemini sign-in moved to a terminal tab/.test(t.text))).toBe(true);
  });

  it("Settings closing after the program ended: the dead terminal just goes", async () => {
    await store.signInTo("gemini");
    const id = term.loose[0].id;
    handlers.get("terminal-exit")?.({ payload: { id, code: 0, signal: null } });
    await inline.handOffSignIns();
    expect(be.closed).toContain(id);
    expect(term.shells).toHaveLength(0);
  });

  it("Open as a tab moves it to the dock; Close ends it", async () => {
    await store.signInTo("gemini");
    const a = term.loose[0].id;
    expect(await inline.dockInline("gemini")).toBe(true);
    expect(term.shells.map((s) => s.id)).toEqual([a]);
    await store.signInTo("gemini");
    const b = term.loose[0].id;
    await inline.closeInline("gemini");
    expect(be.closed).toContain(b);
    expect(term.loose).toHaveLength(0);
  });

  // Review 2: Claude's own poll gave up (phase back to idle) before he finished; a later read still closes it.
  it("Claude: a signed-in read after the poll gave up still closes the terminal", async () => {
    await store.signInTo("claude");
    expect(term.loose).toHaveLength(1);
    const { auth } = await import("../claudeAuth.svelte");
    auth.phase = "idle";
    be.claudeSignedIn = true;
    await store.recheck("claude");
    expect(term.loose).toHaveLength(0);
    expect(inline.signInTerms.done.claude).toMatch(/Signed in to Claude/);
  });

  // Review 3: with the keyboard in the sign-in terminal, the tab chords are its (⌘W never closes a chat tab
  // behind Settings).
  it("the tab chords stay with the sign-in terminal while it has the keyboard", async () => {
    await store.signInTo("gemini");
    const id = term.loose[0].id;
    const inside = { tag: "textarea" };
    const host = { contains: (el: unknown) => el === inside, remove: () => {} };
    keepLive(id, { host, xterm: null, fit: null, exitWritten: false, size: () => ({ cols: 80, rows: 12 }), announce: () => {}, dispose: () => {} } as never);
    expect(looseFocused(inside as never)).toBe(true);
    expect(looseFocused({} as never)).toBe(false);
    const g = globalThis as { document?: unknown };
    const had = g.document;
    g.document = { activeElement: inside };
    try {
      expect(takeMenuCommand("close_tab")).toBe(true);
      expect(takeMenuCommand("next_tab")).toBe(true);
      expect(term.loose).toHaveLength(1);
      g.document = { activeElement: {} };
      expect(takeMenuCommand("close_tab")).toBe(false);
    } finally {
      g.document = had;
    }
  });
});
