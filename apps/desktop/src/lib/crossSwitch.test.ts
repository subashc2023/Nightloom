import { describe, expect, it } from "vitest";
import { BUSY_LINE, crossing, runLinked, type CrossDeps } from "./crossSwitch";
import { briefPrompt } from "./pickerGroups";

// Item 1120, usage pass group A: the other company's model in a chat with
// messages starts a linked new chat seeded with a brief; the old chat is
// kept; the draft is carried; nothing is lost on any failure.

interface World {
  open: string | null;
  busy: boolean;
  connected: boolean;
  /** What the chat's model answers to the brief request; null: no block. */
  briefReply: string | null;
  existingBrief: string | null;
  failSend: boolean;
  connectOk: boolean;
  leaveDuringBrief: boolean;
  openThrows: boolean;
  drafts: Record<string, string>;
  sent: { chat: string | null; text: string }[];
  toasts: string[];
  connects: { chat: string; to: string; model: string }[];
  failed: boolean;
}
function world(o: Partial<World> = {}): World {
  return { open: "old", busy: false, connected: true, briefReply: "GOAL: ship the parser", existingBrief: null, failSend: false, connectOk: true, leaveDuringBrief: false, openThrows: false, drafts: {}, sent: [], toasts: [], connects: [], failed: false, ...o };
}
function deps(w: World): CrossDeps {
  let brief: string | null = w.existingBrief;
  return {
    busy: () => w.busy,
    chat: () => w.open,
    briefInLastReply: () => (w.open === "old" ? brief : null),
    lastExchange: () => ({ user: "fix the parser", reply: "Done: parser.rs" }),
    connected: () => w.connected,
    send: async (text) => {
      w.sent.push({ chat: w.open, text });
      w.failed = w.failSend;
      if (w.open === "old" && !w.failSend) brief = w.briefReply;
      if (w.leaveDuringBrief) w.open = "elsewhere";
    },
    sendFailed: () => w.failed,
    openLinked: async (from) => {
      if (w.openThrows) throw new Error("could not continue");
      expect(from).toBe("old");
      w.open = "new";
      return "new";
    },
    connectOn: async (chat, to, model) => {
      w.connects.push({ chat, to, model });
      return w.connectOk;
    },
    draftText: (chat) => w.drafts[chat] ?? "",
    setDraftText: (chat, text) => void (w.drafts[chat] = text),
    firstMessage: (b, from) => `${b}\n[history of ${from}]`,
    toast: (t) => void w.toasts.push(t),
  };
}

describe("a cross-company pick in a chat with messages", () => {
  it("asks this chat for a brief, opens the linked chat on the other engine, sends the brief there, carries the draft", async () => {
    const w = world({ drafts: { old: "half-typed thought" } });
    const r = await runLinked(deps(w), "codex", "gpt-5.5");
    expect(r).toEqual({ ok: true, chat: "new", brief: "written", sent: true });
    // One turn in the old chat (the brief request), then the brief in the new one.
    expect(w.sent).toEqual([
      { chat: "old", text: briefPrompt("codex") },
      { chat: "new", text: "GOAL: ship the parser\n[history of old]" },
    ]);
    expect(w.connects).toEqual([{ chat: "new", to: "codex", model: "gpt-5.5" }]);
    // The draft moved with him; the old chat's box no longer holds it.
    expect(w.drafts).toEqual({ old: "", new: "half-typed thought" });
    // Said before it happens.
    expect(w.toasts[0]).toBe("Asking this chat for a brief, then opening the ChatGPT chat");
    expect(crossing()).toBe(false);
  });

  it("a chat already wrapped up reuses its brief: no extra turn in the old chat", async () => {
    const w = world({ existingBrief: "the wrap-up's prompt" });
    const r = await runLinked(deps(w), "claude-code", "claude-opus-5-5");
    expect(r).toMatchObject({ ok: true, brief: "reused", sent: true });
    expect(w.sent).toEqual([{ chat: "new", text: "the wrap-up's prompt\n[history of old]" }]);
  });

  it("fallback quotes the last exchange when the reply wrote no brief, and says so", async () => {
    const w = world({ briefReply: null });
    const r = await runLinked(deps(w), "codex", "");
    expect(r).toMatchObject({ ok: true, brief: "fallback", sent: true });
    expect(w.sent[1].chat).toBe("new");
    expect(w.sent[1].text).toContain("No brief could be written, so this is the last exchange");
    expect(w.sent[1].text).toContain("> fix the parser");
    expect(w.toasts).toContain("No brief could be written, so the new chat starts from the last exchange, quoted");
  });

  it("fallback too when the brief turn failed or was stopped, or nothing is connected", async () => {
    const failed = world({ failSend: true });
    // The new chat's send fails as well here: the brief waits in its box.
    const r = await runLinked(deps(failed), "codex", "");
    expect(r).toMatchObject({ ok: true, brief: "fallback", sent: false });
    expect(failed.drafts.new).toContain("No brief could be written");
    const off = world({ connected: false });
    expect(await runLinked(deps(off), "codex", "")).toMatchObject({ ok: true, brief: "fallback" });
    expect(off.sent.map((s) => s.chat)).toEqual(["new"]);
  });

  it("the new engine does not connect (signed out): the brief waits in the new chat's box above the draft", async () => {
    const w = world({ connectOk: false, drafts: { old: "my draft" } });
    const r = await runLinked(deps(w), "codex", "gpt-5.5");
    expect(r).toMatchObject({ ok: true, sent: false });
    expect(w.sent.map((s) => s.chat)).toEqual(["old"]);
    expect(w.drafts.new).toBe("GOAL: ship the parser\n[history of old]\n\nmy draft");
    expect(w.toasts.some((t) => t.startsWith("ChatGPT did not take the brief. It is in the new chat's box"))).toBe(true);
  });

  it("blocked while busy: a toast, nothing sent, nothing opened", async () => {
    const w = world({ busy: true, drafts: { old: "draft" } });
    expect(await runLinked(deps(w), "codex", "")).toEqual({ ok: false, why: "busy" });
    expect(w.toasts).toEqual([BUSY_LINE]);
    expect(w.sent).toEqual([]);
    expect(w.drafts).toEqual({ old: "draft" });
  });

  it("he left the chat while the brief was written: no chat is opened, and he is told", async () => {
    const w = world({ leaveDuringBrief: true, drafts: { old: "draft" } });
    expect(await runLinked(deps(w), "codex", "")).toEqual({ ok: false, why: "left" });
    expect(w.connects).toEqual([]);
    expect(w.drafts).toEqual({ old: "draft" });
    expect(w.toasts[1]).toMatch(/^You left the chat, so it was not moved to ChatGPT/);
  });

  it("the linked chat could not be opened: the draft stays where it was", async () => {
    const w = world({ openThrows: true, drafts: { old: "draft" } });
    expect(await runLinked(deps(w), "codex", "")).toEqual({ ok: false, why: "open-failed" });
    expect(w.drafts).toEqual({ old: "draft" });
    expect(crossing()).toBe(false);
  });

  it("a New chat has nothing to move", async () => {
    expect(await runLinked(deps(world({ open: null })), "codex", "")).toEqual({ ok: false, why: "no-chat" });
  });
});
