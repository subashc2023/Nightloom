// Item 1292: chats hear other chats' file changes (same project), each row
// naming its source chat; a per-chat switch; any one change can be dropped.
import { describe, expect, it } from "vitest";
import { noteText, splitAsideNote, type PendingAsideNote } from "./asideNotes";
import {
  addShared,
  dropShared,
  KEEP_MS,
  loadPrefs,
  loadShared,
  markTold,
  asideRecipient,
  pendingFor,
  pendingForAside,
  savePrefs,
  saveShared,
  setSharing,
  sourceWords,
  type SharePrefs,
} from "./sharedChanges";

const on: SharePrefs = { off: [], since: {} };
const xlsx = { path: "budget.xlsx", added: null, removed: null, how: "shell" as const };
const md = { path: "notes/plan.md", added: 3, removed: 1, how: "edited" as const };

function mem(): Storage {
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

function base() {
  let n = addShared([], { id: "a", project: "p1", source: "blue", sourceName: "BlueDot", aside: false, changes: [xlsx, md], at: 1000 });
  n = addShared(n, { id: "b", project: "p2", source: "far", sourceName: "Far", aside: false, changes: [md], at: 1000 });
  n = addShared(n, { id: "c", project: "p1", source: "blue", sourceName: "BlueDot", aside: true, changes: [md], at: 2000 });
  return n;
}

describe("other chats' changes (item 1292)", () => {
  it("reach every other chat of the same project, never the source or another project", () => {
    const n = base();
    expect(pendingFor(n, on, "poc", "p1", 3000).map((p) => p.note.id)).toEqual(["a", "c"]);
    expect(pendingFor(n, on, "blue", "p1", 3000)).toEqual([]);
    expect(pendingFor(n, on, "poc", "p2", 3000).map((p) => p.note.id)).toEqual(["b"]);
    expect(pendingFor(n, on, "poc", null, 3000)).toEqual([]);
  });

  it("is kept nowhere with no project", () => {
    expect(addShared([], { id: "x", project: null, source: "s", sourceName: "S", aside: false, changes: [md], at: 1 })).toEqual([]);
  });

  it("goes once per chat: told, it is not carried again; given back, it is", () => {
    const n = markTold(base(), "poc", ["a", "c"]);
    expect(pendingFor(n, on, "poc", "p1", 3000)).toEqual([]);
    expect(pendingFor(n, on, "other", "p1", 3000)).toHaveLength(2);
    expect(pendingFor(markTold(n, "poc", ["a"], false), on, "poc", "p1", 3000).map((p) => p.note.id)).toEqual(["a"]);
  });

  it("drops one change for one chat only", () => {
    const n = dropShared(base(), "poc", "a", "budget.xlsx");
    expect(pendingFor(n, on, "poc", "p1", 3000)[0]!.changes.map((c) => c.path)).toEqual(["notes/plan.md"]);
    expect(pendingFor(n, on, "other", "p1", 3000)[0]!.changes).toHaveLength(2);
    // Every change of a note dropped: the note is not carried at all.
    const all = dropShared(n, "poc", "a", "notes/plan.md");
    expect(pendingFor(all, on, "poc", "p1", 3000).map((p) => p.note.id)).toEqual(["c"]);
  });

  it("the switch: off hears nothing; back on hears only what comes after", () => {
    const off = setSharing(on, "poc", false, 1500);
    expect(pendingFor(base(), off, "poc", "p1", 3000)).toEqual([]);
    const back = setSharing(off, "poc", true, 1500);
    expect(pendingFor(base(), back, "poc", "p1", 3000).map((p) => p.note.id)).toEqual(["c"]);
  });

  it("lets a change go after a week", () => {
    expect(pendingFor(base(), on, "poc", "p1", 1000 + KEEP_MS + 1).map((p) => p.note.id)).toEqual(["c"]);
  });

  it("names the source chat in the note, after the asides' rows, and the bubble reads it back", () => {
    const own: PendingAsideNote = { id: "u:1", question: "fix the readme", changes: [{ path: "README.md", added: 1, removed: 1, how: "edited" }], at: 1 };
    const rows = pendingFor(base(), on, "poc", "p1", 3000).map((p) => ({ from: sourceWords(p.note), changes: p.changes }));
    const text = noteText([own], rows);
    expect(text).toContain("an aside the user asked beside this chat and other chats in this project changed files:");
    expect(text).toContain('- chat "BlueDot" changed: `budget.xlsx` (changed by a shell command), `notes/plan.md` (+3 −1)');
    expect(text).toContain('- an aside of chat "BlueDot" changed: `notes/plan.md` (+3 −1)');
    const back = splitAsideNote(`hello\n\n${text}`);
    expect(back.text).toBe("hello");
    expect(back.files).toBe(4);
    expect(back.rows!.map((r) => r.from ?? r.question)).toEqual(["fix the readme", 'chat "BlueDot"', 'an aside of chat "BlueDot"']);
    const only = noteText([], rows);
    expect(only).toContain("since your last turn, other chats in this project changed files:");
  });

  it("survives a relaunch", () => {
    const s = mem();
    const n = dropShared(markTold(base(), "poc", ["a"]), "x", "c", "notes/plan.md");
    saveShared(n, s);
    expect(loadShared(s)).toEqual(n);
    const prefs = setSharing(on, "poc", false, 5);
    savePrefs(prefs, s);
    expect(loadPrefs(s)).toEqual(prefs);
  });

  it("an aside hears what its chat had not heard, then what came after it began, once, and its own ×", () => {
    // Note a (1000) the chat already heard; c (2000) it has not.
    const n = markTold(base(), "poc", ["a"]);
    // A new thread's first question: only what the chat had not heard.
    expect(pendingForAside(n, on, "poc", "p1", null, 3000, 3000).map((p) => p.note.id)).toEqual(["c"]);
    const key = asideRecipient("u1");
    const told = markTold(n, key, ["c"]);
    expect(pendingForAside(told, on, "poc", "p1", key, 1500, 4000)).toEqual([]);
    // A change after the thread began reaches it even once the chat heard it.
    const later = markTold(addShared(told, { id: "d", project: "p1", source: "blue", sourceName: "BlueDot", aside: false, changes: [xlsx], at: 3500 }), "poc", ["d"]);
    expect(pendingForAside(later, on, "poc", "p1", key, 1500, 4000).map((p) => p.note.id)).toEqual(["d"]);
    expect(pendingForAside(dropShared(later, key, "d", "budget.xlsx"), on, "poc", "p1", key, 1500, 4000)).toEqual([]);
    // The chat's switch covers its asides; the source chat's asides never hear its own.
    expect(pendingForAside(later, setSharing(on, "poc", false, 1), "poc", "p1", key, 1500, 4000)).toEqual([]);
    expect(pendingForAside(later, on, "blue", "p1", key, 0, 4000)).toEqual([]);
  });
});
