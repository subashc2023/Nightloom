import { beforeEach, describe, expect, it, vi } from "vitest";
import { app, askAside, asideWaiting, followUpAside, restoreAsideTurns, rewindAside } from "./state.svelte";
import { asideReads, forgetAsideSession, showAsideVersion, keepAsideVersion } from "./state/asides.svelte";
import { asideCarryTokens } from "./asideCarry";
import { chatAsideReads } from "./cache";
import { asideFromStored, cleanCli, loadAsides, saveAsides, storedAsideOf } from "./asides";
import { asideWait } from "./asideWait";
import {
  asideMidTurnTip,
  clampSync,
  mainReplies,
  mainReplyCount,
  repliesLabel,
  updatesBlock,
  updatesLabel,
  updatesSince,
  withUpdates,
} from "./asideUpdates";
import * as api from "./api";
import type { SessionEvent } from "./types";

/**
 * Item 1265 (his decision, 2026-12-14): a Claude Code aside is its own thread pinned where it branched; the main
 * chat's replies since go in only when he ticks "add main chat updates" for the message, labelled and in order.
 */
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  askAside: vi.fn(),
  cancelAside: vi.fn(async () => null),
}));

const at = "2026-12-14T00:00:00Z";
const user = (text: string): SessionEvent => ({ event: "user_message", text, at });
const reply = (text: string, tools = false): SessionEvent => ({
  event: "assistant_message",
  model: "claude-opus-4-5",
  blocks: [
    { type: "thinking", text: "hmm" },
    ...(tools ? [{ type: "tool_use" as const, id: "t1", name: "Bash", input: { command: "ls" } }] : []),
    ...(text ? [{ type: "text" as const, text }] : []),
  ],
  stop_reason: "end_turn",
  usage: { input_tokens: 1000, output_tokens: 50 },
  at,
});

/** A main chat of `n` finished turns. */
function chat(n: number): SessionEvent[] {
  const out: SessionEvent[] = [];
  for (let i = 1; i <= n; i++) out.push(user(`q${i}`), reply(`a${i}`));
  return out;
}

describe("the main chat's updates block (pure)", () => {
  it("numbers finished replies, takes his words and the turn's final text, no tool noise", () => {
    const ev = [user("first"), reply("", true), { event: "tool_result", tool_use_id: "t1", name: "Bash", content: "x", at } as SessionEvent, reply("done"), user("second"), reply("ok")];
    expect(mainReplies(ev, false)).toEqual([
      { n: 1, user: "first", reply: "done" },
      { n: 2, user: "second", reply: "ok" },
    ]);
  });

  it("leaves out the running turn and a rewound one", () => {
    const ev = [...chat(2), user("running")];
    expect(mainReplyCount(ev, true)).toBe(2);
    const rewound: SessionEvent[] = [...chat(3), { event: "rewind", to: 2, at }, user("q4"), reply("a4")];
    expect(mainReplies(rewound, false)).toEqual([
      { n: 1, user: "q1", reply: "a1" },
      { n: 2, user: "q4", reply: "a4" },
    ]);
  });

  it("is labelled and in order, with his words after it", () => {
    const list = updatesSince(mainReplies(chat(15), false), 10);
    expect(list.map((r) => r.n)).toEqual([11, 12, 13, 14, 15]);
    const block = updatesBlock(list);
    expect(block.startsWith("Meanwhile in the main chat — replies 11–15:")).toBe(true);
    const i11 = block.indexOf("reply 11]");
    const i15 = block.indexOf("reply 15]");
    expect(i11).toBeGreaterThan(0);
    expect(i15).toBeGreaterThan(i11);
    expect(block).toContain("The user wrote:\nq13\n\nThe reply:\na13");
    expect(withUpdates(block, "my question").endsWith("\n\nmy question")).toBe(true);
    expect(repliesLabel(list.slice(0, 1))).toBe("reply 11");
  });

  it("has nothing when nothing is new, and clamps a mark past a rewound main chat", () => {
    expect(updatesSince(mainReplies(chat(3), false), 3)).toEqual([]);
    expect(updatesBlock([])).toBe("");
    expect(withUpdates("", "words")).toBe("words");
    expect(clampSync(7, 4)).toBe(4);
    expect(updatesSince(mainReplies(chat(4), false), 7)).toEqual([]);
  });

  it("labels the control with the count and the rough added cost", () => {
    expect(updatesLabel(5, 2000, { read: 0.5, write: 6, from: "x" })).toBe("+ main chat updates · 5 replies · ≈ $0.01");
    expect(updatesLabel(1, 2000, null)).toBe("+ main chat updates · 1 reply");
  });

  it("says when it branched mid-turn", () => {
    expect(asideMidTurnTip({ cli: { midTurn: true } })).toContain("last finished reply");
    expect(asideMidTurnTip({ cli: {} })).toBe("");
  });
});

describe("a pinned aside's send (state)", () => {
  beforeEach(() => {
    app.activeSessionId = "chat-a";
    app.asides = [];
    app.aside = null;
    app.busy = false;
    app.events = chat(3);
    app.connection = {
      provider: "claude-code",
      model: "default",
      thinking: "off",
      tools: false,
      contextLimit: null,
      price: null,
      mcp: [],
      reviewers: [],
      workspace: "/tmp",
      search: null,
      knowledge: null,
      engine: "claude-code",
      agent: null,
    };
    vi.mocked(api.askAside).mockReset();
    vi.mocked(api.askAside).mockImplementation(async () => ({
      answer: "because",
      cost_usd: 0,
      cache_read: 10,
      is_error: false,
      notices: [],
      sent_ms: 1000,
      round_read: 10,
      context_tokens: 1500,
      pin: { session: "own-1", base_session: "main-s", base_at: "uuid-3", mode: "pinned" },
    }));
  });

  it("a first question sends a pin and his words; the thread keeps its session, base and mark", async () => {
    await askAside("why?");
    const [text, , wire] = vi.mocked(api.askAside).mock.calls[0]!;
    expect(text).toBe("why?");
    expect(wire?.pin).toEqual({ main_tokens: 1000, base_tokens: 1000 });
    const a = app.asides[0]!;
    expect(a.cli).toEqual({ session: "own-1", baseSession: "main-s", baseAt: "uuid-3", baseTokens: 1000, sync: 3 });
    // Its first question forked the chat's newest reply: it refreshed the chat's cache.
    expect(a.turns[0]!.pinRead).toBe("chat");
  });

  it("a follow-up carries no main turns unless he ticked updates; ticked, they go labelled and the mark moves", async () => {
    await askAside("why?");
    const a = app.asides[0]!;
    app.events = chat(5);
    await followUpAside("and?", a);
    let [text, , wire] = vi.mocked(api.askAside).mock.calls[1]!;
    expect(text).toBe("and?");
    expect(wire?.pin?.session).toBe("own-1");
    expect(wire?.pin?.updates).toBeUndefined();
    expect(wire?.pin?.carry).toContain("why?");
    expect(a.cli?.sync).toBe(3);
    expect(a.turns[1]!.pinRead).toBe("own");

    a.addUpdates = true;
    await followUpAside("now?", a);
    [text, , wire] = vi.mocked(api.askAside).mock.calls[2]!;
    expect(text.startsWith("Meanwhile in the main chat — replies 4–5:")).toBe(true);
    expect(text.endsWith("now?")).toBe(true);
    expect(wire?.pin?.updates).toBe(2);
    expect(a.cli?.sync).toBe(5);
    expect(a.addUpdates).toBe(false);
    expect(a.turns[2]!.updates).toContain("replies 4–5");
  });

  it("a rewind lets the session go (the base stays); the next question goes as text; Undo puts it back", async () => {
    await askAside("why?");
    const a = app.asides[0]!;
    await followUpAside("and?", a);
    await followUpAside("more?", a);
    const gone = rewindAside(a, 2, false);
    expect(a.cli?.session).toBeUndefined();
    expect(a.cli?.baseSession).toBe("main-s");
    expect(restoreAsideTurns(a, 2, gone)).toBe(true);
    expect(a.cli?.session).toBe("own-1");
    rewindAside(a, 2, false);
    vi.mocked(api.askAside).mockClear();
    await followUpAside("again?", a);
    const [text, , wire] = vi.mocked(api.askAside).mock.calls[0]!;
    expect(wire?.pin?.session).toBeUndefined();
    expect(wire?.pin?.base_session).toBe("main-s");
    expect(text).toContain("why?");
    expect(text).toContain("again?");
  });

  // ~~"a version switch and a removed exchange let the session go too"~~ — item 1290 (2026-12-15): a version switch
  // pins the thread to the session that version held (kept with it); a removed exchange still lets the session go.
  it("a version switch re-pins that version's own session; a removed exchange lets the session go", async () => {
    await askAside("why?");
    const a = app.asides[0]!;
    await followUpAside("and?", a);
    const first = a.cli?.session;
    expect(first).toBe("own-1");
    const gone = rewindAside(a, 1, false);
    expect(a.cli?.session).toBeUndefined();
    await followUpAside("instead?", a);
    a.cli!.session = "own-2";
    keepAsideVersion(a, 1, gone);
    expect(a.cli?.session).toBe("own-2");
    expect(showAsideVersion(a, 1, 1)).toBe(true);
    expect(a.cli?.session).toBe(first);
    expect(showAsideVersion(a, 1, 2)).toBe(true);
    expect(a.cli?.session).toBe("own-2");
    expect(forgetAsideSession(a)).toBe("own-2");
    expect(a.cli?.session).toBeUndefined();
  });

  // Item 1295 (2:19 PM, 2026-12-15): his limit card's Continue was refused before it ran ("Not sent — …"); asking it
  // again rewound the refused exchange, which let the thread's session go, so the next send re-forked from the branch.
  it("rewinding or removing an exchange refused before it ran keeps the thread's session", async () => {
    await askAside("why?");
    const a = app.asides[0]!;
    await followUpAside("and?", a);
    expect(a.cli?.session).toBe("own-1");
    vi.mocked(api.askAside).mockRejectedValueOnce("Not sent — this aside's chat is in a project Nightloom has not opened");
    await followUpAside("continue", a);
    const refused = a.turns[a.turns.length - 1]!;
    expect(refused.error).toContain("Not sent");
    rewindAside(a, a.turns.length - 1, false);
    expect(a.cli?.session).toBe("own-1");
    vi.mocked(api.askAside).mockClear();
    await followUpAside("continue", a);
    const [, , wire] = vi.mocked(api.askAside).mock.calls[0]!;
    expect(wire?.pin?.session).toBe("own-1");
    // An exchange that did reach the session still lets it go.
    rewindAside(a, a.turns.length - 1, false);
    expect(a.cli?.session).toBeUndefined();
  });

  // Item 1296 (4:26 PM, 2026-12-15): a reply refused because Claude Code was signed out is marked, and its Retry
  // (ask again in place) keeps the thread's own session.
  it("a signed-out exchange is marked, and asking it again keeps the thread's session", async () => {
    await askAside("why?");
    const a = app.asides[0]!;
    const why = "Failed to authenticate: this login reached its time limit and cannot be renewed. Run `claude auth login`";
    vi.mocked(api.askAside).mockResolvedValueOnce({
      answer: why,
      cost_usd: 0,
      cache_read: 0,
      is_error: true,
      notices: [why],
      input_tokens: 0,
      output_tokens: 0,
      signed_out: true,
      pin: { session: "own-1", base_session: "main-s", base_at: "uuid-3", mode: "pinned" },
    } as never);
    await followUpAside("and?", a);
    const refused = a.turns[a.turns.length - 1]!;
    expect(refused.signedOut).toBe(true);
    rewindAside(a, a.turns.length - 1, false);
    expect(a.cli?.session).toBe("own-1");
    vi.mocked(api.askAside).mockClear();
    await followUpAside("and?", a);
    const [, , wire] = vi.mocked(api.askAside).mock.calls[0]!;
    expect(wire?.pin?.session).toBe("own-1");
    // Kept with the exchange across a relaunch.
    expect(asideFromStored(storedAsideOf({ ...a, turns: [refused] }))?.turns[0]?.signedOut).toBe(true);
  });

  it("a pinned aside never waits, nor holds another up", async () => {
    let release: (v: unknown) => void = () => {};
    vi.mocked(api.askAside).mockImplementation(() => new Promise((r) => (release = r as (v: unknown) => void)) as never);
    void askAside("one?");
    void askAside("two?", { text: "p", role: "assistant", ordinal: 1 });
    expect(app.asides.length).toBe(2);
    expect(asideWaiting(app.asides[1]!)).toBe(false);
    expect(asideWaiting(app.asides[0]!)).toBe(false);
    release({ answer: "x", cost_usd: 0, cache_read: 0, is_error: false, notices: [] });
  });

  it("an older thread with no session goes as text once and is pinned from the chat as it stands", async () => {
    vi.mocked(api.askAside).mockImplementationOnce(async () => ({ answer: "old", cost_usd: 0, cache_read: 0, is_error: false, notices: [] }));
    await askAside("why?");
    const a = app.asides[0]!;
    Reflect.deleteProperty(a, "cli");
    app.events = chat(4);
    await followUpAside("and?", a);
    const [text, , wire] = vi.mocked(api.askAside).mock.calls[1]!;
    expect(text).toContain("why?");
    expect(wire?.pin?.session).toBeUndefined();
    expect(a.cli?.session).toBe("own-1");
    expect(a.cli?.sync).toBe(4);
  });

  it("a ChatGPT aside sends no pin", async () => {
    app.connection = { ...app.connection!, engine: "codex" };
    await askAside("why?");
    const [, , wire] = vi.mocked(api.askAside).mock.calls[0]!;
    expect(wire?.pin).toBeUndefined();
  });
});

describe("the cache and the store (pure)", () => {
  it("the chat's cache counts a pinned thread's first read only", () => {
    const reads = chatAsideReads(
      [
        {
          turns: [
            { readAt: 1, roundRead: 10, pinRead: "chat" },
            { readAt: 2, roundRead: 20, pinRead: "own" },
            { readAt: 3, roundRead: 30 },
          ],
        },
      ],
      null,
    );
    expect(reads.map((r) => r.at)).toEqual([1, 3]);
    expect(asideReads(null)).toEqual([]);
  });

  it("a pinned thread with a session re-sends none of its own", () => {
    const t = { quote: null, turns: [{ question: "q", partial: "a long answer ".repeat(50) }] };
    expect(asideCarryTokens(t)).toBeGreaterThan(0);
    expect(asideCarryTokens({ ...t, cli: { session: "s" } })).toBe(0);
  });

  it("the store keeps a thread's cli and its turns' pin fields", () => {
    const store = new Map<string, string>();
    const a = {
      id: 1,
      uid: "u1",
      quote: null,
      draft: false,
      anchor: null,
      turns: [{ seq: 1, question: "q", partial: "a", answer: "a", error: null, cancelled: false, cacheRead: 0, pinRead: "chat" as const, updates: "Meanwhile…" }],
      cli: { session: "s1", baseSession: "b", baseAt: "u", baseTokens: 10, sync: 2, midTurn: true },
      addUpdates: true,
    };
    saveAsides(new Map([["chat", [a]]]), { setItem: (k, v) => store.set(k, v) });
    const back = loadAsides({ getItem: (k) => store.get(k) ?? null }).get("chat")![0]!;
    expect(back.cli).toEqual(a.cli);
    expect(back.turns[0]!.pinRead).toBe("chat");
    expect(back.turns[0]!.updates).toBe("Meanwhile…");
    expect(back.addUpdates).toBeUndefined();
    expect(cleanCli({ session: 5, sync: -1 })).toBeNull();
  });

  it("a held exchange is never called stalled", () => {
    expect(asideWait({ phase: "held", startedAt: 0 }, 10_000_000).kind).toBe("held");
  });
});
