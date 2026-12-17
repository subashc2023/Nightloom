// @vitest-environment happy-dom
/*
 * Item 1339: the pending-changes strip named source chats by a snapshot (a new chat's first-message text, or ""
 * drawn as "another chat"), gave no time, and listed one flat row per file. His words: "neither of these even
 * exists ... There is no chat name that in the project" and "It also looks very ugly". Now each source is named
 * by what it is called now (or "a deleted chat"), grouped with how many files and when, and the chip says why.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import { addSharedChange, pendingForChat, pendingRows, setSourceNamer, shared, takeAsideNote } from "./asideNotes.svelte";
import { splitAsideNote } from "./asideNotes";
import PendingChanges from "./PendingChanges.svelte";
import { keptSet } from "./keptFolds.svelte";
import { chipWords, groupRows, rowLabel } from "./pendingGroups";
import { liveSource, sourceLabel, sourceWords, type SourceNow } from "./sharedChanges";

const ME = "chat-me";
const ch = (path: string) => ({ path, added: 1, removed: 0, how: "edited" as const });
let roots: ReturnType<typeof mount>[] = [];
let live: Record<string, SourceNow> = {};

beforeEach(() => {
  localStorage.clear();
  shared.notes = [];
  shared.prefs = { off: [], since: {} };
  live = {};
  setSourceNamer((source) => live[source] ?? null);
  keptSet(`${ME}|pendingchanges`, true, false);
});
afterEach(() => {
  for (const r of roots) unmount(r);
  roots = [];
  document.body.innerHTML = "";
  setSourceNamer(() => null);
});

function strip(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  roots.push(mount(PendingChanges as never, { target: el, props: { chat: ME, project: "p1" } } as never));
  flushSync();
  return el;
}

/** His screenshot's case: 3 files from a chat snapshotted by its first message, 5 from one snapshotted as "". */
function hisCase(): void {
  const t = Date.now() - 30 * 60_000;
  addSharedChange("p1", "chat-a", "Okay, so I have been spending a lot of time thinking about p", false, [ch(".agents/philosophy-backlog.md"), ch("research/a.md"), ch("research/b.md")], "n-a", t);
  addSharedChange("p1", "chat-b", "", false, [ch(".agents/README.md"), ch("rubric.md"), ch("AGENTS.md"), ch("judge-prompt.md"), ch("render.py")], "n-b", t + 60_000);
}

describe("1339: sources named now", () => {
  it("names each source by its current title, or a deleted chat — never the snapshot or 'another chat'", () => {
    hisCase();
    live = { "chat-a": { name: "BlueDot" }, "chat-b": "deleted" };
    const rows = pendingRows(ME, "p1");
    expect(new Set(rows.map((r) => r.label))).toEqual(new Set(["BlueDot", "a deleted chat"]));
    expect(rows.some((r) => r.label.includes("another chat") || r.label.includes("Okay, so"))).toBe(false);
  });

  it("the text the model receives carries the same live names, and still parses back", () => {
    hisCase();
    live = { "chat-a": { name: "BlueDot" }, "chat-b": "deleted" };
    const t = takeAsideNote(ME, "p1");
    expect(t?.text).toContain('- chat "BlueDot" changed:');
    expect(t?.text).toContain("- a deleted chat changed:");
    expect(t?.text).not.toContain("another chat");
    const back = splitAsideNote(`hi\n\n${t?.text}`);
    expect(back.rows?.map((r) => r.from)).toEqual(['chat "BlueDot"', "a deleted chat"]);
  });

  it("unknown here (another project's chat) falls back to the name it had", () => {
    addSharedChange("p1", "chat-x", "Old name", true, [ch("x.md")]);
    expect(pendingRows(ME, "p1")[0].label).toBe("aside of Old name");
  });

  it("liveSource: listed → its tab title; running → its name; gone from this project's loaded listing → deleted", () => {
    const w = { sessions: [{ id: "a", title: null, first_user: "**Plan** for Monday\nmore" }], running: { r: { name: "Runner" } }, listed: "p1" };
    expect(liveSource("a", "p1", w)).toEqual({ name: "Plan for Monday" });
    expect(liveSource("r", "p1", w)).toEqual({ name: "Runner" });
    expect(liveSource("z", "p1", w)).toBe("deleted");
    expect(liveSource("z", "p2", w)).toBeNull();
    expect(liveSource("z", "p1", { ...w, sessions: [] })).toBeNull();
    expect(sourceWords({ sourceName: "", aside: false })).toBe("an untitled chat");
    expect(sourceLabel({ sourceName: "x", aside: true }, "deleted")).toBe("aside of a deleted chat");
  });
});

describe("1339: grouped, timed, and why they wait", () => {
  it("the chip says how many, from how many chats, and why", () => {
    hisCase();
    live = { "chat-a": { name: "BlueDot" }, "chat-b": { name: "Rubric" } };
    const el = strip();
    expect(el.querySelector(".pc-chip")?.textContent).toContain("8 changes from 2 other chats since this chat's last message");
  });

  it("one line per source chat with its file count and when; unfolds to its files", () => {
    hisCase();
    live = { "chat-a": { name: "BlueDot" }, "chat-b": { name: "Rubric" } };
    const el = strip();
    const heads = [...el.querySelectorAll(".pc-name")].map((b) => b.textContent?.replace(/\s+/g, " ").trim());
    expect(heads).toEqual(["▸ BlueDot · 3 files · 30m ago", "▸ Rubric · 5 files · 29m ago"]);
    expect(el.querySelectorAll(".pc-file")).toHaveLength(0);
    (el.querySelector(".pc-name") as HTMLButtonElement).click();
    flushSync();
    expect([...el.querySelectorAll(".pc-file")].map((f) => f.textContent)).toEqual([".agents/philosophy-backlog.md", "research/a.md", "research/b.md"]);
  });

  it("a chat's × leaves all its changes out of this message; the other chat's stay", () => {
    hisCase();
    live = { "chat-a": { name: "BlueDot" }, "chat-b": { name: "Rubric" } };
    const el = strip();
    (el.querySelector("[data-pending-drop-group]") as HTMLButtonElement).click();
    flushSync();
    const left = pendingForChat(ME, "p1").others;
    expect(left).toHaveLength(1);
    expect(left[0].note.source).toBe("chat-b");
    expect(el.querySelector(".pc-chip")?.textContent).toContain("5 changes from 1 other chat");
  });

  it("a rename shows at once — the name is read live, not stored", () => {
    hisCase();
    live = { "chat-a": { name: "BlueDot" } };
    expect(pendingRows(ME, "p1")[0].label).toBe("BlueDot");
    live = { "chat-a": { name: "BlueDot v2" } };
    expect(pendingRows(ME, "p1")[0].label).toBe("BlueDot v2");
  });

  it("phone rows from Away (no 1339 fields) group by their words alike", () => {
    const rows = [
      { kind: "shared" as const, recipient: ME, id: "1", from: 'chat "BlueDot"', path: "a" },
      { kind: "shared" as const, recipient: ME, id: "2", from: 'chat "BlueDot"', path: "b" },
      { kind: "shared" as const, recipient: ME, id: "3", from: 'an aside of chat "BlueDot"', path: "c" },
    ];
    expect(rowLabel(rows[2])).toBe("aside of BlueDot");
    const g = groupRows(rows);
    expect(g.map((x) => [x.label, x.rows.length])).toEqual([
      ["BlueDot", 2],
      ["aside of BlueDot", 1],
    ]);
    expect(chipWords(g, { aside: true })).toBe("3 changes from 1 other chat since this thread's last question");
  });
});
