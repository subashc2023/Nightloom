/**
 * Watch's source rows (item 845), pure: his connectors from the last reach check (item 804) and what macOS keeps
 * on this Mac (item 808), one row each, with what the row means now and what it shows when opened.
 */
import type { HomeReach, ReachAccount, ReachStatus } from "../home";
import type { HomeSource } from "../homeSources";
import type { IconName } from "../icons";
import { connectorLook, macLook } from "./sourceLook";

/** Item 873: a row's status light — read by the scan (ok), there but not read (idle), off for Home (off), needs a
 *  sign-in or a look (warn), not answering or turned down (bad). */
export type SourceLight = "ok" | "idle" | "off" | "warn" | "bad";

export interface SourceRow {
  id: string;
  name: string;
  /** Item 873: the service it belongs to (rows of one service are drawn as one group), and the row's name inside
   *  that group ("first account", the address) — the service's own name when it is alone. */
  service: string;
  short: string;
  icon: IconName;
  /** Item 873: the service's tint (`sourceLook.ts`). */
  tint: string;
  light: SourceLight;
  /** The light's hover: what it means, then what to do — two short lines. */
  why: string;
  /** What it means now, a few words. */
  state: string;
  /** It needs him (sign in again, a permission he turned down). */
  hot: boolean;
  /** Item 990/991: where its access comes from, in his words — "through your Claude account's connectors" for a
   *  claude.ai connector (Nightloom itself never signed in to that service), "one of your own Claude Code tools",
   *  "on this Mac". */
  via: string;
  detail: [string, string][];
}

/** Item 990/991: a connector's access, said once — he saw Gmail ×3 green and had "never signed into google". */
export const VIA_CLAUDE = "through your Claude account's connectors";
export const VIA_OWN = "one of your own Claude Code tools";

/** Item 873: rows of one service together, in the order the first of each came. */
export interface SourceGroup {
  service: string;
  icon: IconName;
  tint: string;
  rows: SourceRow[];
}

export function sourceGroups(rows: readonly SourceRow[]): SourceGroup[] {
  const out: SourceGroup[] = [];
  const at = new Map<string, SourceGroup>();
  for (const r of rows) {
    let g = at.get(r.service);
    if (!g) {
      g = { service: r.service, icon: r.icon, tint: r.tint, rows: [] };
      at.set(r.service, g);
      out.push(g);
    }
    g.rows.push(r);
  }
  return out;
}

function connectorLight(a: ReachAccount): [SourceLight, string] {
  if (!a.on) return ["off", "Off for Home\nTurn it on in Settings → Home"];
  if (a.status === "needs_sign_in") return ["warn", "Needs sign-in\nSign in at claude.ai → Settings → Connectors"];
  if (a.status === "failed") return ["bad", "Not answering\nIt did not answer the last check"];
  // Item 990/991: green says where the access comes from — a claude.ai connector on his Claude account.
  const via = a.claude_ai ? "Via your Claude account's connector" : "Via your own Claude Code tool";
  if (a.in_scan) return ["ok", `${via}\nRead by the scan and Home's chat`];
  return ["idle", `${via}\nNot in the scan; Home's chat can read it`];
}

export function sourceRows(
  reach: HomeReach | null,
  mac: readonly HomeSource[] | null,
  name: (a: ReachAccount) => string,
  words: (s: ReachStatus) => string,
  /** Item 845: a time in words, for a row checked on its own since the full check. */
  when: (iso: string) => string = (iso) => iso,
): SourceRow[] {
  const rows: SourceRow[] = [];
  for (const a of reach?.accounts ?? []) {
    const state = !a.on ? "off for Home" : a.status !== "connected" ? words(a.status) : a.in_scan ? "connected · read by the scan" : "connected";
    const full = name(a);
    const look = connectorLook(a.service, a.kind);
    const [light, why] = connectorLight(a);
    rows.push({
      id: `c:${a.connector}`,
      name: full,
      service: a.service,
      short: full.startsWith(`${a.service} · `) ? full.slice(a.service.length + 3) : full,
      icon: look.icon,
      tint: look.tint,
      light,
      why,
      state,
      hot: a.on && a.status !== "connected",
      via: a.claude_ai ? VIA_CLAUDE : VIA_OWN,
      detail: [
        ["Service", a.service],
        ["Status", words(a.status)],
        // Item 990/991: where the access comes from, and which account it is when known.
        [
          "Access",
          a.claude_ai
            ? `A claude.ai connector on your Claude account (claude.ai → Settings → Connectors). Nightloom holds no ${a.service} sign-in of its own; Home reads through Claude Code.`
            : "One of your own Claude Code tools (claude mcp list); Home reads through it.",
        ],
        ["Account", a.address ?? (a.nth === null ? "The one this connector is signed in to" : "Not named yet — the connector does not say which address it is; the next scan that reads it names it here")],
        ["For Home", a.on ? "On — Home may read it; it never writes through it" : "Off — turn it on in Settings → Home"],
        ["Morning scan", a.in_scan ? "Reads it" : "Does not read it"],
        ...(a.checked_at ? ([["Checked", `${when(a.checked_at)}, on its own`]] as [string, string][]) : []),
      ],
    });
  }
  for (const s of mac ?? []) {
    if (s.status === "not_on_this_mac") continue;
    const allowed = s.status === "allowed";
    const look = macLook(s.id);
    const light: SourceLight = allowed ? (s.on ? "ok" : "off") : s.status === "denied" ? "bad" : s.status === "write_only" ? "warn" : "off"; // ~~"idle"~~ (2026-11-19 review: a dim green read as half-connected on a source never asked; the ring says "not reading")
    const why = allowed
      ? s.on
        ? "Allowed · on for Home\nIt reads it; it never writes"
        : "Allowed · off for Home\nTurn it on in Settings → Home"
      : s.status === "denied"
        ? "Not allowed\nAllow it in Settings → Home"
        : s.status === "write_only"
          ? "Add-only access\nHome cannot read it yet"
          : "Not asked yet\nAsk in Settings → Home";
    rows.push({
      id: `m:${s.id}`,
      name: `${s.name} · this Mac`,
      service: `${s.name} · this Mac`,
      short: `${s.name} · this Mac`,
      icon: look.icon,
      tint: look.tint,
      light,
      why,
      state: allowed ? (s.on ? "allowed · on" : "allowed · off for Home") : s.status === "denied" ? "not allowed" : s.status === "write_only" ? "add-only access" : "not asked yet",
      hot: s.status === "denied",
      via: "on this Mac",
      detail: [["Now", s.why], ["Change it", "Settings → Home"]],
    });
  }
  return rows;
}

/** Item 896: a key per Handled row, unique even when two feed rows share their time and words (Svelte throws on a
 *  repeated key in a keyed each, in production too, which stops the window drawing — item 847's P2). The second and
 *  later copies get "#n", so the first keeps its key (and an open row stays open) as rows arrive. */
export function feedKeys(rows: readonly { at: string; line: string }[]): string[] {
  const seen = new Map<string, number>();
  return rows.map((r) => {
    const base = r.at + r.line;
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    return n ? `${base}#${n}` : base;
  });
}

// ---- Handled, as a notification list (item 946) ----

export interface HandledRow<T> {
  row: T;
  /** Stable while older rows stay: `feedKeys` over the rows oldest first. */
  key: string;
  /** Newer than his last "Mark all seen" and not marked seen on its own. */
  unseen: boolean;
}
export interface Handled<T> {
  /** Newest first: every unseen row, then seen ones up to `cap` rows in all. */
  list: HandledRow<T>[];
  unseen: number;
  /** Seen rows past the cap, not drawn. */
  more: number;
}

/**
 * Item 946: Home's feed as the Handled button shows it. A row is unseen while it is newer than `seenAt` (the feed's
 * own seen time, moved by "Mark all seen") and its key is not in `marked` (rows he marked one at a time, kept with
 * the view's state). Nothing is dropped for being seen: seen rows stay listed, dimmed, up to `cap`.
 */
export function handledRows<T extends { at: string; line: string }>(rows: readonly T[], seenAt: string | null, marked: Readonly<Record<string, unknown>>, cap = 60): Handled<T> {
  const seen = seenAt ? Date.parse(seenAt) : NaN;
  const old = [...rows].sort((a, b) => Date.parse(a.at) - Date.parse(b.at));
  const keys = feedKeys(old);
  const all = old.map((row, i): HandledRow<T> => ({ row, key: keys[i], unseen: (Number.isNaN(seen) || Date.parse(row.at) > seen) && !marked[keys[i]] })).reverse();
  const unseen = all.filter((r) => r.unseen).length;
  let room = Math.max(0, cap - unseen);
  const list = all.filter((r) => r.unseen || room-- > 0);
  return { list, unseen, more: all.length - list.length };
}

// ---- Item 1175 polish (blocker 2479): repeated Handled rows fold into one ----

export interface HandledRun<T> {
  /** The run's key: its oldest row's key, stable as newer copies join on top ("run:" before it when folded). */
  key: string;
  /** Newest first, as the list is; one row for a row that does not repeat. */
  rows: HandledRow<T>[];
  /** How many of its rows are unseen. */
  unseen: number;
}

/** Two rows say the same thing: same chat, kind, label, line and place (their times may differ). */
export function sameHandled(a: { kind?: string; label?: string | null; chat?: string | null; project?: string | null; line: string }, b: typeof a): boolean {
  return a.kind === b.kind && (a.label ?? null) === (b.label ?? null) && (a.chat ?? null) === (b.chat ?? null) && (a.project ?? null) === (b.project ?? null) && a.line === b.line;
}

/**
 * Blocker 2479: Handled's list with each run of consecutive identical rows (15 "Exam 4 · Finished" in a row) as one
 * entry, which the list draws as one row with a count that opens to show each. Order is kept; nothing is dropped.
 */
export function handledRuns<T extends { at: string; line: string; kind?: string; label?: string | null; chat?: string | null; project?: string | null }>(list: readonly HandledRow<T>[]): HandledRun<T>[] {
  const out: HandledRun<T>[] = [];
  for (const r of list) {
    const last = out[out.length - 1];
    if (last && sameHandled(last.rows[0].row, r.row)) last.rows.push(r);
    else out.push({ key: r.key, rows: [r], unseen: 0 });
  }
  for (const run of out) {
    run.unseen = run.rows.filter((r) => r.unseen).length;
    if (run.rows.length > 1) run.key = "run:" + run.rows[run.rows.length - 1].key;
  }
  return out;
}

/** The folds he opened that are still runs on the list; `open` itself when none went, so a caller can tell. */
export function pruneRuns(open: Readonly<Record<string, number>>, runs: readonly { key: string }[]): Record<string, number> {
  const live = new Set(runs.map((r) => r.key));
  const out: Record<string, number> = {};
  let gone = false;
  for (const k of Object.keys(open)) {
    if (live.has(k)) out[k] = 1;
    else gone = true;
  }
  return gone ? out : (open as Record<string, number>);
}

/** The one-at-a-time marks still worth keeping: rows still in the feed and newer than `seenAt`. Returns `marked`
 *  itself when nothing goes, so a caller can tell. */
export function pruneMarked(marked: Readonly<Record<string, number>>, rows: readonly { at: string; line: string }[], seenAt: string | null): Record<string, number> {
  const seen = seenAt ? Date.parse(seenAt) : NaN;
  const old = [...rows].sort((a, b) => Date.parse(a.at) - Date.parse(b.at));
  const keys = feedKeys(old);
  const live = new Set(keys.filter((_, i) => Number.isNaN(seen) || Date.parse(old[i].at) > seen));
  const out: Record<string, number> = {};
  let gone = false;
  for (const k of Object.keys(marked)) {
    if (live.has(k)) out[k] = 1;
    else gone = true;
  }
  return gone ? out : (marked as Record<string, number>);
}

/** The button's count: "7", "99+"; empty with none. */
export const unseenWords = (n: number) => (n <= 0 ? "" : n > 99 ? "99+" : String(n));
