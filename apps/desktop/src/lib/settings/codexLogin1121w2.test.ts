// Item 1121 wave 2: ChatGPT's sign-in inside Nightloom — the store follows Codex's login events, a press
// starts the login (never a terminal tab), Cancel stops it, and a reopened pane picks up a waiting one.
import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: string[] = [];
let handler: ((ev: { payload: { phase: string; message: string | null } }) => void) | null = null;
let waiting = false;
let signedIn = false;
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_name: string, h: typeof handler) => {
    handler = h;
    return () => {};
  },
  emit: async () => {},
}));
vi.mock("../api", () => ({
  codexStatus: async () => ({ installed: true, binary: "/x/codex", version: "1", signed_in: signedIn, install_hint: "" }),
  codexSignIn: async () => {
    calls.push("sign-in");
    return true;
  },
  codexSignInCancel: async () => {
    calls.push("cancel");
  },
  codexSignInWaiting: async () => waiting,
  terminalWrite: async () => {
    calls.push("terminal");
  },
  claudeAuthLogout: async () => {},
  codexSignOut: async () => {},
}));
vi.mock("../claudeAuth.svelte", () => ({
  auth: { binary: null, signedIn: false, home: null, phase: "idle" },
  probeAuth: async () => true,
  signIn: async () => {},
}));
const planState = vi.hoisted(() => ({ app: { codexPlan: null as unknown }, reads: 0 }));
vi.mock("../state.svelte", () => ({
  addToast: () => {},
  turnsRunning: () => false,
  app: planState.app,
  refreshCodexPlan: async () => {
    planState.reads++;
  },
}));
vi.mock("../terminal.svelte", () => ({
  newShell: async () => {
    calls.push("shell");
    return { id: "t" };
  },
}));

const store = await import("./accounts.svelte");

describe("ChatGPT sign-in inside Nightloom", () => {
  beforeEach(() => {
    calls.length = 0;
    waiting = false;
    signedIn = false;
    store.accounts.codexPhase = "idle";
    store.accounts.errors.codex = null;
  });

  it("Sign in starts Codex's login, opens no terminal, and waits for the browser", async () => {
    await store.signInTo("codex");
    expect(calls).toEqual(["sign-in"]);
    expect(store.accounts.codexPhase).toBe("typed");
    expect(store.rows().codex.actions.map((a) => a.id)).toEqual(["cancel"]);
    store.stopCodexPoll();
  });

  it("the events move the row: signed in, canceled, failed with its words", async () => {
    await store.followCodexLogin();
    expect(handler).not.toBeNull();
    handler!({ payload: { phase: "waiting", message: null } });
    expect(store.accounts.codexPhase).toBe("typed");
    signedIn = true;
    handler!({ payload: { phase: "signed-in", message: null } });
    expect(store.accounts.codexPhase).toBe("idle");
    handler!({ payload: { phase: "timed-out", message: "The browser was not finished within 10 minutes." } });
    expect(store.accounts.codexPhase).toBe("failed");
    expect(store.accounts.errors.codex).toContain("10 minutes");
    handler!({ payload: { phase: "canceled", message: null } });
    expect(store.accounts.codexPhase).toBe("idle");
  });

  it("Cancel stops the login and the row returns to Sign in", async () => {
    store.accounts.codexPhase = "typed";
    await store.cancelCodexSignIn();
    expect(calls).toEqual(["cancel"]);
    expect(store.accounts.codexPhase).toBe("idle");
  });

  it("a pane reopened while a login waits shows it waiting", async () => {
    waiting = true;
    await store.followCodexLogin();
    expect(store.accounts.codexPhase).toBe("typed");
  });

  it("already signed in: nothing starts", async () => {
    signedIn = true;
    await store.signInTo("codex");
    expect(calls).toEqual([]);
    expect(store.accounts.codexPhase).toBe("idle");
  });

  it("the ChatGPT plan chip follows the sign-in: signed out drops the reading, signed in reads one (review)", async () => {
    planState.app.codexPlan = { windows: [], plan: "free", limit_reached: false, sampled_at_ms: 1 };
    signedIn = false;
    await store.refreshAccounts();
    expect(planState.app.codexPlan).toBeNull();
    planState.reads = 0;
    signedIn = true;
    await store.refreshAccounts();
    expect(planState.reads).toBe(1);
  });
});
