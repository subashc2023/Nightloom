// Items 1044 + 1057 (2026-12-01): the threads beside the chat on disk, the
// one-time migration from localStorage, the cold-cache label and the
// stale-context words. Pure; no .svelte source is read.
import { describe, expect, it } from "vitest";
import { ASIDES_KEY, loadAsides, serializeAsides } from "./asides";
import { PAST_KEY, loadPast, type PastMap } from "./asideHistory";
import {
  canonical,
  chatAsidesDoc,
  loadMigrated,
  MIGRATED_KEY,
  migrateAsides,
  parseDoc,
  sameDoc,
  saveMigrated,
  threadsOf,
  type AsideIo,
  type ChatAsidesDoc,
} from "./asideServer";
import { asideFigures, rebuiltCache } from "./asideFigures";
import { staleGaugeTip, staleWhat } from "./promptStale";
import type { Aside } from "./state.svelte";

const turn = (q: string, a: string, extra: Record<string, unknown> = {}) => ({
  question: q,
  answer: a,
  error: null,
  cancelled: false,
  ...extra,
});

/** What a window's localStorage holds: three chats' open threads (one a
 *  draft with unsent text, one named with a passage and tokens), and two
 *  chats' closed threads — one chat has only closed ones. */
function storage(): Map<string, string> {
  const open = {
    "chat-a": [
      {
        quote: { text: "the passage", role: "assistant", ordinal: 3 },
        name: "Why this",
        turns: [
          turn("q1", "a1", { model: "claude-opus-5-5", usage: { input_tokens: 116521, output_tokens: 900, cache_read_tokens: 13131 }, context: 117421, readAt: 1, roundRead: 13131, firstRead: 13131, firstWrite: 103390 }),
          turn("q2", "a2"),
        ],
        uid: "u-a",
      },
      { quote: null, turns: [], draft: true, unsent: "half a question", uid: "u-draft" },
    ],
    "chat-b": [{ quote: null, turns: [turn("only", "one")], minimized: true, newReply: true }],
  };
  const past: PastMap = {
    "chat-b": [{ key: "k1", closedAt: 1000, thread: { quote: null, turns: [turn("old", "closed")] } as never }],
    "chat-c": [
      { key: "k2", closedAt: 2000, thread: { quote: null, name: "Kept", turns: [turn("p1", "x"), turn("p2", "y")] } as never },
    ],
  };
  return new Map([
    [ASIDES_KEY, JSON.stringify(open)],
    [PAST_KEY, JSON.stringify(past)],
  ]);
}

const getter = (m: Map<string, string>) => ({ getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) });

/** The service as the suite plays it: keeps what it is sent as JSON and
 *  hands it back with every object's keys sorted, as serde's map does. */
function disk(): AsideIo & { files: Map<string, string> } {
  const files = new Map<string, string>();
  return {
    files,
    async write(chat, doc) {
      files.set(chat, canonical(doc));
    },
    async read(chat) {
      const raw = files.get(chat);
      return raw === undefined ? null : JSON.parse(raw);
    },
  };
}

describe("item 1044: localStorage → disk migration", () => {
  it("keeps every aside: count and content equal, localStorage untouched", async () => {
    const mem = storage();
    const before = new Map(mem);
    const open = loadAsides(getter(mem));
    const past = loadPast(getter(mem));
    const io = disk();
    const report = await migrateAsides(open, past, io);
    expect(report.failed).toEqual([]);
    expect(report.migrated.sort()).toEqual(["chat-a", "chat-b", "chat-c"]);
    // localStorage is never cleared by the migration.
    expect(mem).toEqual(before);

    let threadsLocal = 0;
    let turnsLocal = 0;
    let threadsDisk = 0;
    let turnsDisk = 0;
    for (const chat of ["chat-a", "chat-b", "chat-c"]) {
      const doc = parseDoc(await io.read(chat)) as ChatAsidesDoc;
      expect(doc).not.toBeNull();
      // Content: the disk copy is the stored form localStorage holds.
      const local = JSON.parse(serializeAsides(new Map([[chat, open.get(chat) ?? []]])))[chat] ?? [];
      expect(canonical(doc.open)).toBe(canonical(local));
      expect(canonical(doc.past)).toBe(canonical(past[chat] ?? []));
      // And it reads back into the same threads.
      const back = threadsOf(doc);
      expect(back.open.map((a) => a.turns.map((t) => [t.question, t.answer]))).toEqual(
        (open.get(chat) ?? []).map((a) => a.turns.map((t) => [t.question, t.answer])),
      );
      expect(back.open.map((a) => a.unsent ?? null)).toEqual((open.get(chat) ?? []).map((a) => a.unsent ?? null));
      threadsLocal += (open.get(chat)?.length ?? 0) + (past[chat]?.length ?? 0);
      turnsLocal += (open.get(chat) ?? []).reduce((n, a) => n + a.turns.length, 0) + (past[chat] ?? []).reduce((n, p) => n + p.thread.turns.length, 0);
      threadsDisk += back.open.length + back.past.length;
      turnsDisk += back.open.reduce((n, a) => n + a.turns.length, 0) + back.past.reduce((n, p) => n + p.thread.turns.length, 0);
    }
    expect(threadsLocal).toBe(5);
    expect(threadsDisk).toBe(threadsLocal);
    expect(turnsLocal).toBe(6);
    expect(turnsDisk).toBe(turnsLocal);
    // The first round's read and write survive the trip (item 1057).
    const a = threadsOf(parseDoc(await io.read("chat-a"))!).open[0]!;
    expect([a.turns[0]!.firstRead, a.turns[0]!.firstWrite]).toEqual([13131, 103390]);
  });

  it("marks a chat migrated only when the disk copy reads back equal", async () => {
    const mem = storage();
    const open = loadAsides(getter(mem));
    const past = loadPast(getter(mem));
    const io = disk();
    const lossy: AsideIo = {
      write: io.write,
      async read(chat) {
        const d = (await io.read(chat)) as ChatAsidesDoc;
        return chat === "chat-a" ? { ...d, open: d.open.slice(1) } : d;
      },
    };
    const report = await migrateAsides(open, past, lossy);
    expect(report.failed).toEqual(["chat-a"]);
    expect(report.migrated.sort()).toEqual(["chat-b", "chat-c"]);
    const broken: AsideIo = { read: io.read, write: async () => Promise.reject(new Error("disk full")) };
    expect((await migrateAsides(open, past, broken)).failed.sort()).toEqual(["chat-a", "chat-b", "chat-c"]);
  });

  it("skips chats already migrated and private chats", async () => {
    const mem = storage();
    const io = disk();
    const report = await migrateAsides(loadAsides(getter(mem)), loadPast(getter(mem)), io, new Set(["chat-a"]), (c) => c === "chat-b");
    expect(report.migrated).toEqual(["chat-c"]);
    expect([...io.files.keys()]).toEqual(["chat-c"]);
  });

  it("keeps the migrated set in its own key", () => {
    const mem = new Map<string, string>();
    saveMigrated(new Set(["x", "y"]), getter(mem));
    expect(mem.has(MIGRATED_KEY)).toBe(true);
    expect([...loadMigrated(getter(mem))]).toEqual(["x", "y"]);
    expect(loadMigrated(getter(new Map([[MIGRATED_KEY, "{broken"]])))).toEqual(new Set());
  });

  it("calls docs equal whatever order their keys come back in", () => {
    const doc = chatAsidesDoc([], []);
    expect(sameDoc({ past: [], open: [], v: 1 }, doc)).toBe(true);
    expect(sameDoc({ past: [], open: [{}], v: 1 }, doc)).toBe(false);
    expect(parseDoc({ open: [] })).toBeNull();
  });
});

describe("item 1057: a cold chat's aside says it rebuilt the cache", () => {
  const thread = (t: Record<string, unknown>): Aside =>
    ({ id: 1, quote: null, draft: false, anchor: null, turns: [{ seq: 1, question: "q", partial: "a", answer: "a", error: null, cancelled: false, cacheRead: 0, ...t }] }) as unknown as Aside;

  it("by the first round's read and write", () => {
    // 2d3881f4, Nov 30: read 13,131, wrote 103,390.
    const cold = asideFigures(thread({ usage: { input_tokens: 116521, output_tokens: 900, cache_read_tokens: 13131 }, firstRead: 13131, firstWrite: 103390 }));
    expect(cold.rebuilt).toBe(true);
    // Its follow-up read 99.7%.
    const warm = asideFigures(thread({ usage: { input_tokens: 116459, output_tokens: 500, cache_read_tokens: 116163 }, firstRead: 116163, firstWrite: 296 }));
    expect(warm.rebuilt).toBe(false);
    expect(Math.round((warm.cacheHit ?? 0) * 100)).toBe(100);
  });

  it("by the summed share on a turn kept before 1057, and never with no usage", () => {
    expect(rebuiltCache({}, 0.11)).toBe(true);
    expect(rebuiltCache({}, 0.97)).toBe(false);
    expect(rebuiltCache({}, null)).toBe(false);
    // A first round that wrote nothing found nothing to rebuild.
    expect(rebuiltCache({ firstRead: 0, firstWrite: 0 }, 0)).toBe(false);
    expect(asideFigures(thread({})).rebuilt).toBe(false);
  });
});

describe("item 1057: the context figure from before a prompt change", () => {
  it("says 'as of the last reply' and what changed, in two lines", () => {
    expect(staleGaugeTip("Context 122k of 1M (12%)", [])).toBe("Context 122k of 1M (12%)");
    const tip = staleGaugeTip("Context 122k of 1M (12%)", ["append", "mcp_servers"]);
    expect(tip.split("\n")).toEqual([
      "Context 122k of 1M (12%) · as of the last reply",
      "system prompt, connectors changed since: the next send drops earlier thinking",
    ]);
    expect(staleWhat(["system", "append"])).toBe("system prompt");
  });
});
