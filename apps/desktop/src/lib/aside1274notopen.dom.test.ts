// @vitest-environment happy-dom
/*
 * Item 1274 (his words, 2026-12-14, on the toast "Not sent — PoC 7 … is not the open chat, and an aside answers
 * from its context. Open it, then Send"): "why the fcuk would the main chat have to be 'open' for this to send in
 * either the pining assides or normal???". An aside sends from its own chat, whatever chat is open (another chat, or
 * none): the backend is told which chat (and its project), its log is that chat's, its engine is that chat's.
 */
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Aside } from "./state.svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
const calls: { cmd: string; args: Record<string, unknown> }[] = [];
const B_EVENTS = [
  { event: "user_message", text: "first", at: "2026-12-14T20:00:00Z" },
  { event: "assistant_message", blocks: [{ type: "text", text: "reply one" }], at: "2026-12-14T20:00:05Z" },
  { event: "user_message", text: "second", at: "2026-12-14T20:01:00Z" },
  { event: "assistant_message", blocks: [{ type: "text", text: "reply two" }], at: "2026-12-14T20:01:05Z" },
];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    if (cmd === "transcript") return args.chat === "chat-b" ? B_EVENTS : [];
    if (cmd === "ask_aside")
      return { answer: "an answer", is_error: false, notices: [], cache_read: 0, changes: [], pin: { session: "sess-b-aside", mode: "pinned" } };
    return null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app, asideOf, asideStash, askAside, followUpAside } = await import("./state.svelte");
const { chatHome, asideHost } = await import("./state/asides.svelte");
const { chatChoice } = await import("./state/connection.svelte");

function thread(id: number, over: Partial<Aside> = {}): Aside {
  return {
    id,
    uid: `uid-${id}`,
    quote: null,
    draft: false,
    anchor: null,
    turns: [{ seq: 9000 + id, question: "earlier", partial: "earlier answer", answer: "earlier answer", error: null, cancelled: false, cacheRead: 0, pinned: true }],
    cli: { session: "sess-b-aside", baseSession: "sess-b", sync: 1 },
    ...over,
  } as unknown as Aside;
}

const askCalls = () => calls.filter((c) => c.cmd === "ask_aside");

beforeEach(() => {
  calls.length = 0;
  asideStash.clear();
  app.asides = [];
  app.events = [];
  app.busy = false;
  // The open chat is a ChatGPT one: its engine must not decide the aside's.
  app.connection = { engine: "codex" } as never;
  chatChoice.choices.chats["chat-b"] = { engine: "claude-code", provider: "", model: "", agentModel: "opus" };
  chatHome.set("chat-b", { project: "proj-b", name: "B's project" });
});

describe("1274: an aside sends from its own chat, whatever is open", () => {
  for (const [label, open] of [
    ["another chat is open", "chat-a"],
    ["no chat is open", null],
  ] as const) {
    it(`a pinned follow-up sends while ${label} — to its own chat and project`, async () => {
      app.activeSessionId = open;
      asideStash.set("chat-b", [thread(1)]);
      const a = asideOf("chat-b", 1)!;
      expect(asideHost(a)).toMatchObject({ chat: "chat-b", open: false, project: "proj-b", engine: "claude-code" });
      await followUpAside("what now?", a);
      const asks = askCalls();
      expect(asks).toHaveLength(1);
      expect(asks[0]!.args).toMatchObject({ chat: "chat-b", project: "proj-b", text: "what now?" });
      expect((asks[0]!.args.pin as { session?: string }).session).toBe("sess-b-aside");
      expect(a.turns).toHaveLength(2);
      expect(a.turns[1]!.answer).toBe("an answer");
    });

    it(`a draft thread's first question asks in place while ${label} — never a new card on the open chat`, async () => {
      app.activeSessionId = open;
      asideStash.set("chat-b", [thread(2, { draft: true, turns: [], cli: undefined } as Partial<Aside>)]);
      const a = asideOf("chat-b", 2)!;
      await askAside("first question", null, a);
      expect(app.asides).toHaveLength(0);
      expect(a.draft).toBe(false);
      expect(a.turns).toHaveLength(1);
      const asks = askCalls();
      expect(asks).toHaveLength(1);
      expect(asks[0]!.args).toMatchObject({ chat: "chat-b", project: "proj-b" });
      // Its mark is its own chat's finished replies (read from chat B's log), not the open chat's (none).
      expect(a.cli?.sync).toBe(2);
    });
  }

  it("the updates block comes from the aside's own chat's log", async () => {
    app.activeSessionId = "chat-a";
    asideStash.set("chat-b", [thread(3, { addUpdates: true } as Partial<Aside>)]);
    const a = asideOf("chat-b", 3)!;
    await followUpAside("and?", a);
    const text = String(askCalls()[0]!.args.text);
    expect(text).toContain("reply two");
    expect(text).toContain("and?");
  });
});
