/**
 * Item 1063: the pure half of automatic compaction's front end — the words, and which compaction
 * Undo is offered on. No state and no Tauri here, so the phone page and the tests read it too.
 * The window's glue (the event listener, the reloads, the per-chat switch) is `autoCompact.svelte.ts`.
 */
import { handOffLine, handOffsOf, kTokens, type HandOff } from "./home";
import type { SessionEvent } from "./types";
import { swapAtSendToast, swapDoneToast } from "./busySwap";

export type CompactTriggerWord = "click" | "auto-cold" | "fly";

/** A `claude-compact` payload's trigger; an older payload without one was his click. */
export function triggerOf(t: unknown): CompactTriggerWord {
  return t === "auto-cold" || t === "fly" ? t : "click";
}

/** What the window does on a `claude-compact` event: reload the chat if it is on screen, and say one toast.
 *  Only an automatic compaction that finished does anything here — his click has its own toast and reload
 *  (`compactNow`), and a failed automatic one changed nothing, so it says nothing (Rust logs it). */
export function autoCompactNotice(
  stage: string,
  trigger: unknown,
  chatTitle: string | null = null,
  atSend = false,
  /** Item 1362: the event's sentence (an `after-reply` failure says why). */
  message: string | null = null,
): { reload: boolean; toast: string; undo?: boolean } | null {
  // Item 1355: his send swapped the summary in — the toast carries Undo for that turn (`undo`).
  if (trigger === "busy-stretch" && atSend)
    return stage === "done" ? { reload: true, toast: swapAtSendToast(chatTitle === null ? null : shortTitle(chatTitle)), undo: true } : null;
  // Item 1271: his "Continue from summary" (on the Mac or the phone) — the chat is re-read wherever it is drawn.
  if (trigger === "busy-stretch") return stage === "done" ? { reload: true, toast: swapDoneToast(chatTitle === null ? null : shortTitle(chatTitle)) } : null;
  // Item 1362: his Compact armed while a reply ran went (or did not) once the chat was idle — his click gave no
  // outcome then, so this says it. A cancel he made has its own toast; `waiting` says nothing.
  if (trigger === "after-reply") {
    const name = chatTitle === null ? "" : `“${shortTitle(chatTitle)}” `;
    if (stage === "done") return { reload: true, toast: `${name}compacted after the reply ended — the next message starts from the summary` };
    // A send that won the race at the turn's end fails that try only — Rust waits again (and says so if it gives up).
    const raced = !!message && (message.startsWith("A reply is running in this chat") || message.startsWith("A message went in while compacting"));
    if (stage === "failed" && message && !message.includes("you cancelled") && !raced) return { reload: false, toast: `${name}compact after the reply did not happen: ${message}` };
    return null;
  }
  const t = triggerOf(trigger);
  if (t === "click" || stage !== "done") return null;
  return { reload: true, toast: autoCompactToast(t, chatTitle) };
}

/** Undo sits on a compaction's divider only while it is the live one (the chat lives on it). */
export function undoOffered(d: Pick<HandOff, "index" | "reason" | "undone">, liveIndex: number | null | undefined): boolean {
  return d.reason === "compact" && !d.undone && liveIndex != null && liveIndex === d.index;
}

/** The live compaction of a log, read as `activeCompact` reads it: the newest hand-off when it is a
 *  compaction no Undo took back; an undone one passes the question to the hand-off before it. */
export function liveCompaction(events: readonly SessionEvent[]): HandOff | null {
  const hs = handOffsOf(events);
  for (let i = hs.length - 1; i >= 0; i--) {
    const h = hs[i];
    if (h.reason !== "compact") return null;
    if (!h.undone) return h;
  }
  return null;
}

/** Item 1252: the service's own characters per token for a seed (`SEED_CHARS_PER_TOKEN` in
 *  compact_telemetry.rs, the Compact price's next-send estimate); it runs high, offsetting the
 *  system prompt the seed leaves out. */
export const SEED_CHARS_PER_TOKEN = 3;

/** Item 1252: what the next request carries while the chat sits on its live compaction with no
 *  measured reply since — the seed's size, an estimate; null when no compaction is live. Callers ask
 *  only once no reply after the compaction reported usage (the first one's real figure wins). */
export function seedTokens(events: readonly SessionEvent[]): number | null {
  const h = liveCompaction(events);
  return h ? Math.ceil(h.brief.length / SEED_CHARS_PER_TOKEN) : null;
}

/** Item 1113: the chat lives on a compaction it has had no reply since — its next request carries the
 *  ledger, so no hand-off card is due in it whatever the full chat's last reading said. */
export function freshlyCompacted(events: readonly SessionEvent[]): boolean {
  const h = liveCompaction(events);
  if (!h) return false;
  for (let i = h.index + 1; i < events.length; i++) if (events[i].event === "assistant_message") return false;
  return true;
}

/** The phone's notice for the live compaction: its divider line, or null when none is live. */
export function liveCompactLine(events: readonly SessionEvent[]): string | null {
  const h = liveCompaction(events);
  return h ? handOffLine(h) : null;
}

/**
 * Where Undo of the live compaction goes (vet 2026-12-02, row 17 i): the full chat, or — when the live
 * one is a second compaction — the earlier compaction's session, which is live again after it (its
 * divider then carries Undo). Null when no compaction is live.
 */
export function undoGoesTo(events: readonly SessionEvent[] | null | undefined): "full" | "earlier" | null {
  if (!events) return null;
  const live = liveCompaction(events);
  if (!live) return null;
  const e = events[live.index];
  const from = e?.event === "hand_off" ? e.compact?.from_session : undefined;
  if (!from) return "full";
  const after: SessionEvent[] = [...events, { event: "agent_session", agent: "claude-code", id: from, at: "" }];
  return liveCompaction(after) ? "earlier" : "full";
}

/** The toast after an Undo, from where it went (`undoGoesTo`, read before it); `host` names the Mac on the phone. */
export function undoneToast(goesTo: "full" | "earlier" | null, host?: string): string {
  const on = host ? ` on ${host}` : "";
  if (goesTo === "earlier") return `Back on the earlier compaction${on} — its divider has Undo for the full chat`;
  return host ? `Back on the full chat${on}` : "Back on the full chat — the next message resumes its session";
}

/** The Undo button's tooltip on the divider: two short lines. */
export function undoTip(busy: boolean, earlier = false): string {
  if (busy) return "A reply is running.\nUndo when it ends.";
  return earlier ? "Back to the earlier compaction\nIts own Undo goes to the full chat" : "Back to the full chat's session\nThe summary and record stay on disk";
}

/** The rail's Undo button: the full chat, or the earlier compaction under a second one. */
export function undoLabel(earlier: boolean): string {
  return earlier ? "Continue from the earlier compaction instead" : "Continue from the full chat instead";
}

/** What Rust says the floors are (`auto_compact_default`): the default (Opus, unknown models), Fable's, and whether Sonnet is never compacted. */
export interface Floors {
  floor?: number | null;
  fable?: number | null;
  sonnetNever?: boolean | null;
}

/** A chat's floor: tokens, or "never" (Sonnet: only his Compact click). Mirrors `auto_compact::floor_for` in Rust. */
export type ChatFloor = number | "never" | null;

/** The floor for the model a chat's last reply ran on, from Rust's figures; null while Rust has not said. */
export function floorForModel(model: string | null | undefined, f: Floors): ChatFloor {
  const m = (model ?? "").trim().toLowerCase();
  if (m.startsWith("claude-sonnet-") && f.sonnetNever === true) return "never";
  if (m.startsWith("claude-fable-") && f.fable != null) return f.fable;
  return f.floor ?? null;
}

/** The floor in words (200000 → "200k"); "175k", the built-in floor, when Rust has not said. */
export function floorWords(floor: number | null | undefined): string {
  return floor != null && Number.isFinite(floor) && floor > 0 ? kTokens(floor) : "175k";
}

/**
 * The Settings switch's sub-line, the floors from Rust (vet row 17 ii: not "Undo any time" — the full chat's
 * cache has the 5 minutes left at the compaction, after which an Undo re-sends it cold, and turns sent on
 * the ledger are not in the full chat). The floor is per model (1064): Fable's and Sonnet's follow the default's.
 */
export function autoCompactSubline(floor: number | null | undefined, f: Floors = {}): string {
  const extra: string[] = [];
  if (f.fable != null && f.fable !== (floor ?? 175_000)) extra.push(`Fable over ${floorWords(f.fable)}`);
  if (f.sonnetNever === true) extra.push("Sonnet never");
  const per = extra.length ? ` (${extra.join(", ")})` : "";
  return `Claude Code chats over ${floorWords(floor)}${per}, 5 min before their cache goes cold · Undo on the divider keeps the cache for those 5 min; turns sent since stay out`;
}

/** The size clause for a chat's floor: "over 200k"; "never" for a Sonnet chat. */
function overWords(floor: ChatFloor | undefined): string {
  return floor === "never" ? "never auto-compacts; Compact still works" : `over ${floorWords(floor)}`;
}

export const AUTO_COMPACT_LABEL = "Compact idle chats automatically";
export const NEVER_LABEL = "Never auto-compact this chat";

/** The per-chat toggle's tooltip: two short lines. `on` is the Settings switch (vet row 17 iii: off compacts nothing). */
export function neverTip(never: boolean | null, floor?: ChatFloor, on: boolean | null = true): string {
  if (never === null) return "Reading this chat's choice…\nThe Settings default applies";
  if (never) return "Off for this chat\nIt is never compacted while idle";
  if (on === false) return "Follows Settings, which is off\nNot compacted while idle";
  if (floor === "never") return "This model never auto-compacts\nCompact still works";
  return `Follows Settings (${overWords(floor)})\nCompacted just before its cache goes cold`;
}

/**
 * Item 1277 (his "we're already done with handoff"): the context dial's row where "Hand-off line" stood — the
 * chat's compaction state, the words `neverTip` says at length. An aside has none (`null`): it never hands off.
 */
export function compactLine(never: boolean | null, floor?: ChatFloor, on: boolean | null = true): string {
  if (never === true) return "never (this chat)";
  if (on === false) return "off in Settings";
  if (floor === "never") return "on Compact only";
  return `${overWords(floor)}, when cold`;
}

/** Item 1265g: a pinned aside (its own saved Claude Code session) compacts by itself as a chat does — the same
 *  floor, the same "when cold" — so its column shows the Compaction row; any other aside has none. */
export function asideCompacts(aside: { cli?: { session?: string | null } | null } | null | undefined): boolean {
  return !!aside?.cli?.session;
}

/** Item 1265g: the model an aside's floor is read for — its newest answer's, else its pick, else the chat's. */
export function asideFloorModel(
  aside: { model?: string | null; turns?: readonly { model?: string | null }[] } | null | undefined,
  chatModel: string | null | undefined,
): string | null {
  const answered = [...(aside?.turns ?? [])].reverse().find((t) => !!t.model)?.model;
  return answered ?? aside?.model ?? chatModel ?? null;
}

/** Item 1265g: what the window says when the clock compacted a pinned aside (`aside-compact`, done only — a
 *  failed one changed nothing and Rust logs it). `title` is the aside's first words. */
export function asideCompactToast(stage: string, title: string | null | undefined, trigger?: string | null, atSend = false): string | null {
  if (stage !== "done") return null;
  const name = shortTitle(title);
  // Item 1355: his question swapped the summary in.
  if (trigger === "busy-stretch" && atSend) return `The aside "${name === "a chat" ? "untitled" : name}": your question went out on a summary — Undo goes back to its full session`;
  // Item 1271: his "Continue from summary" on a pinned aside.
  if (trigger === "busy-stretch") return `The aside "${name === "a chat" ? "untitled" : name}" continues from a summary from its next message`;
  return `Compacted the aside "${name === "a chat" ? "untitled" : name}" before its cache went cold — its next message starts from a summary`;
}

/** Item 1265g: what his Undo on an aside's compaction did (`aside_compact_undo`'s answer). */
export function asideUndoToast(undone: string): string {
  if (undone === "dropped") return "Undone — the aside continues its full session";
  // Review of 1265g: Undo pressed while the message that took the summary still runs.
  if (undone === "while-running")
    return "Undone — the message running now started from the summary; the aside's next message goes back to its full session";
  return "Undone — the aside's next message goes back to its full session";
}

/** Item 1277: the dial's tick — the chat's compaction floor over the window; null when none applies. */
export function compactMark(never: boolean | null, floor: ChatFloor | undefined, on: boolean | null, limit: number | null): number | null {
  if (never === true || on === false || !limit || typeof floor !== "number" || floor <= 0) return null;
  return Math.min(floor / limit, 1);
}

/** The phone row's sub-line for "Never auto-compact this chat"; `on` is the Mac's Settings switch. */
export function neverSub(never: boolean | null | undefined, floor?: ChatFloor, on: boolean | null = true): string {
  if (never == null) return "Reading this chat's choice…";
  if (never) return "On — this chat is never compacted while idle";
  if (on === false) return "Off — the Mac's Settings has automatic compaction off";
  if (floor === "never") return "Off — this model never auto-compacts; Compact still works";
  return `Off — compacted just before its cache goes cold, ${overWords(floor)}`;
}

/** A chat's title for a toast, cut to `max` characters with an ellipsis. */
export function shortTitle(title: string | null | undefined, max = 40): string {
  const t = (title ?? "").replace(/\s+/g, " ").trim();
  if (!t) return "a chat";
  return t.length > max ? `${t.slice(0, max - 1).trimEnd()}…` : t;
}

/** The toast for an automatic compaction: the open chat's says where Undo is; another chat's names it. */
export function autoCompactToast(trigger: unknown, chatTitle: string | null): string {
  const why = triggerOf(trigger) === "fly" ? "while your Mac was closed" : "while idle";
  if (chatTitle === null) return `Compacted automatically ${why} — Undo is on the divider`;
  return `“${shortTitle(chatTitle)}” compacted automatically ${why} — Undo is on its divider`;
}

/**
 * Item 1063 follow-up: the chats with a message of his that will be sent later in that chat — auto-compact
 * holds back for them (the message would otherwise land on a freshly compacted chat he never saw).
 * - `drafts`: a composer's queue (messages sent mid-turn, `drafts.svelte.ts`; `state/queue.svelte.ts` only
 *   moves rows of that same queue), keyed by chat id;
 * - `scheduled`: a scheduled send (`scheduled.svelte.ts`), keyed by chat id;
 * - `resumes`: a waiting resume (`state/resumes.svelte.ts`: the usage limit's, or one the chat asked for).
 * Keys that are not a chat's id are skipped: a pending new chat (`new…`, no session yet) and an aside's
 * composer (`aside:…`, which talks to its own model call, not the chat's session). Sorted, no repeats.
 */
export function waitingChats(
  drafts: Readonly<Record<string, { queue?: readonly unknown[] } | undefined>>,
  scheduled: Readonly<Record<string, unknown>>,
  resumes: Readonly<Record<string, { chat?: string | null } | undefined>>,
): string[] {
  const isChat = (k: string) => !!k && k !== "new" && !k.startsWith("new:") && !k.startsWith("aside:");
  const out = new Set<string>();
  for (const [k, d] of Object.entries(drafts)) if (isChat(k) && (d?.queue?.length ?? 0) > 0) out.add(k);
  for (const [k, s] of Object.entries(scheduled)) if (isChat(k) && s) out.add(k);
  for (const [k, r] of Object.entries(resumes)) {
    const c = r?.chat || k;
    if (r && isChat(c)) out.add(c);
  }
  return [...out].sort();
}
