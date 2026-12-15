import { beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "./api";
import { readDraft } from "./drafts.svelte";
import {
  HISTORY_MARK,
  READ_ORDER,
  beginWrapUp,
  clearDefaultReadOrder,
  handoff,
  noteAgentTurnEnd,
  noteFill,
  noteCodeProject,
  readOrder,
  resetHandoff,
  setDefaultReadOrder,
  setReadOrder,
} from "./handoff.svelte";
import { app, continueChat, historyFrom } from "./state.svelte";
import type { SessionEvent } from "./types";
// test-change: item 1277 (2026-12-14) — no reading raises the hand-off notice by itself any more
// (`autoNotice`, off in the app); these tests cover the notice's machinery, kept for his own Hand off,
// so they turn the old rule back on for themselves.
import { autoNotice as autoNotice1277 } from "./handoff.svelte";
import { afterEach as afterEach1277, beforeEach as beforeEach1277 } from "vitest";
beforeEach1277(() => {
  autoNotice1277.on = true;
});
afterEach1277(() => {
  autoNotice1277.on = false;
});

/**
 * The automated hand-off end to end against a scripted engine (nightshift
 * backlog 193): the engine's side is a script — usage readings as the
 * window fills, the wrap-up's reply with its `start-prompt` block — and the
 * backend's `continue_session` is a stub that answers with a new linked
 * chat. What is checked is what he would see: the new chat's box holds the
 * read order and then the model's start prompt, not sent.
 */
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  continueSession: vi.fn(async () => ({ session: "chat-next", events: [], forked: true })),
  listSessions: vi.fn(async () => []),
}));

const at = "2026-09-25T03:00:00Z";

/** One scripted engine turn: his message and the model's reply. */
function turn(user: string, reply: string): SessionEvent[] {
  return [
    { event: "user_message", text: user, at },
    {
      event: "assistant_message",
      model: "claude-haiku-4-5",
      blocks: [{ type: "text", text: reply }],
      stop_reason: "end_turn",
      usage: { input_tokens: 1, output_tokens: 1 },
      at,
    },
  ] as unknown as SessionEvent[];
}

/** The script, up to the wrap-up's reply: the fill climbs past the mark,
 *  the wrap-up goes, the reply ends with the block (or without one). */
function runScript(chat: string, reply: string): void {
  resetHandoff();
  app.activeSessionId = chat;
  app.busy = false;
  const limit = 200_000;
  // Ordinary turns: usage events mid-turn, then the turn's end.
  noteFill(chat, 60_000, limit, false);
  noteAgentTurnEnd(chat, 90_000, limit, turn("go on", "working"));
  expect(handoff.stage).toBe("idle");
  noteFill(chat, 130_000, limit, false);
  noteAgentTurnEnd(chat, 145_000, limit, turn("go on", "more work"));
  expect(handoff.stage).toBe("due");
  // Wrap up now: the wrap-up's own turn.
  beginWrapUp(chat);
  noteFill(chat, 150_000, limit, false);
  expect(handoff.stage).toBe("wrapping");
  noteAgentTurnEnd(chat, 152_000, limit, turn("wrap up", reply));
  expect(handoff.stage).toBe("wrapped");
}

const REPLY =
  "Added the STATE section to HANDOFF.md.\n\n```start-prompt\nChanged since: the parser test is red. First fix src/parse.ts.\n```\n";

describe("the automated hand-off against a scripted engine", () => {
  beforeEach(() => {
    vi.mocked(api.continueSession).mockClear();
    clearDefaultReadOrder();
  });

  it("opens the linked chat with the model's start prompt alone, unsent (item 520)", async () => {
    runScript("chat-full", REPLY);
    await continueChat();
    expect(vi.mocked(api.continueSession)).toHaveBeenCalledTimes(1);
    expect(app.activeSessionId).toBe("chat-next");
    const box = readDraft("chat-next").text;
    // Item 1025 review (MEDIUM 1): a chat the sidebar does not list gets no history pointer.
    expect(box).toBe("Changed since: the parser test is red. First fix src/parse.ts.");
    // Nothing sent: the new chat's log is what the backend returned.
    expect(app.events).toEqual([]);
    expect(readDraft("chat-next").queue).toHaveLength(0);
    expect(handoff.stage).toBe("idle");
  });

  it("a chat's own read order does not go above a prompt (item 520), but the new chat keeps it", async () => {
    setDefaultReadOrder("Read PLAN.md first.");
    runScript("chat-own", REPLY);
    setReadOrder("chat-own", "Read NOTES.md, then PLAN.md.");
    await continueChat();
    expect(readDraft("chat-next").text.startsWith("Changed since:")).toBe(true);
    expect(readOrder("chat-next")).toBe("Read NOTES.md, then PLAN.md.");
  });

  it("opens with the read order alone when the reply had no block, and says so", async () => {
    // Item 1007: the built-in read order is a code project's.
    noteCodeProject("chat-noblock", true);
    noteCodeProject("chat-next", true);
    runScript("chat-noblock", "HANDOFF.md written.");
    expect(handoff.startPrompt).toBeNull();
    await continueChat();
    expect(readDraft("chat-next").text).toBe(READ_ORDER);
    expect(handoff.noStartPromptChat).toBe("chat-next");
  });

  it("opens with the start prompt alone when the read order is blank", async () => {
    setDefaultReadOrder("");
    runScript("chat-blank", REPLY);
    await continueChat();
    expect(readDraft("chat-next").text).toBe("Changed since: the parser test is red. First fix src/parse.ts.");
  });

  it("item 1025: names the previous chat's title and log when the sidebar lists it", async () => {
    runScript("chat-listed", REPLY);
    app.sessions = [
      { id: "chat-listed", path: "/tmp/sessions/chat-listed.jsonl", modified: "2026-11-26T22:00:00Z", user_turns: 3, first_user: "go", title: "Parser work" },
    ];
    await continueChat();
    const box = readDraft("chat-next").text;
    expect(box.startsWith("Changed since: the parser test is red. First fix src/parse.ts.\n\n" + HISTORY_MARK)).toBe(true);
    expect(box).toContain('search_chats with scope "chain"');
    expect(box).toContain("“Parser work”, chat chat-listed, 2026-11-26");
    expect(box).toContain("/tmp/sessions/chat-listed.jsonl");
    app.sessions = [];
  });

  it("1025 review (MEDIUM 1): historyFrom has nothing for an unlisted, incognito or log-less chat", () => {
    app.sessions = [
      { id: "listed", path: "/tmp/l.jsonl", modified: "2026-11-26T22:00:00Z", user_turns: 1, first_user: "go", title: "L" },
      { id: "incog", path: "/tmp/i.jsonl", modified: "2026-11-26T22:00:00Z", user_turns: 1, first_user: "go", title: "I", mode: "incognito" },
      { id: "nolog", path: "", modified: "2026-11-26T22:00:00Z", user_turns: 1, first_user: "go", title: "N" },
    ];
    expect(historyFrom("listed")?.path).toBe("/tmp/l.jsonl");
    expect(historyFrom("unlisted")).toBeNull();
    expect(historyFrom("incog")).toBeNull();
    expect(historyFrom("nolog")).toBeNull();
    app.sessions = [];
  });

  it("1025 review: an incognito chat, though listed, gets no pointer", async () => {
    runScript("chat-incog", REPLY);
    app.sessions = [
      { id: "chat-incog", path: "/tmp/sessions/chat-incog.jsonl", modified: "2026-11-26T22:00:00Z", user_turns: 3, first_user: "go", title: "Secret", mode: "incognito" },
    ];
    await continueChat();
    expect(readDraft("chat-next").text).not.toContain(HISTORY_MARK);
    app.sessions = [];
  });
});
