// Item 1292b (blocker 2717): a change to a global file outside any project
// (~/.claude/CLAUDE.md, practices) reaches every chat in every project,
// with the same per-chat switch and per-change ×; a project's memory
// (~/.claude/projects/<folder>/memory) reaches only that project's chats.
import { describe, expect, it } from "vitest";
import { cleanChanges, type AsideChange } from "./asideNotes";
import {
  addShared,
  dropShared,
  GLOBAL_PROJECT,
  loadShared,
  memoryFolder,
  pendingFor,
  pendingForAside,
  projectForMemory,
  saveShared,
  setSharing,
  type SharePrefs,
} from "./sharedChanges";

const on: SharePrefs = { off: [], since: {} };
const mem: AsideChange = { path: "~/.claude/CLAUDE.md", added: 2, removed: null, how: "edited", global: true };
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

  it("shares a project's memory only with that project's chats", () => {
    // Coordinator's must-fix: ~/.claude/projects/<folder>/memory is per-project.
    const folderA = memoryFolder("/Users/me/code/proj-a");
    expect(folderA).toBe("-Users-me-code-proj-a");
    const projects: Record<string, string> = { [folderA]: "pA", [memoryFolder("/Users/me/code/b")]: "pB" };
    const memA: AsideChange = { path: `~/.claude/projects/${folderA}/memory/rule.md`, added: 1, removed: null, how: "written", memory: folderA };
    const lookup = (f: string) => projects[f] ?? null;
    // Written from a chat of project A: rides A's own note.
    let n = addShared([], { id: "a", project: "pA", source: "src", sourceName: "Src", aside: false, changes: [memA], at: 1000 }, lookup);
    expect(pendingFor(n, on, "a2", "pA", 2000).map((p) => p.changes.map((c) => c.path))).toEqual([[memA.path]]);
    expect(pendingFor(n, on, "b1", "pB", 2000)).toEqual([]);
    expect(pendingFor(n, on, "loose", null, 2000)).toEqual([]);
    expect(pendingForAside(n, on, "b1", "pB", "aside:u", 500, 2000)).toEqual([]);
    // Written from a chat of project B (or none): still A's chats only.
    n = addShared([], { id: "b", project: "pB", source: "srcB", sourceName: "B", aside: false, changes: [memA, local], at: 1000 }, lookup);
    expect(n.map((x) => [x.id, x.project])).toEqual([
      ["b", "pB"],
      ["b:mem:pA", "pA"],
    ]);
    expect(pendingFor(n, on, "a2", "pA", 2000).map((p) => p.note.id)).toEqual(["b:mem:pA"]);
    expect(pendingFor(n, on, "b1", "pB", 2000)[0]?.changes.map((c) => c.path)).toEqual(["src/a.ts"]);
    // A memory folder no project maps to is not shared at all.
    expect(addShared([], { id: "c", project: "pB", source: "s", sourceName: "S", aside: false, changes: [{ ...memA, memory: "-elsewhere" }], at: 1 }, lookup)).toEqual([]);
  });

  it("maps a memory folder to a project only when exactly one matches", () => {
    const one = [{ id: "pA", root: "/Users/me/code/proj-a" }, { id: "pB", root: "/Users/me/code/b" }, { id: "doc", root: null }];
    expect(projectForMemory(one, "-Users-me-code-proj-a")).toBe("pA");
    expect(projectForMemory(one, "-Users-me-code-zzz")).toBeNull();
    // "/x/a-b" and "/x/a/b" encode to the same folder: shared with neither.
    const clash = [{ id: "p1", root: "/x/a-b" }, { id: "p2", root: "/x/a/b" }];
    expect(memoryFolder("/x/a-b")).toBe(memoryFolder("/x/a/b"));
    expect(projectForMemory(clash, "-x-a-b")).toBeNull();
    const memX: AsideChange = { path: "~/.claude/projects/-x-a-b/memory/m.md", added: 1, removed: null, how: "written", memory: "-x-a-b" };
    expect(addShared([], { id: "k", project: "p1", source: "s", sourceName: "S", aside: false, changes: [memX], at: 1 }, (f) => projectForMemory(clash, f))).toEqual([]);
  });

  it("keeps the global mark through the wire and the store", () => {
    expect(cleanChanges([{ path: "x", added: 1, removed: 0, how: "edited", global: true }, { path: "y", how: "edited" }, { path: "z", how: "written", memory: "-a" }])).toEqual([
      { path: "x", added: 1, removed: 0, how: "edited", global: true },
      { path: "y", added: null, removed: null, how: "edited" },
      { path: "z", added: null, removed: null, how: "written", memory: "-a" },
    ]);
    const s = store();
    saveShared(mixed(), s);
    const back = loadShared(s);
    expect(back.find((x) => x.id === "t:global")?.changes.every((c) => c.global)).toBe(true);
    expect(pendingFor(back, on, "far", "p2", 2000).map((p) => p.note.id)).toEqual(["t:global"]);
  });
});
