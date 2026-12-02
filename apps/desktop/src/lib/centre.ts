/**
 * The notification centre and the daily pass (nightshift backlog 069), as
 * data: the daily switch's preference and its "is it due" rule, and the
 * notices — five kinds, every one *derived* from something the app already
 * reads (the proposal stores, the dream's commits, the Nightshift rows,
 * the build stamp) and filtered by a dismissed set that is the only thing
 * stored. `state.svelte.ts` reads and writes the preferences and runs the
 * pass; `NotificationCentre.svelte` draws the list. Nothing here touches
 * the store, so every rule below is pinned by `centre.test.ts`.
 */
import type { AppliedNotice, BuildStamp, CliStatus, DreamCommit, FlatAlarm, MemoryCommit, NightshiftRow, ProjectRef, ProposalNotice } from "./types";
import { cliNoticeDetail, cliNoticeId, cliNoticeTitle, offersUpdate } from "./cliUpdate";
import { buildLabel } from "./buildNumber";

// ---- the daily switch ----

export const DAILY_KEY = "nightloom.daily";
export const DAILY_LAST_KEY = "nightloom.daily.last";
export const DISMISSED_KEY = "nightloom.centre.dismissed";
export const BUILD_KEY = "nightloom.centre.build";

export interface DailyPrefs {
  /** Capture and dream once a day. ~~Off until he says otherwise: the pass
   *  runs unattended and bills whatever engine runs it.~~ On by default
   *  since nightshift item 278 (2026-10-02, his yes): the pass waits for
   *  the day's hour and then for an idle Mac (`autoPass.ts`). */
  on: boolean;
  /** The hour, 0–23, local time. */
  hour: number;
  /** A macOS banner when the bell gains something. Off by default (the
   *  item's plan; blocker 106 keeps the plugin). */
  notifyMac: boolean;
}

export const DEFAULT_HOUR = 4;

export function parseDailyPrefs(raw: string | null): DailyPrefs {
  try {
    if (raw) {
      const p = JSON.parse(raw) as Partial<DailyPrefs>;
      const hour = typeof p.hour === "number" && p.hour >= 0 && p.hour <= 23 ? Math.floor(p.hour) : DEFAULT_HOUR;
      return { on: !!p.on, hour, notifyMac: !!p.notifyMac };
    }
  } catch {
    // A malformed preference costs the preference, not the feature.
  }
  return { on: true, hour: DEFAULT_HOUR, notifyMac: false };
}

export function loadDailyPrefs(): DailyPrefs {
  try {
    return parseDailyPrefs(localStorage.getItem(DAILY_KEY));
  } catch {
    return parseDailyPrefs(null);
  }
}

export function saveDailyPrefs(p: DailyPrefs): void {
  try {
    localStorage.setItem(DAILY_KEY, JSON.stringify(p));
  } catch {
    // best-effort
  }
}

/** When the last daily pass started, ms since the epoch, or null. */
export function loadLastDaily(): number | null {
  try {
    const raw = localStorage.getItem(DAILY_LAST_KEY);
    const n = raw ? Number(raw) : NaN;
    return Number.isFinite(n) ? n : null;
  } catch {
    return null;
  }
}

export function saveLastDaily(ms: number): void {
  try {
    localStorage.setItem(DAILY_LAST_KEY, String(ms));
  } catch {
    // best-effort
  }
}

/** Today's firing time — `hour` o'clock local — for the day `now` is in. */
export function fireTimeOf(hour: number, now: Date): Date {
  const t = new Date(now);
  t.setHours(hour, 0, 0, 0);
  return t;
}

/**
 * Whether the daily pass is due: the switch is on, the day's hour has come,
 * and no pass has run since that hour. One rule serves every trigger — the
 * minute clock while the app is open fires at the hour; a launch or a wake
 * after the hour fires at once, which is how a pass missed while the app
 * was closed or the Mac asleep happens on the next launch rather than
 * never; and an app opened before the hour waits for it, so "every day at
 * 4" means 4, not "whenever". A pass that ran two days ago counts as
 * before today's hour, so it is due the moment the hour is reached.
 */
export function dailyDue(prefs: DailyPrefs, lastMs: number | null, now: Date): boolean {
  if (!prefs.on) return false;
  const fire = fireTimeOf(prefs.hour, now).getTime();
  if (now.getTime() < fire) return false;
  if (lastMs == null) return true;
  // A pass within the last `RECENT_PASS_MS` is today's — a *Run now* at
  // 03:50 with the hour at 04:00 used to be followed by a second full
  // pass ten minutes later (backlog 133, review B's FB9).
  if (now.getTime() - lastMs < RECENT_PASS_MS) return false;
  return lastMs < fire;
}

/** How recent a pass must be to count as today's whatever the hour. */
export const RECENT_PASS_MS = 12 * 60 * 60 * 1000;

// ---- the notices ----

export type NoticeKind = "canary" | "proposal" | "dream" | "memory" | "morning" | "blocker" | "release" | "cli";

/** One row of the panel. `id` is stable for as long as the thing it names
 *  is unchanged, which is what "dismissed" is keyed on. */
export interface Notice {
  kind: NoticeKind;
  id: string;
  title: string;
  detail: string;
  /** RFC 3339 when the source carries one. */
  at: string | null;
  project: ProjectRef | null;
  /** The proposal, for a `proposal` notice. */
  proposal?: ProposalNotice;
  /** The commit, for a `dream` notice. */
  commit?: DreamCommit;
  /** For a `dream` notice no commit carries (backlog 344): the dream's
   *  write to an `AGENTS.md` outside git, reverted from its copy. */
  applied?: AppliedNotice;
  /** The version check, for a `cli` notice (nightshift backlog 182). */
  cli?: CliStatus;
  /** The change, for a `memory` notice (item 751). */
  memory?: MemoryCommit;
  /** The alarm, for a `canary` notice (item 758). */
  canary?: FlatAlarm;
}

export const KIND_LABEL: Record<NoticeKind, string> = {
  canary: "Claude Code's cache switch (item 758)",
  proposal: "Proposals",
  dream: "Notes changed by a dream",
  memory: "Claude Code's memory changed",
  morning: "Morning pages",
  blocker: "Blockers",
  release: "Releases",
  cli: "Claude Code",
};

/** Item 758's canary first: it means every new chat may be paying a
 *  re-write until the switch is re-matched. */
export const KIND_ORDER: NoticeKind[] = ["canary", "proposal", "dream", "memory", "morning", "blocker", "release", "cli"];

export interface NoticeSources {
  proposals: ProposalNotice[];
  commits: DreamCommit[];
  /** The dream's `AGENTS.md` writes no commit carries (backlog 344). */
  applied?: AppliedNotice[];
  /** Changes to Claude Code's own memory folders (item 751). */
  memory?: MemoryCommit[];
  /** Every registered project's row; those without a contract contribute nothing. */
  rows: NightshiftRow[];
  /** Morning pages opened, by project id (the Nightshift `read` map). */
  read: Record<string, string[]>;
  stamp: BuildStamp | null;
  /** The stamp last seen by this window, or null on a first run. */
  seenStamp: string | null;
  dismissed: string[];
  /** The newest Claude Code version check (backlog 182); a notice while it
   *  offers an update. */
  cli?: CliStatus | null;
  /** The Anthropic ids the provider engine's picker lists, for naming a
   *  new model it lacks. */
  curated?: string[];
  /** Item 758's canary: each alarm is a notice until dismissed (a bundle
   *  alarm comes back while the CLI still lacks the strings). */
  canary?: FlatAlarm[];
}

/** A file in a dream commit that is the project's always-loaded
 *  `AGENTS.md` (backlog 344) — the row that gets *Open in editor*. */
export function isInstructionsFile(c: DreamCommit, path: string): boolean {
  return c.project !== null && path === "AGENTS.md";
}

/** "Claude Code's memory changed: 2 notes in nightshift-code" (item 751). */
export function memoryNoticeTitle(m: MemoryCommit): string {
  const n = m.files.length;
  const where = m.places.length > 0 ? ` in ${m.places.join(", ")}` : "";
  return `Claude Code's memory changed: ${n} note${n === 1 ? "" : "s"}${where}`;
}

/** A memory file's path without the CLI's folder name (`-Users-…/x.md` →
 *  `x.md`): the folder is already in the title. */
export function memoryFileName(path: string): string {
  const i = path.indexOf("/");
  return i >= 0 ? path.slice(i + 1) : path;
}

export function proposalNoticeId(p: ProposalNotice): string {
  return `proposal:${p.project?.id ?? "user"}:${p.entry.id}`;
}

/**
 * Build the panel's list from its sources, newest first within a kind and
 * the kinds in `KIND_ORDER`. A dismissed id is left out; a blocker notice's
 * id carries the open count, so a dismissed "3 open" comes back as "4 open"
 * when one more is raised, and a morning page's id its file name, so a new
 * page is a new notice. The release notice exists only when a stamp is
 * known and differs from the one seen — a first run seen nothing and says
 * nothing.
 */
export function buildNotices(s: NoticeSources): Notice[] {
  const dismissed = new Set(s.dismissed);
  const out: Notice[] = [];
  for (const p of s.proposals) {
    const who = p.project ? `${p.project.name}'s instructions` : "your memory";
    out.push({
      kind: "proposal",
      id: proposalNoticeId(p),
      title: `A change to ${who}`,
      // Kept for review by the dream's screen (blocker 1404): say why first.
      detail: p.entry.proposal.screened
        ? `Kept for your review: ${p.entry.proposal.screened.why}. ${p.entry.proposal.why}`
        : p.entry.proposal.why,
      at: p.entry.proposal.at,
      project: p.project,
      proposal: p,
    });
  }
  for (const c of s.commits) {
    const where = c.project ? `${c.project.name}'s memory` : "the vault";
    // A project's AGENTS.md rides in the dream's commit since backlog 344;
    // it is the instructions, not a note.
    const instructions = c.files.some((f) => isInstructionsFile(c, f.path));
    const n = c.files.length - (instructions ? 1 : 0);
    const notes = n > 0 ? `${n} note${n === 1 ? "" : "s"} in ${where}` : "";
    const both = c.project && instructions ? `${c.project.name}'s instructions` : "";
    out.push({
      kind: "dream",
      id: `dream:${c.hash}`,
      title: `A dream changed ${[both, notes].filter(Boolean).join(" and ") || `0 notes in ${where}`}`,
      detail: c.files.map((f) => f.path).join(", "),
      at: c.at,
      project: c.project,
      commit: c,
    });
  }
  for (const a of s.applied ?? []) {
    out.push({
      kind: "dream",
      id: `applied:${a.project?.id ?? "user"}:${a.entry.id}`,
      title: a.project ? `A dream changed ${a.project.name}'s instructions` : "A dream changed your memory (AGENTS.md)",
      detail: a.entry.proposal.why,
      at: a.entry.proposal.applied?.at ?? a.entry.proposal.at,
      project: a.project,
      applied: a,
    });
  }
  for (const m of s.memory ?? []) {
    const n = m.files.length;
    out.push({
      kind: "memory",
      id: `memory:${m.hash}`,
      title: memoryNoticeTitle(m),
      detail: m.files.map((f) => memoryFileName(f.path)).join(", ") || `${n} files`,
      at: m.at,
      project: null,
      memory: m,
    });
  }
  for (const r of s.rows) {
    const info = r.nightshift;
    if (!info) continue;
    const ref = { id: r.id, name: r.name };
    if (info.newest_morning && !(s.read[r.id] ?? []).includes(info.newest_morning)) {
      out.push({
        kind: "morning",
        id: `morning:${r.id}:${info.newest_morning}`,
        title: `A morning page to read in ${r.name}`,
        detail: info.newest_morning,
        at: null,
        project: ref,
      });
    }
    if (info.open_blockers > 0) {
      out.push({
        kind: "blocker",
        id: `blocker:${r.id}:${info.open_blockers}`,
        title: `${info.open_blockers} blocker${info.open_blockers === 1 ? "" : "s"} open in ${r.name}`,
        detail: "Nightshift is waiting on an answer",
        at: null,
        project: ref,
      });
    }
  }
  if (s.stamp?.exe_modified && s.seenStamp && s.stamp.exe_modified !== s.seenStamp) {
    out.push({
      kind: "release",
      id: `release:${s.stamp.exe_modified}`,
      // Item 832: the build number the roll baked in ("dev" without one), not the crate version.
      title: `A release was installed (${buildLabel()})`,
      detail: `built ${s.stamp.exe_modified.slice(0, 16).replace("T", " ")}`,
      at: s.stamp.exe_modified,
      project: null,
    });
  }
  if (s.cli && offersUpdate(s.cli)) {
    out.push({
      kind: "cli",
      id: cliNoticeId(s.cli),
      title: cliNoticeTitle(s.cli),
      detail: cliNoticeDetail(s.cli, s.curated ?? []),
      at: s.cli.checked_at,
      project: null,
      cli: s.cli,
    });
  }
  for (const a of s.canary ?? []) {
    out.push({
      kind: "canary",
      id: `canary:${a.id}`,
      title: a.title,
      detail: a.detail,
      at: new Date(a.at_ms).toISOString(),
      project: null,
      canary: a,
    });
  }
  const rank = new Map(KIND_ORDER.map((k, i) => [k, i]));
  return out
    .filter((n) => !dismissed.has(n.id))
    .sort((a, b) => (rank.get(a.kind) ?? 9) - (rank.get(b.kind) ?? 9) || (b.at ?? "").localeCompare(a.at ?? ""));
}

/** How many of each kind, for the panel's headings and the bell's count. */
export function countsOf(notices: Notice[]): Record<NoticeKind, number> {
  const c: Record<NoticeKind, number> = { canary: 0, proposal: 0, dream: 0, memory: 0, morning: 0, blocker: 0, release: 0, cli: 0 };
  for (const n of notices) c[n.kind]++;
  return c;
}

export function loadDismissed(): string[] {
  try {
    const raw = localStorage.getItem(DISMISSED_KEY);
    const v = raw ? (JSON.parse(raw) as unknown) : [];
    return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
  } catch {
    return [];
  }
}

/** Keep the set from growing without bound: a dismissed id for a thing that
 *  no longer exists (a proposal applied, a page read) is dropped once the
 *  list is over `cap` — the newest kept, since the ids are appended in order. */
export function saveDismissed(ids: string[], cap = 500): void {
  try {
    localStorage.setItem(DISMISSED_KEY, JSON.stringify(ids.slice(-cap)));
  } catch {
    // best-effort
  }
}

export function loadSeenStamp(): string | null {
  try {
    return localStorage.getItem(BUILD_KEY);
  } catch {
    return null;
  }
}

export function saveSeenStamp(stamp: string): void {
  try {
    localStorage.setItem(BUILD_KEY, stamp);
  } catch {
    // best-effort
  }
}

// ---- the bell as a daily digest (item 969, 911 D) ----

/**
 * The bell's list since item 969: what the automation did is a log, not a
 * to-do, so it is grouped — one row per day (dream commits and writes,
 * Claude Code's memory changes, morning pages, a release installed), each
 * opening to the per-notice rows with their diffs and Revert. Days older
 * than `DIGEST_DAYS` drop off (the history stays in Notes and git). The bell
 * wears no number, only a dot while a row is new (not in the seen set);
 * "Mark all seen" clears it. What asks him to decide — proposals, held
 * blockers — is not listed here: it is counted in Needs you (item 968).
 * Item 758's canary and a newer Claude Code stay rows of their own: each is
 * one row at most and carries its own action.
 */
export const CENTRE_SEEN_KEY = "nightloom.centre.seen";
export const DIGEST_DAYS = 7;
/** The kinds a day's row gathers. */
export const DIGEST_KINDS: readonly NoticeKind[] = ["dream", "memory", "morning", "release"];
/** The kinds listed one row each, above the days. */
export const ALONE_KINDS: readonly NoticeKind[] = ["canary", "cli"];

export interface DigestDay {
  /** Local `YYYY-MM-DD`. */
  key: string;
  /** "Today", "Yesterday", "Mon, Nov 23". */
  label: string;
  /** "A dream changed 23 notes in nightshift-code, Nightloom and 4 more · …". */
  summary: string;
  notices: Notice[];
  /** Ids not yet seen. */
  fresh: number;
}

export interface BellList {
  alone: Notice[];
  days: DigestDay[];
  /** Any row not yet seen: the bell's dot. */
  fresh: boolean;
  /** Every id listed, for "Mark all seen". */
  ids: string[];
}

function dayKey(d: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

/** The day a notice belongs to: its time's local day, today for one with none (an unread morning page). */
export function noticeDay(n: Notice, now: Date): string {
  const t = n.at ? new Date(n.at) : null;
  return dayKey(t && !Number.isNaN(t.getTime()) ? t : now);
}

function dayLabel(key: string, now: Date): string {
  const today = dayKey(now);
  const y = new Date(now);
  y.setDate(y.getDate() - 1);
  if (key === today) return "Today";
  if (key === dayKey(y)) return "Yesterday";
  const [yy, mm, dd] = key.split("-").map(Number);
  return new Date(yy, mm - 1, dd).toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" });
}

function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** "nightshift-code", "nightshift-code and Nightloom", "nightshift-code, Nightloom and 4 more". */
export function placesWords(names: readonly string[]): string {
  if (names.length <= 2) return names.join(" and ");
  return `${names[0]}, ${names[1]} and ${names.length - 2} more`;
}

/** One day's line: every kind it holds, in a few words each. */
export function daySummary(ns: readonly Notice[]): string {
  const parts: string[] = [];
  let notes = 0;
  let instructions = 0;
  const places: string[] = [];
  const place = (name: string) => {
    if (!places.includes(name)) places.push(name);
  };
  for (const n of ns) {
    if (n.kind !== "dream") continue;
    if (n.commit) {
      const c = n.commit;
      const instr = c.files.some((f) => isInstructionsFile(c, f.path));
      notes += c.files.length - (instr ? 1 : 0);
      if (instr) instructions++;
      place(c.project ? c.project.name : "the vault");
    } else if (n.applied) {
      instructions++;
      place(n.applied.project ? n.applied.project.name : "your memory");
    }
  }
  if (notes || instructions) {
    const what = [notes ? plural(notes, "note") : "", instructions ? plural(instructions, "instructions file") : ""].filter(Boolean).join(" and ");
    parts.push(`Dreams changed ${what} in ${placesWords(places)}`);
  }
  const mem = ns.filter((n) => n.kind === "memory");
  if (mem.length) {
    const files = mem.reduce((a, n) => a + (n.memory?.files.length ?? 0), 0);
    parts.push(`Claude Code's memory changed ${mem.length === 1 ? "once" : `${mem.length} times`}${files ? ` (${plural(files, "note")})` : ""}`);
  }
  const pages = ns.filter((n) => n.kind === "morning");
  if (pages.length) parts.push(pages.length === 1 ? `A morning page to read in ${pages[0].project?.name ?? "a project"}` : `${pages.length} morning pages to read`);
  if (ns.some((n) => n.kind === "release")) parts.push("A release was installed");
  return parts.join(" · ");
}

/**
 * The bell's rows from the notices (`buildNotices`'s list) and the seen set:
 * the alone rows, then one row per day, newest first, days older than
 * `days` dropped. Proposals and blockers are left out (Needs you lists them).
 */
export function bellList(notices: readonly Notice[], seen: readonly string[], now: Date, days = DIGEST_DAYS): BellList {
  const seenSet = new Set(seen);
  const oldest = new Date(now);
  oldest.setDate(oldest.getDate() - (days - 1));
  const floor = dayKey(oldest);
  const alone = notices.filter((n) => ALONE_KINDS.includes(n.kind));
  const byDay = new Map<string, Notice[]>();
  for (const n of notices) {
    if (!DIGEST_KINDS.includes(n.kind)) continue;
    const k = noticeDay(n, now);
    if (k < floor) continue;
    byDay.set(k, [...(byDay.get(k) ?? []), n]);
  }
  const out: DigestDay[] = [...byDay.entries()]
    .sort((a, b) => b[0].localeCompare(a[0]))
    .map(([key, ns]) => {
      const sorted = [...ns].sort((a, b) => (b.at ?? "").localeCompare(a.at ?? ""));
      return { key, label: dayLabel(key, now), summary: daySummary(sorted), notices: sorted, fresh: sorted.filter((n) => !seenSet.has(n.id)).length };
    });
  const ids = [...alone.map((n) => n.id), ...out.flatMap((d) => d.notices.map((n) => n.id))];
  return { alone, days: out, fresh: ids.some((id) => !seenSet.has(id)), ids };
}

export function loadCentreSeen(): string[] {
  try {
    const raw = localStorage.getItem(CENTRE_SEEN_KEY);
    const v = raw ? (JSON.parse(raw) as unknown) : [];
    return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
  } catch {
    return [];
  }
}

/** Bounded like the dismissed set: the newest `cap` ids kept. */
export function saveCentreSeen(ids: readonly string[], cap = 1000): void {
  try {
    localStorage.setItem(CENTRE_SEEN_KEY, JSON.stringify(ids.slice(-cap)));
  } catch {
    // best-effort
  }
}

/** The seen set with `ids` added (each once, in order). */
export function withSeen(seen: readonly string[], ids: readonly string[]): string[] {
  const have = new Set(seen);
  return [...seen, ...ids.filter((id) => !have.has(id) && (have.add(id), true))];
}

/**
 * Item 1075: whether a canary notice (item 758) toasts now. Once per notice ever — the ids already toasted are
 * kept across relaunches (`loadCanaryToasted`), where they were kept per window until now, so the Nov 27
 * "Claude Code 2.1.332 may no longer honour the 758 switch" toasted again after every relaunch — and never for
 * a notice logged more than a day ago (a stale one stays in the bell, quietly). A bundle notice is stamped at
 * the check, so it is always fresh the first time.
 */
export const CANARY_TOAST_WITHIN_MS = 24 * 60 * 60 * 1000;
export function canaryToastsNow(n: { id: string; at: string | null }, toasted: ReadonlySet<string>, now: number): boolean {
  if (toasted.has(n.id)) return false;
  const at = n.at ? Date.parse(n.at) : NaN;
  return !Number.isFinite(at) || now - at <= CANARY_TOAST_WITHIN_MS;
}
const CANARY_TOASTED_KEY = "nightloom.canaryToasted";
export function loadCanaryToasted(): Set<string> {
  try {
    const raw = JSON.parse(localStorage.getItem(CANARY_TOASTED_KEY) ?? "[]");
    return new Set(Array.isArray(raw) ? raw.filter((x): x is string => typeof x === "string") : []);
  } catch {
    return new Set();
  }
}
export function saveCanaryToasted(ids: ReadonlySet<string>): void {
  try {
    // The newest 200 are plenty: one id per CLI version and kind.
    localStorage.setItem(CANARY_TOASTED_KEY, JSON.stringify([...ids].slice(-200)));
  } catch {
    /* private mode or full: kept for this run only */
  }
}
