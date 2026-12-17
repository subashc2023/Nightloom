// Item 1326 (review): Gemini's signed-in ask starts `agy acp`, so it runs only on Check again, on Settings
// opening at most once per 10 min, and in a 15 s / 3 min sign-in poll that stops at the first Signed in —
// never on window focus.
import { beforeEach, describe, expect, it, vi } from "vitest";

const asks = { n: 0, signedIn: false as boolean | null };
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock("../api", () => ({
  codexStatus: async () => ({ installed: true, binary: "/x/codex", version: "1", signed_in: true, install_hint: "" }),
  geminiStatus: async () => ({ installed: true, binary: "/x/agy", version: "1", signed_in: null, install_hint: "" }),
  geminiAccountStatus: async () => {
    asks.n++;
    return { installed: true, binary: "/x/agy", version: "1", signed_in: asks.signedIn, can_sign_out: true, install_hint: "" };
  },
  terminalWrite: async () => {},
  claudeAuthLogout: async () => {},
  codexSignOut: async () => {},
  geminiSignOut: async () => {},
  codexSignInWaiting: async () => false,
}));
vi.mock("../claudeAuth.svelte", () => ({
  auth: { binary: null, signedIn: true, home: null, phase: "idle" },
  probeAuth: async () => true,
  signIn: async () => {},
}));
vi.mock("../state.svelte", () => ({
  addToast: () => {},
  turnsRunning: () => false,
  app: { codexPlan: {} },
  refreshCodexPlan: async () => {},
}));
// Item 1325: Gemini's Sign in opens a loose shell (Settings' inline terminal), not a dock tab.
vi.mock("../terminal.svelte", () => {
  const term = { loose: [] as { id: number; exit: null }[] };
  let next = 1;
  return {
    term,
    terminalCwd: () => "/tmp",
    openLooseShell: async () => {
      const row = { id: next++, exit: null };
      term.loose.push(row);
      return row;
    },
    closeLooseShell: (id: number) => {
      const i = term.loose.findIndex((s) => s.id === id);
      if (i >= 0) term.loose.splice(i, 1);
    },
    dockLooseShell: () => false,
  };
});

const store = await import("./accounts.svelte");

describe("when the Gemini row asks agy", () => {
  beforeEach(() => {
    asks.n = 0;
    asks.signedIn = false;
  });

  it("geminiDue: Check again always, focus never, opening only with no answer or one 10 min old", () => {
    const t = 1_000_000_000;
    expect(store.geminiDue("check", t, t, true)).toBe(true);
    expect(store.geminiDue("focus", t, 0, false)).toBe(false);
    expect(store.geminiDue("open", t, 0, false)).toBe(true);
    expect(store.geminiDue("open", t + 60_000, t, true)).toBe(false);
    expect(store.geminiDue("open", t + store.GEMINI_CACHE_MS, t, true)).toBe(true);
  });

  it("opening twice asks once; focus never asks; Check again asks", async () => {
    await store.refreshAccounts();
    expect(asks.n).toBe(1);
    await store.refreshAccounts();
    expect(asks.n).toBe(1);
    await store.refreshAccounts(false, "focus");
    expect(asks.n).toBe(1);
    await store.refreshAccounts(true);
    expect(asks.n).toBe(2);
  });

  it("after Sign in: one ask per 15 s, at most 3 min, stopping at the first Signed in", async () => {
    vi.useFakeTimers();
    try {
      await store.signInTo("gemini");
      expect(store.accounts.geminiPhase).toBe("typed");
      expect(asks.n).toBe(0);
      await vi.advanceTimersByTimeAsync(15_000);
      expect(asks.n).toBe(1);
      asks.signedIn = true;
      await vi.advanceTimersByTimeAsync(15_000);
      expect(asks.n).toBe(2);
      expect(store.accounts.geminiPhase).toBe("idle");
      await vi.advanceTimersByTimeAsync(5 * 60_000);
      expect(asks.n).toBe(2);

      // Never signed in: the poll ends by 3 min (12 asks at most).
      asks.n = 0;
      asks.signedIn = false;
      await store.signInTo("gemini");
      await vi.advanceTimersByTimeAsync(10 * 60_000);
      expect(asks.n).toBeLessThanOrEqual(12);
      expect(asks.n).toBeGreaterThanOrEqual(11);
    } finally {
      vi.useRealTimers();
      store.stopGeminiPoll();
    }
  });
});
