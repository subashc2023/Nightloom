import { describe, expect, it } from "vitest";
import type { ChatRow, ProjectRow } from "./client";
import { chatsToday, dayGroup, freshShell, groupChats, parseShell, treeGroups } from "./phoneShell";
import type { RecentRow } from "./recents";

const NOW = new Date(2026, 11, 1, 1, 30).getTime();
const at = (daysAgo: number, h = 0) => new Date(new Date(2026, 11, 1 - daysAgo, h, 0).getTime()).toISOString();
const chat = (id: string, when: string): ChatRow => ({ id, label: id, modified: when, user_turns: 1, kind: "chat", mode: "normal", last_message: when });
const row = (id: string, pid: string, daysAgo: number): RecentRow => ({ chat: chat(id, at(daysAgo, 0)), pid, project: pid || null });

describe("1048 phone shell", () => {
  it("keeps the tab, the chip, the search words and scroll across a reload; junk reads as fresh", () => {
    const s = parseShell(JSON.stringify({ tab: "search", chatsFilter: "p1", searchText: "retry", scroll: { chats: 120, bogus: 3, jobs: -1 } }));
    expect(s).toEqual({ tab: "search", chatsFilter: "p1", searchText: "retry", scroll: { chats: 120 } });
    expect(parseShell("{not json")).toEqual(freshShell());
    expect(parseShell(JSON.stringify({ tab: "settings" })).tab).toBe("home");
  });

  it("groups chats by day: Today, Yesterday, This week, Earlier", () => {
    expect(dayGroup(at(0, 0), NOW)).toBe("Today");
    expect(dayGroup(at(1, 12), NOW)).toBe("Yesterday");
    expect(dayGroup(at(4), NOW)).toBe("This week");
    expect(dayGroup(at(30), NOW)).toBe("Earlier");
    const rows = [row("a", "p1", 0), row("b", "p2", 0), row("c", "p1", 1), row("d", "p1", 20)];
    expect(groupChats(rows, null, NOW).map((g) => [g.group, g.rows.map((r) => r.chat.id)])).toEqual([
      ["Today", ["a", "b"]],
      ["Yesterday", ["c"]],
      ["Earlier", ["d"]],
    ]);
    expect(groupChats(rows, "p1", NOW).flatMap((g) => g.rows.map((r) => r.chat.id))).toEqual(["a", "c", "d"]);
    expect(chatsToday(rows, NOW)).toBe(2);
  });

  it("builds the drawer tree: projects in order, Home left out, No project last, newest chats capped", () => {
    const projects: ProjectRow[] = [
      { id: "home", name: "Home", active: false, home: true },
      { id: "p1", name: "Nightloom", active: true },
      { id: "p2", name: "School", active: false },
      { id: "unfiled", name: "No project", active: false },
    ];
    const rows = [row("a", "p1", 0), row("b", "p1", 0), row("c", "p1", 1), row("x", "unfiled", 2), row("h", "home", 0)];
    const t = treeGroups(projects, rows, 2);
    expect(t.map((g) => [g.name, g.count, g.chats.map((r) => r.chat.id)])).toEqual([
      ["Nightloom", 3, ["a", "b"]],
      ["School", 0, []],
      ["No project", 1, ["x"]],
    ]);
  });
});

describe("1048 Home's tiles", () => {
  it("names a task's age and the done window", async () => {
    const { elapsedShort, doneWindow, inWindow } = await import("./phoneShell");
    expect(elapsedShort(NOW - 3 * 60_000, NOW)).toBe("3m");
    expect(elapsedShort(NOW - 64 * 60_000, NOW)).toBe("1h 4m");
    expect(elapsedShort(null, NOW)).toBe("");
    const w = doneWindow(NOW);
    expect(w.label).toBe("Done tonight");
    expect(new Date(w.from).getHours()).toBe(18);
    expect(inWindow(new Date(2026, 10, 30, 22, 58).toISOString(), w.from)).toBe(true);
    expect(inWindow(new Date(2026, 10, 30, 12, 0).toISOString(), w.from)).toBe(false);
    expect(doneWindow(new Date(2026, 11, 1, 14, 0).getTime()).label).toBe("Done today");
  });
});

describe("1048 row times", () => {
  it("reads now, minutes, hours, Yest., a weekday, a date", async () => {
    const { relWhen } = await import("./phoneShell");
    expect(relWhen(new Date(NOW - 20_000).toISOString(), NOW)).toBe("now");
    expect(relWhen(new Date(NOW - 12 * 60_000).toISOString(), NOW)).toBe("12m");
    expect(relWhen(new Date(2026, 10, 30, 20, 0).toISOString(), NOW)).toBe("Yest.");
    expect(relWhen(new Date(2026, 10, 27, 20, 0).toISOString(), NOW)).toBe("Fri");
    expect(relWhen(new Date(2026, 9, 3, 20, 0).toISOString(), NOW)).toBe("Oct 3");
  });
});
