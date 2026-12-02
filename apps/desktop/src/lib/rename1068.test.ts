import { describe, expect, it } from "vitest";
import { daySections, usedAt } from "./chatList";
import { newestByThread } from "./sidebar/marks";
import { lastActive } from "../remote/recents";
import type { ChatRow } from "../remote/client";
import type { SidebarRow } from "./forkTree";
import type { SessionMeta } from "./types";

// Item 1068: a rename moves a chat nowhere.

describe("a chat's place follows use, not the file's time (1068)", () => {
  const NOW = Date.parse("2026-12-02T12:00:00");
  const meta = (id: string, modified: string, active?: string, thread?: string): SessionMeta =>
    ({ id, path: "", modified, active, thread, user_turns: 1, first_user: id, title: null }) as SessionMeta;

  it("reads the backend's use time, and the file's time on a row the window built", () => {
    expect(usedAt({ modified: "2026-12-02T11:00:00Z", active: "2026-11-30T09:00:00Z" })).toBe("2026-11-30T09:00:00Z");
    expect(usedAt({ modified: "2026-12-02T11:00:00Z" })).toBe("2026-12-02T11:00:00Z");
  });

  it("keeps a chat used two days ago under its day when renamed today", () => {
    const renamed = meta("old", "2026-12-02T11:30:00", "2026-11-30T09:00:00");
    const rows: SidebarRow[] = [{ meta: renamed, depth: 0 } as SidebarRow];
    expect(daySections(rows, NOW).map((s) => s.key)).toEqual(["week"]);
  });

  it("orders threads by their newest use, so a rename does not lift its thread", () => {
    const newest = newestByThread([
      meta("x", "2026-12-02T11:30:00Z", "2026-11-20T09:00:00Z", "renamed-in"),
      meta("y", "2026-12-01T10:00:00Z", "2026-12-01T10:00:00Z", "used"),
    ]);
    expect(newest.get("used")!).toBeGreaterThan(newest.get("renamed-in")!);
  });

  it("puts a phone row with no message yet by its birth, not a rename", () => {
    const row = { id: "p", label: "p", modified: "2026-12-02T11:30:00Z", user_turns: 0, kind: "build", mode: "normal", active: "2026-11-01T00:00:00Z" } as ChatRow;
    expect(lastActive(row)).toBe("2026-11-01T00:00:00Z");
    expect(lastActive({ ...row, last_message: "2026-11-05T00:00:00Z" })).toBe("2026-11-05T00:00:00Z");
    expect(lastActive({ ...row, active: undefined })).toBe("2026-12-02T11:30:00Z");
  });
});
