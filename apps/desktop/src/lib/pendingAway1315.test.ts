import { beforeEach, describe, expect, it, vi } from "vitest";

// Item 1315: the change strip on Away (Mac closed). The window's stores go up
// whole; what happened on Away (his ×, a phone send's note, a copy of a Mac
// chat) comes back as events the window folds in once — no double note, no
// lost one. And the Rust port on Away words the rows and the note as the
// window does (`pendingParity.json`, read by `sync/pending/tests.rs` too).

const invoke = vi.fn(async (..._a: unknown[]): Promise<unknown> => undefined);
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tauri-apps/api/core")>()),
  invoke: (...a: unknown[]) => invoke(...a),
}));

import fx from "./pendingParity.json";
import { noteText, questionHead, type PendingAsideNote } from "./asideNotes";
import { pendingFor, sourceWords, type SharedNote, type SharePrefs } from "./sharedChanges";
import { applyAwayEvents, type AwayEvent } from "./pendingAway";

const { addAsideNote, applyAwayPending, initAwayPending, pendingForChat, shared, pendingNotes } = await import("./asideNotes.svelte");

const md = (path: string) => ({ path, added: 1, removed: 0, how: "edited" as const });
const note = (id: string, source: string, at: number, told: string[] = []): SharedNote => ({
  id,
  project: "p",
  source,
  sourceName: source,
  aside: false,
  changes: [md(`${id}.md`), md(`${id}-2.md`)],
  at,
  told,
  dropped: {},
});
const NOW = 1_000_000;
const ev = (id: string, e: Omit<AwayEvent, "id" | "at">, at = NOW - 10): AwayEvent => ({ id, at, ...e });

describe("the Rust port on Away words the strip as the window does (item 1315)", () => {
  it("matches the fixture's rows and note, case by case", () => {
    const store = fx.store as unknown as { shared: SharedNote[]; prefs: SharePrefs; own: Record<string, PendingAsideNote[]> };
    const expected = (fx as unknown as { expected: { chat: string; project: string | null; rows: unknown[]; text: string }[] }).expected;
    expect(expected.map((e) => e.chat)).toEqual(fx.cases.map((c) => c.chat));
    for (const want of expected) {
      const own = store.own[want.chat] ?? [];
      const others = pendingFor(store.shared, store.prefs, want.chat, want.project, fx.now);
      const rows = [
        ...own.flatMap((n) => n.changes.map((c) => ({ kind: "own", recipient: want.chat, id: n.id, from: `aside "${questionHead(n.question)}"`, path: c.path }))),
        ...others.flatMap((o) => o.changes.map((c) => ({ kind: "shared", recipient: want.chat, id: o.note.id, from: sourceWords(o.note), path: c.path }))),
      ];
      expect(rows).toEqual(want.rows);
      expect(noteText(own, others.map((o) => ({ from: sourceWords(o.note), changes: o.changes })))).toBe(want.text);
    }
  });
});

describe("events from Away fold in once (item 1315)", () => {
  const base = () => ({
    notes: [note("n0", "other", NOW - 900, ["mac"]), note("n1", "other", NOW - 800)],
    prefs: { off: [], since: {} } as SharePrefs,
    own: { mac: [{ id: "t:0", question: "q", changes: [md("own.md"), md("own2.md")], at: NOW - 700 }] } as Record<string, PendingAsideNote[]>,
  });

  it("a phone send's tell: the chat never hears those again, its own asides' notes go", () => {
    const got = applyAwayEvents(base(), [ev("e1", { kind: "told", chat: "mac", shared: ["n1"], own: ["t:0"] })], {}, NOW);
    expect(got.changed).toBe(true);
    expect(pendingFor(got.notes, got.prefs, "mac", "p", NOW)).toEqual([]);
    expect(got.own.mac).toBeUndefined();
    expect(pendingFor(got.notes, got.prefs, "else", "p", NOW).map((p) => p.note.id)).toEqual(["n0", "n1"]);
  });

  it("his × on the phone drops one file, shared or his asides'", () => {
    const got = applyAwayEvents(
      base(),
      [
        ev("d1", { kind: "drop", recipient: "mac", change: "shared", note: "n1", path: "n1.md" }),
        ev("d2", { kind: "drop", recipient: "mac", change: "own", note: "t:0", path: "own.md" }),
      ],
      {},
      NOW,
    );
    expect(pendingFor(got.notes, got.prefs, "mac", "p", NOW)[0]!.changes.map((c) => c.path)).toEqual(["n1-2.md"]);
    expect(got.own.mac![0]!.changes.map((c) => c.path)).toEqual(["own2.md"]);
  });

  it("a copy made on Away hears exactly what its parent had not", () => {
    const got = applyAwayEvents(
      { ...base(), prefs: { off: [], since: { mac: NOW - 850 } } },
      [
        ev("c1", {
          kind: "copy",
          from: "mac",
          to: "away1",
          heard: ["n0"],
          heard_own: [],
          dropped: { n1: ["n1-2.md"], "own:t:0": ["own.md"] },
          off: false,
          since: NOW - 850,
        }),
      ],
      {},
      NOW,
    );
    const heard = pendingFor(got.notes, got.prefs, "away1", "p", NOW);
    expect(heard.map((p) => [p.note.id, p.changes.map((c) => c.path)])).toEqual([["n1", ["n1.md"]]]);
    expect(got.prefs.since.away1).toBe(NOW - 850);
  });

  it("an event already applied is not applied again; old ids are let go", () => {
    const told = ev("e1", { kind: "told", chat: "mac", shared: ["n1"], own: [] });
    const once = applyAwayEvents(base(), [told], { stale: NOW - 8 * 24 * 3600 * 1000 }, NOW);
    expect(Object.keys(once.applied)).toEqual(["e1"]);
    const twice = applyAwayEvents({ ...once }, [told], once.applied, NOW);
    expect(twice.changed).toBe(false);
  });
});

describe("the window's side (item 1315)", () => {
  beforeEach(() => {
    invoke.mockClear();
    shared.notes = [];
    shared.prefs = { off: [], since: {} };
    for (const k of Object.keys(pendingNotes)) delete pendingNotes[k];
    localStorage.clear();
  });

  it("a tell on Away takes the notes off the Mac's next message", () => {
    const now = Date.now();
    shared.notes = [note("n1", "other", now - 1000)];
    addAsideNote("mac", "t:0", "why", [md("own.md")], now - 500);
    expect(pendingForChat("mac", "p").others).toHaveLength(1);
    expect(applyAwayPending([ev("e1", { kind: "told", chat: "mac", shared: ["n1"], own: ["t:0"] }, now - 100)], now)).toBe(true);
    expect(pendingForChat("mac", "p")).toEqual({ own: [], others: [] });
    expect(applyAwayPending([ev("e1", { kind: "told", chat: "mac", shared: ["n1"], own: ["t:0"] }, now - 100)], now)).toBe(false);
  });

  it("each save sends the stores up", async () => {
    vi.useFakeTimers();
    try {
      addAsideNote("mac", "t:0", "why", [md("own.md")]);
      vi.advanceTimersByTime(1100);
      const call = invoke.mock.calls.find((c) => c[0] === "away_pending_store");
      expect(call).toBeTruthy();
      const body = (call![1] as { store: { own: Record<string, unknown>; shared: unknown[] } }).store;
      expect(Object.keys(body.own)).toEqual(["mac"]);
      expect(Array.isArray(body.shared)).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("the 1315 review's findings (item 1315f)", () => {
  beforeEach(() => {
    invoke.mockClear();
    shared.notes = [];
    shared.prefs = { off: [], since: {} };
    for (const k of Object.keys(pendingNotes)) delete pendingNotes[k];
    localStorage.clear();
  });

  it("finding 2: a copy never hears its parent's own changes as another chat's", () => {
    const got = applyAwayEvents(
      { notes: [note("p1", "mac", NOW - 900), note("o1", "other", NOW - 800)], prefs: { off: [], since: {} }, own: {} },
      [ev("c1", { kind: "copy", from: "mac", to: "away1", heard: [], heard_own: [], dropped: {}, off: false, since: null })],
      {},
      NOW,
    );
    expect(pendingFor(got.notes, got.prefs, "away1", "p", NOW).map((p) => p.note.id)).toEqual(["o1"]);
  });

  it("finding 4: the stores go up at launch, before any save", async () => {
    vi.useFakeTimers();
    try {
      shared.notes = [note("n1", "other", Date.now() - 1000)];
      initAwayPending();
      vi.advanceTimersByTime(1100);
      const call = invoke.mock.calls.find((c) => c[0] === "away_pending_store");
      expect(call).toBeTruthy();
      expect((call![1] as { store: { shared: SharedNote[] } }).store.shared.map((n) => n.id)).toEqual(["n1"]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("finding 5: an applied copy is named in the store, so the Mac's switch wins on Away", async () => {
    vi.useFakeTimers();
    try {
      const now = Date.now();
      const copy = ev("c9", { kind: "copy", from: "mac", to: "away1", heard: [], heard_own: [], dropped: {}, off: true, since: null }, now - 10);
      expect(applyAwayPending([copy], now)).toBe(true);
      expect(shared.prefs.off).toContain("away1");
      vi.advanceTimersByTime(1100);
      const calls = invoke.mock.calls.filter((c) => c[0] === "away_pending_store");
      const body = (calls[calls.length - 1]![1] as { store: { applied: string[] } }).store;
      expect(body.applied).toEqual(["c9"]);
      // Kept past the week the event ids are let go.
      expect(applyAwayEvents({ notes: [], prefs: { off: [], since: {} }, own: {}, copies: ["c9"] }, [], {}, now + 30 * 24 * 3600 * 1000).copies).toEqual(["c9"]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("nit 10: an event older than a week is never applied", () => {
    const old = ev("old", { kind: "told", chat: "mac", shared: ["n1"], own: [] }, NOW - 8 * 24 * 3600 * 1000);
    const got = applyAwayEvents({ notes: [note("n1", "other", NOW - 900)], prefs: { off: [], since: {} }, own: {} }, [old], {}, NOW);
    expect(got.changed).toBe(false);
    expect(pendingFor(got.notes, got.prefs, "mac", "p", NOW).map((p) => p.note.id)).toEqual(["n1"]);
  });
});
