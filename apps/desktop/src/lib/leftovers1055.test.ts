import { beforeEach, describe, expect, it, vi } from "vitest";

/*
 * Item 1055 — 1054's leftovers: (1) a scheduled message that falls due while its aside answers and its box is not
 * drawn (minimized, folded) is sent when the answer ends, not left in the queue; (2) Needs you lists an aside's open
 * question, answered into the aside.
 */
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

const { app } = await import("./state.svelte");
const { drafts, enqueueMessage, readDraft } = await import("./drafts.svelte");
const { asideDraftKey } = await import("./asides");
const { drainWithoutBox } = await import("./scheduleRuntime");
const { registerAsideSendNow } = await import("./state/queue.svelte");
const { needRows } = await import("./needsYou");

type T = { seq: number; question: string; partial: string; answer: string | null; error: string | null; cancelled: boolean; cacheRead: number };
const turn = (seq: number, answer: string | null, question = "q"): T => ({ seq, question, partial: answer ?? "", answer, error: null, cancelled: false, cacheRead: 0 });

describe("1055: a held aside message goes when the answer ends, box drawn or not", () => {
  beforeEach(() => {
    for (const k of Object.keys(drafts)) delete drafts[k];
    app.connection = { engine: "claude-code" } as never;
    app.activeSessionId = "chat-a";
  });

  function ticker() {
    const fns: (() => void)[] = [];
    return {
      every: (fn: () => void) => {
        fns.push(fn);
        return () => fns.splice(fns.indexOf(fn), 1);
      },
      run: () => [...fns].forEach((f) => f()),
      get live() {
        return fns.length;
      },
    };
  }

  it("no box drawn: waits while it answers, then sends the oldest held message as the next question", async () => {
    const a = { id: 1, uid: "u-1055a", quote: null, draft: false, anchor: null, turns: [turn(1, null)] };
    app.asides = [a as never];
    const key = asideDraftKey(a);
    enqueueMessage(key, "the scheduled words", []);
    const t = ticker();
    drainWithoutBox(app.asides[0]!, key, { every: t.every });
    t.run();
    expect(readDraft(key).queue).toHaveLength(1); // still answering
    app.asides[0]!.turns[0]!.answer = "done";
    t.run();
    expect(readDraft(key).queue).toHaveLength(0);
    expect(app.asides[0]!.turns.at(-1)?.question).toBe("the scheduled words");
  });

  it("a drawn box drains its own queue: the box-less drain leaves it alone", () => {
    const a = { id: 2, uid: "u-1055b", quote: null, draft: false, anchor: null, turns: [turn(2, "done")] };
    app.asides = [a as never];
    const key = asideDraftKey(a);
    enqueueMessage(key, "held", []);
    const off = registerAsideSendNow(key, async () => {});
    const t = ticker();
    drainWithoutBox(app.asides[0]!, key, { every: t.every });
    t.run();
    expect(readDraft(key).queue).toHaveLength(1);
    off();
  });

  it("stops when the queue is empty or the aside is gone", () => {
    const a = { id: 3, uid: "u-1055c", quote: null, draft: false, anchor: null, turns: [turn(3, null)] };
    app.asides = [a as never];
    const key = asideDraftKey(a);
    enqueueMessage(key, "held", []);
    const t = ticker();
    drainWithoutBox(app.asides[0]!, key, { every: t.every });
    expect(t.live).toBe(1);
    app.asides = [];
    t.run();
    expect(t.live).toBe(0);
  });
});

describe("1055: Needs you lists an aside's open question", () => {
  const ask = { question: "Which file first?", options: ["a.ts", "b.ts"] } as never;
  it("its own row, after the chat's, answered into the aside", () => {
    const rows = needRows({
      runs: [],
      ended: [],
      here: null,
      blockers: [],
      shipped: [],
      running: () => false,
      asides: [{ chat: "chat-a", name: "PoC 6", project: null, projectName: null, uid: "u-9", label: "why the cache", ask }],
    });
    const r = rows.find((x) => x.id === "ask:aside:u-9")!;
    expect(r).toBeTruthy();
    expect(r.state).toBe("waiting");
    expect(r.tag).toBe("aside question");
    expect(r.title).toBe("why the cache · aside of PoC 6");
    expect(r.detail).toBe("Which file first?");
    expect(r.reply).toBe("answer-ask");
    expect(r.aside).toBe("u-9");
    expect(r.chat).toBe("chat-a");
  });

  it("asideAsksNow: an answered aside ending on <ask> is listed; a running one, a draft, a dismissed one are not", async () => {
    const { asideAsksNow } = await import("./needsBoard.svelte");
    const { dismissAsk } = await import("./askDismiss.svelte");
    const { asideAskKey } = await import("./askDismiss");
    const asking = "Here.\n\n<ask>\nWhich file first?\n- a.ts\n- b.ts\n</ask>";
    const done = { id: 5, uid: "u-done", quote: null, draft: false, anchor: null, turns: [turn(5, asking, "plan it")] };
    const running = { id: 6, uid: "u-run", quote: null, draft: false, anchor: null, turns: [turn(6, null)] };
    const draft = { id: 7, uid: "u-draft", quote: null, draft: true, anchor: null, turns: [] };
    app.activeSessionId = "chat-a";
    app.asides = [done, running, draft] as never;
    const listed = asideAsksNow();
    expect(listed.map((x) => x.uid)).toEqual(["u-done"]);
    expect(listed[0]!.ask.question).toBe("Which file first?");
    dismissAsk(asideAskKey("chat-a", done), listed[0]!.ask, 0);
    expect(asideAsksNow()).toEqual([]);
  });
});
