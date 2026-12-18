/*
 * Item 1352 issue 13 (audit pass 2, p2-07-drawer.png): the drawer's project list kept registry order — Muton 0,
 * College 10, ARENA 8.0 0 … — with Philosophy and Value Generalization below the fold. Newest chat first, as the
 * Chats tab's chips and the Projects page; empty projects last (their + still starts a chat).
 */
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { drawerGroups, treeGroups } from "./phoneShell";
import { recentRows } from "./recents";
import type { ChatRow, ProjectRow } from "./client";

const p = (id: string): ProjectRow => ({ id, name: id, active: false }) as ProjectRow;
const c = (id: string, at: string): ChatRow => ({ id, label: id, modified: at, last_message: at }) as ChatRow;

describe("1352 (13): the drawer's projects", () => {
  const projects = ["muton", "college", "arena", "philosophy", "valuegen", "unfiled"].map(p);
  const chatsBy = {
    muton: [],
    college: [c("c1", "2026-12-01T10:00:00Z")],
    arena: [],
    philosophy: [c("p1", "2026-12-17T20:00:00Z")],
    valuegen: [c("v1", "2026-12-17T19:00:00Z")],
    unfiled: [c("u1", "2026-12-16T19:00:00Z")],
  };
  const tree = treeGroups(projects, recentRows(projects, chatsBy));

  it("busiest first, empty projects last in registry order", () => {
    expect(drawerGroups(tree).map((g) => g.pid)).toEqual(["philosophy", "valuegen", "unfiled", "college", "muton", "arena"]);
  });

  it("the drawer lists drawerGroups, not the registry-ordered tree", () => {
    const src = readFileSync(new URL("./Remote.svelte", import.meta.url), "utf8");
    expect(src).toContain("{#each drawerGroups(tree) as g, gi (g.pid)}");
    expect(src).not.toContain("{#each tree as g, gi (g.pid)}");
  });
});
