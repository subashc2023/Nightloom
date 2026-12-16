import { beforeEach, describe, expect, it, vi } from "vitest";

// Full review 2026-12-16 (the fr-rust report's "not fixed" note): a limit
// resume keeps its chat's agent spec (`reserve_chat_agent(chat, true)`), and
// the Rust side reads a kept spec as "queued" (`auto_compact::queued_for`).
// Before this fix a resume that was cancelled, replaced, or overtaken by a
// message he sent in the chat never let it go, so that chat never
// auto-compacted again. The real `state.svelte.ts`, the backend mocked.

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(),
  canSendInChat: vi.fn(async () => null),
  reserveChatAgent: vi.fn(async () => true),
  armWake: vi.fn(async () => null),
  scheduleLog: vi.fn(async () => null),
  transcript: vi.fn(async () => []),
  listSessions: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
  notify: vi.fn(async () => null),
  idleSeconds: vi.fn(async () => 0),
}));

const api = await import("./api");
const { app, clearResumes, resumeAfterLimit, resumes, send: sendTyped, sendInChat } = await import("./state.svelte");
const { reloadScheduled } = await import("./scheduled.svelte");

const COLLEGE = { id: "p-college", name: "College" };
const A = "chat-a";
const send = vi.mocked(api.sendAgent);
const turns = new Map<string, (r: unknown) => void>();

async function settle(): Promise<void> {
  for (let i = 0; i < 40; i++) await Promise.resolve();
}

const ok = { delivered: [], notices: [], is_error: false, refused: [], limit: null };
const limited = (resetsAtMs: number) => ({
  ...ok,
  limit: { resets_at: resetsAtMs / 1000, window: "five_hour", text: "You've hit your session limit", subagents: [] },
});
const reserveCalls = (keep: boolean) => vi.mocked(api.reserveChatAgent).mock.calls.filter((c) => c[0] === A && c[1] === keep);

/** Chat A, on screen, paused by the limit with a time: its spec is kept. */
async function pausedOnScreen(): Promise<void> {
  app.activeSessionId = A;
  app.project = COLLEGE as never;
  sendInChat(A, COLLEGE, "work", [], () => {});
  await settle();
  turns.get(A) ? turns.get(A)!(limited(Date.now() + 3600_000)) : turns.get("screen")!(limited(Date.now() + 3600_000));
  await settle();
  expect(resumes[A]?.at).not.toBeNull();
  expect(reserveCalls(true).length).toBeGreaterThan(0);
  vi.mocked(api.reserveChatAgent).mockClear();
}

beforeEach(() => {
  vi.clearAllMocks();
  clearResumes();
  reloadScheduled(null, 0);
  turns.clear();
  for (const k of Object.keys(app.background)) delete app.background[k];
  app.connection = { engine: "claude-code", contextLimit: 200_000 } as never;
  app.connecting = false;
  app.busy = false;
  app.error = null;
  app.toasts = [];
  app.sessions = [];
  app.events = [];
  app.limitPause = null;
  app.limitResumeAt = null;
  send.mockReset();
  send.mockImplementation(((...args: unknown[]) => {
    const target = args[7] as { chat: string } | undefined;
    return new Promise((r) => turns.set(target?.chat ?? "screen", r));
  }) as never);
});

describe("full review 2026-12-16 — a limit resume's kept spec is let go", () => {
  it("when he cancels the resume", async () => {
    await pausedOnScreen();
    app.limitPause = resumes[A].pause as never;
    resumeAfterLimit(); // Cancel: the time is cleared
    expect(resumes[A].at).toBeNull();
    expect(reserveCalls(false).length).toBe(1);
  });

  it("when he sends in the chat before the resume's time", async () => {
    await pausedOnScreen();
    turns.clear();
    app.busy = false;
    void sendTyped("I'm back, go on");
    await settle();
    (turns.get(A) ?? turns.get("screen"))!(ok);
    await settle();
    expect(resumes[A]).toBeUndefined();
    expect(reserveCalls(false).length).toBeGreaterThan(0);
    expect(reserveCalls(true).length).toBe(0);
  });
});
