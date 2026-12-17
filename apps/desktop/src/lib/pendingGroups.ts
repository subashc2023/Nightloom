/**
 * Item 1339 (2026-12-16): the pending-changes strip, grouped per source and
 * saying why the changes wait. His words: "There's like different chats.
 * For some reason, there's eight of them ... So I don't know if this is like
 * delayed from other chats" and "It also looks very ugly". Pure, so the Mac
 * strip (`PendingChanges.svelte`) and the phone's (`PendingPhone.svelte`)
 * group and word them alike.
 */
import { relativeTime } from "./time";

/** A pending row as both strips get it (the Mac's `PendingRow`; Away's rows lack the 1339 fields). */
export interface GroupableRow {
  kind: "own" | "shared";
  recipient: string;
  id: string;
  from: string;
  path: string;
  label?: string;
  source?: string;
  at?: number;
}

/** One source's pending changes: a chat (or its asides), or one aside of this chat. */
export interface PendingGroup<R extends GroupableRow = GroupableRow> {
  key: string;
  kind: "own" | "shared";
  /** "BlueDot", "aside of BlueDot", "a deleted chat", `aside "question…"`. */
  label: string;
  /** Its newest change (ms epoch); null when the host did not say. */
  at: number | null;
  /** The chat it came from (a chat's own turns and its asides are one chat). */
  chat: string;
  rows: R[];
}

/** A row's strip name: its label, else (a server before 1339) the model's words unquoted. */
export function rowLabel(r: GroupableRow): string {
  if (r.label) return r.label;
  const m = /^(an aside of )?chat "(.*)"$/.exec(r.from);
  return m ? `${m[1] ? "aside of " : ""}${m[2]}` : r.from;
}

/** The rows grouped per source, in the order their first rows came (oldest first). */
export function groupRows<R extends GroupableRow>(rows: readonly R[]): PendingGroup<R>[] {
  const out = new Map<string, PendingGroup<R>>();
  for (const r of rows) {
    const label = rowLabel(r);
    const key = r.kind === "own" ? `own|${r.source ?? r.id}` : `shared|${r.source ?? label}`;
    const g = out.get(key);
    const at = typeof r.at === "number" ? r.at : null;
    const chat = r.kind === "own" ? "" : (r.source?.replace(/:aside$/, "") ?? label.replace(/^aside of /, ""));
    if (!g) out.set(key, { key, kind: r.kind, label, at, chat, rows: [r] });
    else {
      g.rows.push(r);
      if (at !== null && (g.at === null || at > g.at)) g.at = at;
    }
  }
  return [...out.values()];
}

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** "3 files · 2h ago" — a group's line after its name. */
export function groupMeta(g: PendingGroup, now: number): string {
  const files = plural(g.rows.length, "file");
  if (g.at === null) return files;
  const when = relativeTime(new Date(g.at).toISOString(), now);
  return when ? `${files} · ${when}` : files;
}

/**
 * The folded chip's words: how many, from whom, and why they wait —
 * "8 changes from 2 other chats since this chat's last message". `aside`:
 * an aside thread's box (its next question). `firstMessage`: the chat has
 * sent nothing yet, so they wait for its first.
 */
export function chipWords(groups: readonly PendingGroup[], opts: { aside?: boolean; firstMessage?: boolean } = {}): string {
  const changes = groups.reduce((n, g) => n + g.rows.length, 0);
  const chats = new Set(groups.filter((g) => g.kind === "shared").map((g) => g.chat)).size;
  const asides = groups.filter((g) => g.kind === "own").length;
  const from = [chats ? plural(chats, "other chat") : "", asides ? plural(asides, "aside") : ""].filter(Boolean).join(" and ");
  const why = opts.aside
    ? "since this thread's last question"
    : opts.firstMessage
      ? "waiting for this chat's first message"
      : "since this chat's last message";
  return `${plural(changes, "change")}${from ? ` from ${from}` : ""} ${why}`;
}
