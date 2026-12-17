/*
 * Item 1352 issue 1 (audit pass 1, 06-chats-tab.png): the Chats tab's project chips followed the registry —
 * All, Muton (0 chats), College…, ARENA 8.0 (0)… — with his busy projects off screen. Busiest first, no empties.
 */
import { describe, expect, it } from "vitest";
import { chipGroups, treeGroups } from "./phoneShell";
import { recentRows } from "./recents";
import type { ChatRow, ProjectRow } from "./client";

const p = (id: string): ProjectRow => ({ id, name: id, active: false }) as ProjectRow;
const c = (id: string, at: string): ChatRow => ({ id, label: id, modified: at, last_message: at }) as ChatRow;

describe("1352 (1): the Chats tab's chips", () => {
  const projects = ["muton", "college", "arena", "philosophy", "valuegen", "unfiled"].map(p);
  const chatsBy = {
    muton: [],
    college: [c("c1", "2026-12-01T10:00:00Z")],
    arena: [],
    philosophy: [c("p1", "2026-12-17T20:00:00Z")],
    valuegen: [c("v1", "2026-12-17T19:00:00Z"), c("v2", "2026-12-10T19:00:00Z")],
    unfiled: [c("u1", "2026-12-16T19:00:00Z")],
  };
  const tree = treeGroups(projects, recentRows(projects, chatsBy));

  it("orders projects by their newest chat and leaves out empty ones", () => {
    expect(chipGroups(tree, null).map((g) => g.pid)).toEqual(["philosophy", "valuegen", "unfiled", "college"]);
  });

  it("keeps an empty project's chip while it is the filter he has on", () => {
    expect(chipGroups(tree, "arena").map((g) => g.pid)).toEqual(["philosophy", "valuegen", "unfiled", "college", "arena"]);
  });
});
