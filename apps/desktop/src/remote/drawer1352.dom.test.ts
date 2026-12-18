// @vitest-environment happy-dom
/*
 * Item 1352 issue 13 (audit pass 2, p2-07-drawer.png): the drawer's project list kept registry order — Muton 0,
 * College 10, ARENA 8.0 0 … — with Philosophy and Value Generalization below the fold. Newest chat first, as the
 * Chats tab's chips and the Projects page; empty projects last (their + still starts a chat).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Remote from "./Remote.svelte";
import { HOSTS_KEY } from "./hosts";
import { PLACE_KEY } from "./place";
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

});

/* Item 1354: the drawer's order measured on the whole phone page (1350's fetch stand-in), not read from
 * Remote.svelte's source (item 980's lint). */
const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200, headers: { "Content-Type": "application/json" } });
const TOKEN = "1352".padStart(32, "0");
const PROJECTS = ["muton", "college", "arena", "philosophy", "valuegen"];
const CHATS: Record<string, { id: string; label: string; modified: string; last_message: string }[]> = {
  muton: [],
  college: [{ id: "c1", label: "c1", modified: "2026-12-01T10:00:00Z", last_message: "2026-12-01T10:00:00Z" }],
  arena: [],
  philosophy: [{ id: "p1", label: "p1", modified: "2026-12-17T20:00:00Z", last_message: "2026-12-17T20:00:00Z" }],
  valuegen: [{ id: "v1", label: "v1", modified: "2026-12-17T19:00:00Z", last_message: "2026-12-17T19:00:00Z" }],
};
function stand(url: string, init?: RequestInit): Response {
  const path = new URL(url, location.origin).pathname;
  const auth = (init?.headers as Record<string, string> | undefined)?.Authorization;
  if (auth !== `Bearer ${TOKEN}`) return new Response("no", { status: 401 });
  if (path === "/api/events") return new Response(new ReadableStream({ start() {} }), { status: 200, headers: { "Content-Type": "text/event-stream" } });
  if (path === "/api/state") return json({ project: "philosophy", active_chat: "p1", busy: false, connected: true, engine: "claude-code", pending: [], host: "away", features: [] });
  if (/\/transcript$/.test(path)) return json([{ event: "user_message", text: "a question", at: "2026-12-17T20:00:00Z" }]);
  if (path === "/api/push/viewing") return new Response(null, { status: 204 });
  if (path === "/api/projects") return json(PROJECTS.map((id) => ({ id, name: id, active: id === "philosophy" })));
  const m = /^\/api\/projects\/([^/]+)\/chats$/.exec(path);
  if (m) return json(CHATS[m[1]!] ?? []);
  if (path === "/api/chats") return json(CHATS.philosophy);
  return new Response("no route", { status: 404 });
}
const until = async (ok: () => boolean, ms = 3000) => {
  const end = performance.now() + ms;
  while (!ok() && performance.now() < end) await new Promise((r) => setTimeout(r, 10));
  flushSync();
};
const drawn = () => [...document.querySelectorAll("nav.drawer .p2-tg-name")].map((b) => b.textContent?.trim() ?? "");

describe("1352 (13): the phone page's drawer", () => {
  let root: ReturnType<typeof mount> | null = null;
  beforeEach(() => {
    localStorage.clear();
    localStorage.setItem(HOSTS_KEY, JSON.stringify({ away: { base: location.origin, token: TOKEN } }));
    localStorage.setItem(PLACE_KEY, JSON.stringify({ chat: "p1", project: "philosophy", host: "away" }));
    history.replaceState(null, "", "/#chat=p1&host=away");
    Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
    document.hasFocus = () => true;
    vi.stubGlobal("fetch", vi.fn(async (url: string, init?: RequestInit) => stand(url, init)));
    if (!window.matchMedia)
      (window as unknown as { matchMedia: unknown }).matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
  });
  afterEach(() => {
    if (root) unmount(root);
    root = null;
    document.body.innerHTML = "";
    vi.unstubAllGlobals();
  });

  it("lists drawerGroups' order (busiest first), not the registry-ordered tree", async () => {
    root = mount(Remote, { target: document.body });
    flushSync();
    await until(() => drawn().filter((n) => PROJECTS.includes(n)).length >= PROJECTS.length);
    expect(drawn().filter((n) => PROJECTS.includes(n))).toEqual(["philosophy", "valuegen", "college", "muton", "arena"]);
  });
});
