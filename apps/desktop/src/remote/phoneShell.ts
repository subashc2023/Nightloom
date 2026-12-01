/**
 * Item 1048 (round-2 design, notes/runner-design/1048-mock/1048-phone-r2.html): the phone's shell — the bottom dock's
 * tabs, the state each tab keeps across switches and reloads, the Chats tab's day groups and project chips, and the
 * drawer's project → chat tree. Pure, so it is tested rather than read from the .svelte files (item 980).
 */
import type { ProjectRow } from "./client";
import { lastActive, UNFILED, type RecentRow } from "./recents";

/** The dock's four places (Home · Chats · Jobs · Search); New chat is the round button beside them. */
export type PhoneTab = "home" | "chats" | "jobs" | "search";
export const PHONE_TABS: readonly { id: PhoneTab; label: string }[] = [
  { id: "home", label: "Home" },
  { id: "chats", label: "Chats" },
  { id: "jobs", label: "Jobs" },
  { id: "search", label: "Search" },
];

/** What every tab keeps (his rule 2026-11-02: every view keeps its state): the tab on screen, the Chats tab's project
 *  chip, the Search tab's words and scope, and each tab's scroll. */
export interface ShellState {
  tab: PhoneTab;
  chatsFilter: string | null;
  searchText: string;
  scroll: Partial<Record<PhoneTab, number>>;
}

export const SHELL_KEY = "nightloom.phone.shell.v1";

export function freshShell(): ShellState {
  return { tab: "home", chatsFilter: null, searchText: "", scroll: {} };
}

const isTab = (t: unknown): t is PhoneTab => t === "home" || t === "chats" || t === "jobs" || t === "search";

/** The kept state read back; anything unreadable is a fresh shell, never a throw. */
export function parseShell(raw: string | null): ShellState {
  const out = freshShell();
  if (!raw) return out;
  try {
    const v = JSON.parse(raw) as Partial<ShellState>;
    if (isTab(v.tab)) out.tab = v.tab;
    if (typeof v.chatsFilter === "string") out.chatsFilter = v.chatsFilter;
    if (typeof v.searchText === "string") out.searchText = v.searchText;
    if (v.scroll && typeof v.scroll === "object") {
      for (const [k, n] of Object.entries(v.scroll)) if (isTab(k) && typeof n === "number" && Number.isFinite(n) && n >= 0) out.scroll[k] = n;
    }
  } catch {
    // A broken value: the fresh shell.
  }
  return out;
}

export function loadShell(store: Pick<Storage, "getItem"> | null = globalThis.localStorage ?? null): ShellState {
  try {
    return parseShell(store?.getItem(SHELL_KEY) ?? null);
  } catch {
    return freshShell();
  }
}

export function saveShell(s: ShellState, store: Pick<Storage, "setItem"> | null = globalThis.localStorage ?? null): void {
  try {
    store?.setItem(SHELL_KEY, JSON.stringify(s));
  } catch {
    // Private mode or a full store: the tab still works, it is not kept.
  }
}

/** The Chats tab's day groups, newest first (mock phone 6: Today · Yesterday · This week · Earlier). */
export type DayGroup = "Today" | "Yesterday" | "This week" | "Earlier";

function dayStart(ms: number): number {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

export function dayGroup(at: string, now: number): DayGroup {
  const t = Date.parse(at);
  if (!Number.isFinite(t)) return "Earlier";
  const today = dayStart(now);
  if (t >= today) return "Today";
  const yesterday = dayStart(today - 1);
  if (t >= yesterday) return "Yesterday";
  if (t >= today - 6 * 86_400_000) return "This week";
  return "Earlier";
}

/** Recents filtered to one project (`null`: all) and grouped by day, keeping their newest-first order. */
export function groupChats(rows: readonly RecentRow[], filter: string | null, now: number): { group: DayGroup; rows: RecentRow[] }[] {
  const out: { group: DayGroup; rows: RecentRow[] }[] = [];
  for (const r of rows) {
    if (filter !== null && r.pid !== filter && !(filter === UNFILED && (r.pid === "" || r.pid === UNFILED))) continue;
    const g = dayGroup(lastActive(r.chat), now);
    const last = out[out.length - 1];
    if (last && last.group === g) last.rows.push(r);
    else {
      const same = out.find((x) => x.group === g);
      if (same) same.rows.push(r);
      else out.push({ group: g, rows: [r] });
    }
  }
  return out;
}

/** Chats he used today, for Home's third tile. */
export function chatsToday(rows: readonly RecentRow[], now: number): number {
  return rows.filter((r) => dayGroup(lastActive(r.chat), now) === "Today").length;
}

/** One project's branch in the drawer's tree (mock phone 5, C2's tree): its newest chats, how many it has. */
export interface TreeGroup {
  pid: string;
  name: string;
  /** The tree's colour key for the project's name (a stable pick by its id). */
  hue: number;
  count: number;
  chats: RecentRow[];
}

/** The four project colours of the mock (amber, violet, cyan, green), picked stably by id. */
export function projectHue(pid: string): number {
  let h = 0;
  for (const ch of pid) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return h % 4;
}

/** Projects in the host's order (Home's project left out — the dock has Home), each with its `per` newest chats; No
 *  project last. A project with no chats is still listed (its + starts one). */
export function treeGroups(projects: readonly ProjectRow[], rows: readonly RecentRow[], per = 4): TreeGroup[] {
  const byPid = new Map<string, RecentRow[]>();
  for (const r of rows) {
    const k = r.pid === "" ? UNFILED : r.pid;
    const list = byPid.get(k);
    if (list) list.push(r);
    else byPid.set(k, [r]);
  }
  const out: TreeGroup[] = [];
  const named = projects.filter((p) => p.id !== UNFILED && !p.home);
  for (const p of named) {
    const all = byPid.get(p.id) ?? [];
    out.push({ pid: p.id, name: p.name, hue: projectHue(p.id), count: all.length, chats: all.slice(0, per) });
  }
  const loose = byPid.get(UNFILED) ?? [];
  // An old host with no projects lists its chats under "" — they are the whole tree.
  if (loose.length > 0 || projects.some((p) => p.id === UNFILED)) {
    out.push({ pid: UNFILED, name: named.length === 0 && projects.length === 0 ? "Chats" : "No project", hue: 3, count: loose.length, chats: loose.slice(0, per) });
  }
  return out;
}

/** A running task's age on its row (mock phone 1: "3m", "12m", "1h 4m"); empty when unknown. */
export function elapsedShort(since: number | null | undefined, now: number): string {
  if (!since) return "";
  const min = Math.max(0, Math.floor((now - since) / 60_000));
  if (min < 1) return "now";
  if (min < 60) return `${min}m`;
  return `${Math.floor(min / 60)}h ${min % 60}m`;
}

/** Home's "done" window (mock phone 1, "Done tonight"): from 6 PM yesterday when it is before 5 AM, else from
 *  midnight; called "tonight" from 6 PM to 5 AM, "today" otherwise. */
export function doneWindow(now: number): { from: number; label: string } {
  const d = new Date(now);
  const h = d.getHours();
  const start = new Date(now);
  if (h < 5) {
    start.setDate(start.getDate() - 1);
    start.setHours(18, 0, 0, 0);
  } else start.setHours(0, 0, 0, 0);
  return { from: start.getTime(), label: h >= 18 || h < 5 ? "Done tonight" : "Done today" };
}

/** A finished row counts as done in the window when its time is inside it. */
export function inWindow(at: string, from: number): boolean {
  const t = Date.parse(at);
  return Number.isFinite(t) && t >= from;
}

/** A row's time as the mock writes it (phone 1): "now", "12m", "2h" today, "Yest.", a weekday this week, else "Nov 3". */
export function relWhen(at: string, now: number): string {
  const t = Date.parse(at);
  if (!Number.isFinite(t)) return "";
  const min = Math.floor((now - t) / 60_000);
  if (min < 1) return "now";
  const g = dayGroup(at, now);
  if (g === "Today") return min < 60 ? `${min}m` : `${Math.floor(min / 60)}h`;
  if (g === "Yesterday") return "Yest.";
  const d = new Date(t);
  if (g === "This week") return d.toLocaleDateString("en-US", { weekday: "short" });
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
}
