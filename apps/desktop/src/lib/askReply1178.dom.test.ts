// @vitest-environment happy-dom
/*
 * Item 1178: on a ChatGPT (Codex) or Gemini chat, a message he sends while the model's question card waits
 * answers it, as on Claude (item 522): the card is answered with his words (`approve_call` deny + reply, which the
 * backend's gate hands the turn as `question::reply_answers`), the card closes, and the queued row leaves once the
 * turn reports the message delivered. The turn's half is tested in Rust (codex/engine.rs, gemini/tests.rs:
 * "…a_message_sent_while_the_…_question_waits_answers_it"). A permission prompt on these engines is not
 * answered by a message.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendCodex: vi.fn(),
  sendGemini: vi.fn(),
  steerCodex: vi.fn(async () => {}),
  approveCall: vi.fn(async () => null),
  injectMessage: vi.fn(async () => false),
  listSessions: vi.fn(async () => []),
  transcript: vi.fn(async () => []),
  planUsage: vi.fn(async () => null),
  notify: vi.fn(async () => null),
  idleSeconds: vi.fn(async () => 0),
  powerHold: vi.fn(async () => null),
  promptPending: vi.fn(async () => null),
  claudeAuthStatus: vi.fn(async () => null),
  codexStatus: vi.fn(async () => ({ installed: true, binary: "/x/codex", version: "1", signed_in: true, install_hint: "" })),
  codexModels: vi.fn(async () => []),
}));

await import("./asides.svelte");
const api = await import("./api");
const { app, applyTurnEvent, injectIntoTurn, openChatKey, send } = await import("./state.svelte");
const { drafts, enqueueMessage, readDraft } = await import("./drafts.svelte");
const { pendingFor } = await import("./askReply");
const ApprovalPrompt = (await import("./ApprovalPrompt.svelte")).default;

const CHAT = "c0de0000-0000-4000-8000-000000001178";
const conn = (engine: string) =>
  ({ engine, provider: engine, model: "m", contextLimit: 200_000, thinking: "default", tools: true, price: null, mcp: [], reviewers: [], workspace: "/w", search: null, knowledge: null, agent: null, folders: [] }) as never;
// The card input `crate::question::from_codex` / `from_gemini` build (Claude Code's shape).
const question = (id: string) =>
  ({
    id,
    name: "AskUserQuestion",
    effect: "mutating",
    chat: CHAT,
    input: { questions: [{ question: "Which color do you prefer?", header: "Color", options: [{ label: "Red", description: "" }, { label: "Blue", description: "" }], multiSelect: false }] },
  }) as never;
const approve = vi.mocked(api.approveCall);
let finish: (r: unknown) => void = () => {};
let going: Promise<void> = Promise.resolve();
let mounted: Record<string, unknown>[] = [];

/** A turn running in the chat on screen with the question card up, drawn. */
async function asked(engine: string, id: string): Promise<{ key: string; host: HTMLElement }> {
  const sender = engine === "codex" ? vi.mocked(api.sendCodex) : vi.mocked(api.sendGemini);
  sender.mockImplementation(() => new Promise((res) => (finish = res as never)) as never);
  going = send("ask me");
  await vi.waitFor(() => expect(sender).toHaveBeenCalledTimes(1));
  expect(app.busy).toBe(true);
  const r = question(id);
  app.pendingApprovals.push(r);
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(ApprovalPrompt, { target: host, props: { req: r } as never }));
  flushSync();
  await tick();
  return { key: openChatKey(), host };
}

beforeEach(() => {
  vi.clearAllMocks();
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.project = { id: "p1", name: "P" } as never;
  app.activeSessionId = CHAT;
  app.sessions = [{ id: CHAT, title: "Colors" }] as never;
  app.events = [];
  app.busy = false;
  app.parked = null;
  app.error = null;
  app.toasts = [];
  app.pendingApprovals = [];
  app.view = "chat";
  document.body.innerHTML = "";
});
afterEach(async () => {
  finish({ delivered: [], notices: [], is_error: false, refused: [] });
  await going;
  for (const c of mounted) unmount(c);
  mounted = [];
  app.connection = null;
});

describe.each(["codex", "gemini"])("1178: a message sent while a %s question waits answers it", (engine) => {
  it("goes as the answer at once, the card closes, and the row leaves when the turn reports it", async () => {
    app.draft.engine = engine as never;
    app.connection = conn(engine);
    const { key, host } = await asked(engine, `${engine}-q`);
    expect(host.querySelector(".qcard"), "the card is up").toBeTruthy();
    const row = enqueueMessage(key, "  neither — use green  ", []);
    await injectIntoTurn(key, row);
    // Not handed into the running reply: it is the question's answer.
    expect(api.injectMessage).not.toHaveBeenCalled();
    expect(api.steerCodex).not.toHaveBeenCalled();
    expect(approve).toHaveBeenCalledTimes(1);
    const args = approve.mock.calls[0]!;
    expect(args.slice(0, 3)).toEqual([`${engine}-q`, "AskUserQuestion", "deny"]);
    const reply = args[7] as { text: string; id: string };
    expect(reply.text).toBe("neither — use green");
    // The card closes: nothing waits on him any more.
    expect(app.pendingApprovals).toEqual([]);
    expect(pendingFor(app.pendingApprovals, engine)).toBeNull();
    // Queued, marked, until the turn says it has it — then gone.
    expect(readDraft(key).queue[0]?.inject).toMatchObject({ id: reply.id, reply: true });
    applyTurnEvent({ type: "tool_result", tool_use_id: `${engine}-q`, name: "AskUserQuestion", content: "…", is_error: true, chat: CHAT } as never);
    applyTurnEvent({ type: "message_delivered", id: reply.id, text: reply.text, after: "in place of an answer to AskUserQuestion", chat: CHAT } as never);
    expect(readDraft(key).queue).toEqual([]);
  });

  it("an answer the backend does not take puts the card back and leaves the row queued", async () => {
    app.draft.engine = engine as never;
    app.connection = conn(engine);
    const { key } = await asked(engine, `${engine}-q2`);
    approve.mockRejectedValueOnce("that prompt is no longer waiting: its turn has ended");
    const row = enqueueMessage(key, "green", []);
    await injectIntoTurn(key, row);
    expect(app.pendingApprovals.map((r) => r.id)).toEqual([`${engine}-q2`]);
    expect(readDraft(key).queue).toHaveLength(1);
    expect(readDraft(key).queue[0]?.inject).toBeUndefined();
  });

  it("only a question card takes a message: a permission prompt does not", () => {
    const bash = { id: "b1", name: "Bash", input: {}, effect: "mutating", chat: CHAT } as never;
    expect(pendingFor([bash], engine)).toBeNull();
    const q = question("q");
    expect(pendingFor([bash, q], engine)).toBe(q);
  });
});
