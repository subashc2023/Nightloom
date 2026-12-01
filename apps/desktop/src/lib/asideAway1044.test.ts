// Item 1044, phase 2 (2026-12-01): asides asked on the away server, folded
// into the window's threads by exchange id. Pure; no .svelte source is read.
import { describe, expect, it } from "vitest";
import { loadAsides, loadStoredAside, serializeAsides, ASIDES_KEY } from "./asides";
import { chatAsidesDoc, parseDoc } from "./asideServer";
import { recordPast, type PastMap } from "./asideHistory";
import { AWAY_SEEN_KEY, awayIdsIn, foldAway, loadAwaySeen, parseAwayDoc, saveAwaySeen } from "./asideAway";
import type { Aside } from "./state.svelte";

const turn = (id: string, q: string, a: string, extra: Record<string, unknown> = {}) => ({
  id,
  question: q,
  answer: a,
  error: null,
  cancelled: false,
  at: "2026-12-01T12:00:00.000Z",
  ms: 1200,
  model: "claude-opus-5-5",
  usage: { input_tokens: 900, output_tokens: 40, cache_read_tokens: 800 },
  added: 0.02,
  context: 940,
  ...extra,
});

/** The Mac's open threads: a composer thread (uid `macthread0001`) and one about a passage. */
function macThreads(): Aside[] {
  const a = loadStoredAside({ quote: null, uid: "macthread0001", turns: [{ question: "m1", answer: "ma1", error: null, cancelled: false }] })!;
  const b = loadStoredAside({
    quote: { text: "the passage", role: "assistant", ordinal: 2 },
    uid: "macthread0002",
    turns: [{ question: "about it", answer: "yes", error: null, cancelled: false }],
  })!;
  return [a, b];
}

const awayDoc = (threads: unknown[]) => parseAwayDoc({ v: 1, chat: "chat-a", threads })!;
const questions = (a: Aside) => a.turns.map((t) => t.question);

describe("asides asked on the away server come into the window's threads", () => {
  it("adds each exchange once: a second fold adds nothing", () => {
    const open = macThreads();
    const seen = new Set<string>();
    const doc = awayDoc([
      { key: "serverthread0001", continues: "macthread0001", turns: [turn("turn00000001", "s1", "sa1")] },
      { key: "serverthread0002", turns: [turn("turn00000002", "own", "oa")] },
    ]);
    expect(foldAway(open, [], seen, doc)).toEqual({ added: 2, opened: 1 });
    // The follow-up went to the thread it continued; the other opened its own, minimized with its dot.
    expect(questions(open[0]!)).toEqual(["m1", "s1"]);
    expect(open[0]!.away).toBe("serverthread0001");
    expect(open[0]!.turns[1]).toMatchObject({ answer: "sa1", awayId: "turn00000001", model: "claude-opus-5-5", added: 0.02, context: 940, tookMs: 1200 });
    expect(open).toHaveLength(3);
    expect(open[2]).toMatchObject({ away: "serverthread0002", minimized: true, newReply: true, draft: false });
    expect(questions(open[1]!)).toEqual(["about it"]);
    expect([...seen].sort()).toEqual(["turn00000001", "turn00000002"]);
    const before = JSON.stringify(open.map(questions));
    expect(foldAway(open, [], seen, doc)).toEqual({ added: 0, opened: 0 });
    // A fresh `seen` (another window's store): the threads' own ids still stop a repeat.
    expect(foldAway(open, [], new Set(), doc)).toEqual({ added: 0, opened: 0 });
    expect(JSON.stringify(open.map(questions))).toBe(before);
  });

  it("takes only what is new when the server's thread grows, and finds its thread by key", () => {
    const open = macThreads();
    const seen = new Set<string>();
    foldAway(open, [], seen, awayDoc([{ key: "serverthread0001", continues: "macthread0001", turns: [turn("turn00000001", "s1", "sa1")] }]));
    // He asked on the Mac meanwhile; the phone followed up on the server again.
    open[0]!.turns.push(loadStoredAside({ quote: null, turns: [{ question: "m2", answer: "ma2", error: null, cancelled: false }] })!.turns[0]!);
    const grown = awayDoc([
      { key: "serverthread0001", continues: "gone-from-the-mac", turns: [turn("turn00000001", "s1", "sa1"), turn("turn00000003", "s2", "sa2")] },
    ]);
    expect(foldAway(open, [], seen, grown)).toEqual({ added: 1, opened: 0 });
    expect(questions(open[0]!)).toEqual(["m1", "s1", "m2", "s2"]);
  });

  it("keeps an exchange still answering here the thread's last", () => {
    const open = macThreads();
    open[0]!.turns.push({ seq: 9, question: "live", partial: "so far", answer: null, error: null, cancelled: false, cacheRead: 0 });
    foldAway(open, [], new Set(), awayDoc([{ key: "serverthread0001", continues: "macthread0001", turns: [turn("turn00000001", "s1", "sa1")] }]));
    expect(questions(open[0]!)).toEqual(["m1", "s1", "live"]);
    expect(open[0]!.turns[2]!.answer).toBeNull();
  });

  it("never brings back a thread he closed or deleted", () => {
    const open = macThreads();
    const seen = new Set<string>();
    const doc = awayDoc([{ key: "serverthread0002", turns: [turn("turn00000002", "own", "oa")] }]);
    foldAway(open, [], seen, doc);
    // Closed: it is a past thread now, its ids with it.
    const past: PastMap = {};
    const [closed] = open.splice(2, 1);
    recordPast(past, "chat-a", closed!, 1000);
    expect(awayIdsIn(open, past["chat-a"]!)).toEqual(new Set(["turn00000002"]));
    expect(foldAway(open, past["chat-a"]!, new Set(), doc)).toEqual({ added: 0, opened: 0 });
    // Deleted from the past list too: only the taken ids remember it.
    expect(foldAway(open, [], seen, doc)).toEqual({ added: 0, opened: 0 });
    expect(open).toHaveLength(2);
  });

  it("survives the window's store and the disk doc", () => {
    const open = macThreads();
    const seen = new Set<string>();
    foldAway(open, [], seen, awayDoc([{ key: "serverthread0001", continues: "macthread0001", turns: [turn("turn00000001", "s1", "sa1")] }]));
    // localStorage round trip keeps the key and the id.
    const raw = serializeAsides(new Map([["chat-a", open]]));
    const back = loadAsides({ getItem: (k) => (k === ASIDES_KEY ? raw : null) }).get("chat-a")!;
    expect(back[0]!.away).toBe("serverthread0001");
    expect(back[0]!.turns.map((t) => t.awayId)).toEqual([undefined, "turn00000001"]);
    expect(foldAway(back, [], new Set(), awayDoc([{ key: "serverthread0001", turns: [turn("turn00000001", "s1", "sa1")] }])).added).toBe(0);
    // The disk doc names the ids taken (the away server reads them); none taken, the doc is as before 1044b.
    const doc = chatAsidesDoc(open, [], [...seen]);
    expect(doc.awaySeen).toEqual(["turn00000001"]);
    expect(parseDoc(JSON.parse(JSON.stringify(doc)))!.awaySeen).toEqual(["turn00000001"]);
    expect("awaySeen" in chatAsidesDoc(macThreads(), [])).toBe(false);
    // The taken ids' own store.
    const store = new Map<string, string>();
    saveAwaySeen(new Map([["chat-a", seen], ["chat-b", new Set<string>()]]), { setItem: (k, v) => void store.set(k, v) });
    expect(JSON.parse(store.get(AWAY_SEEN_KEY)!)).toEqual({ "chat-a": ["turn00000001"] });
    expect(loadAwaySeen({ getItem: (k) => store.get(k) ?? null }).get("chat-a")).toEqual(seen);
    expect(loadAwaySeen({ getItem: () => "not json" }).size).toBe(0);
  });

  it("reads only a well-formed doc", () => {
    expect(parseAwayDoc(null)).toBeNull();
    expect(parseAwayDoc({ threads: "no" })).toBeNull();
    const doc = parseAwayDoc({ threads: [{ key: "bad key!", turns: [turn("turn00000001", "q", "a")] }, { key: "serverthread0001", turns: [{ id: "x" }, turn("turn00000002", "q", "a")] }, 7] })!;
    expect(doc.threads.map((t) => [t.key, t.turns.length])).toEqual([["serverthread0001", 1]]);
  });
});
