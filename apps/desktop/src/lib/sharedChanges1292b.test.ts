// Item 1292b (blocker 2717): a change to a global file outside any project
// (memory, ~/.claude/CLAUDE.md, practices) reaches every chat in every
// project, with the same per-chat switch and per-change ×.
import { describe, expect, it } from "vitest";
import { cleanChanges, type AsideChange } from "./asideNotes";
import {
  addShared,
  dropShared,
  GLOBAL_PROJECT,
  loadShared,
  pendingFor,
  pendingForAside,
  saveShared,
  setSharing,
  type SharePrefs,
} from "./sharedChanges";

const on: SharePrefs = { off: [], since: {} };
const mem: AsideChange = { path: "~/.claude/projects/-a/memory/rule.md", added: 2, removed: null, how: "written", global: true };
const prac: AsideChange = { path: "~/.claude/practices/practices.md", added: 1, removed: 1, how: "edited", global: true };
const local: AsideChange = { path: "src/a.ts", added: 1, removed: 0, how: "edited" };

function store(): Storage {
  const m = new Map<string, string>();
  return {
    getItem: (k) => m.get(k) ?? null,
    setItem: (k, v) => void m.set(k, v),
    removeItem: (k) => void m.delete(k),
    clear: () => m.clear(),
    key: () => null,
    length: 0,
  };
}

function mixed() {
  return addShared([], { id: "t", project: "p1", source: "blue", sourceName: "BlueDot", aside: false, changes: [local, mem, prac], at: 1000 });
}

describe("global file changes reach every chat (item 1292b)", () => {
  it("keeps a turn's global files apart from its project files", () => {
    const n = mixed();
    expect(n.map((x) => [x.id, x.project, x.changes.map((c) => c.path)])).toEqual([
      ["t", "p1", ["src/a.ts"]],
      ["t:global", GLOBAL_PROJECT, [mem.path, prac.path]],
    ]);
  });

  it("reaches chats of another project and of none; project files stay in theirs", () => {
    const n = mixed();
    expect(pendingFor(n, on, "far", "p2", 2000).map((p) => p.note.id)).toEqual(["t:global"]);
    expect(pendingFor(n, on, "loose", null, 2000).map((p) => p.note.id)).toEqual(["t:global"]);
    expect(pendingFor(n, on, "poc", "p1", 2000).map((p) => p.note.id)).toEqual(["t", "t:global"]);
    expect(pendingFor(n, on, "blue", "p1", 2000)).toEqual([]);
  });

  it("is kept from a chat with no project", () => {
    const n = addShared([], { id: "x", project: null, source: "s", sourceName: "S", aside: false, changes: [local, mem], at: 1 });
    expect(n.map((x) => x.id)).toEqual(["x:global"]);
  });

  it("honours the per-chat switch and one change's ×", () => {
    let n = mixed();
    const off = setSharing(on, "far", false, 1500);
    expect(pendingFor(n, off, "far", "p2", 2000)).toEqual([]);
    n = dropShared(n, "far", "t:global", mem.path);
    expect(pendingFor(n, on, "far", "p2", 2000)[0]?.changes.map((c) => c.path)).toEqual([prac.path]);
    // Another chat still hears both.
    expect(pendingFor(n, on, "loose", null, 2000)[0]?.changes).toHaveLength(2);
  });

  it("reaches an aside thread of a chat in another project", () => {
    const n = mixed();
    expect(pendingForAside(n, on, "far", "p2", "aside:u1", 500, 2000).map((p) => p.note.id)).toEqual(["t:global"]);
  });

  it("keeps the global mark through the wire and the store", () => {
    expect(cleanChanges([{ path: "x", added: 1, removed: 0, how: "edited", global: true }, { path: "y", how: "edited" }])).toEqual([
      { path: "x", added: 1, removed: 0, how: "edited", global: true },
      { path: "y", added: null, removed: null, how: "edited" },
    ]);
    const s = store();
    saveShared(mixed(), s);
    const back = loadShared(s);
    expect(back.find((x) => x.id === "t:global")?.changes.every((c) => c.global)).toBe(true);
    expect(pendingFor(back, on, "far", "p2", 2000).map((p) => p.note.id)).toEqual(["t:global"]);
  });
});
