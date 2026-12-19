/**
 * Item 1228: every aside of a chat reaches the phone, the Mac's own too —
 * not only the ones the phone asked (`runAsideOp`). Each exchange the Mac
 * runs (`runAside`) says when it starts (`{kind: "start", chat, thread,
 * seq, question}`) and how it ended (the `done` / `error` the phone's own
 * asides already get), on the relayed `aside-event` stream; its deltas,
 * calls and cards already go to the phone for every aside.
 */
import { emit } from "@tauri-apps/api/event";
import { storeSegs } from "./asides";
import type { Segment } from "./state.svelte";
import type { HelperRun } from "./helperSpend";
import type { StoppedAgent } from "./types";
import type { LimitPause } from "./limit";

/** The part of an exchange these read. */
export interface PhoneAsideTurn {
  seq: number;
  question: string;
  partial: string;
  answer: string | null;
  error: string | null;
  cancelled: boolean;
  segments?: Segment[];
  /** Item 1297c: the answer's figures, for the phone's reply line and context dial (all absent while asking). */
  model?: string | null;
  usage?: { input_tokens: number; output_tokens: number; cache_read_tokens?: number };
  added?: number;
  context?: number;
  helpers?: HelperRun[];
  /** Item 1297c: the usage limit stopped it — the phone draws the chat's limit card, with Continue. */
  limit?: LimitPause;
  /** Item 1320: its stream ended before its result, and why (item 1297d's) — the phone's "cut off · <why>". */
  cutOff?: string;
}

/** Item 1297c: what the phone's aside reads of an answer beside its words — model, tokens, its own cost, the
 *  thread's context, its helpers (none of them while asking, nor on a turn that had none). */
export interface PhoneAsideFigures {
  model?: string;
  usage?: { input_tokens: number; output_tokens: number; cache_read_tokens?: number };
  added?: number;
  context?: number;
  helpers?: HelperRun[];
}

/** The limit pause as the phone reads it (`/api/state`'s `limit_pause` shape, Unix seconds). */
export interface PhoneAsideLimit {
  chat: string | null;
  resets_at: number | null;
  window: string | null;
  text: string;
  /** Set while the Mac holds a continue for the reset (its thread's entry, item 1287). */
  resume_at: number | null;
  /** Item 1294c: when the limit stopped it — the phone's ring fills from the real pause. */
  paused_at: number | null;
  /** Item 1294c: the subagents it stopped (their spawning calls), as the chat's pause names them. */
  subagents: string[];
  /** Item 1294c: those children with their agent ids — the phone's card shows the exact message Continue sends. */
  agents: StoppedAgent[];
  /** Item 1363: a continue-later whose time a later reply moved — the time it said before. Absent: never moved. */
  moved_from?: number;
}

export function phoneAsideFigures(t: Pick<PhoneAsideTurn, "model" | "usage" | "added" | "context" | "helpers"> | null): PhoneAsideFigures {
  if (!t) return {};
  return {
    ...(t.model ? { model: t.model } : {}),
    ...(t.usage ? { usage: t.usage } : {}),
    ...(typeof t.added === "number" && Number.isFinite(t.added) ? { added: t.added } : {}),
    ...(typeof t.context === "number" && t.context > 0 ? { context: t.context } : {}),
    ...(t.helpers && t.helpers.length > 0 ? { helpers: t.helpers } : {}),
  };
}

const secs = (ms: number | null | undefined): number | null => (ms == null ? null : Math.floor(ms / 1000));

/** `resumeAt`: when the Mac's own entry continues the thread (ms), if it holds one. */
export function phoneAsideLimit(p: LimitPause, resumeAt: number | null = null): PhoneAsideLimit {
  return { chat: p.session, resets_at: secs(p.resetsAtMs), window: p.window, text: p.text, resume_at: secs(resumeAt), paused_at: secs(p.hitAtMs), subagents: p.subagents, agents: p.agents, ...(p.movedFromMs != null ? { moved_from: secs(p.movedFromMs) as number } : {}) };
}

export interface PhoneAsideStart {
  kind: "start";
  chat: string;
  thread: number;
  seq: number;
  question: string;
  /** Item 1297a (from the 1297c phone report): the model the aside asks with, for the phone's live head while it
   *  answers — absent when unknown (the phone then reads the chat's). */
  model?: string;
}

export type PhoneAsideEnd =
  | ({ kind: "done"; chat: string; thread: number; seq: number; answer: string; is_error: false; cost_usd: null; segs?: unknown[]; limit?: PhoneAsideLimit; cut_off?: string } & PhoneAsideFigures)
  | ({ kind: "error"; chat: string; thread: number; seq: number; error: string; answer: string; cancelled: boolean; segs?: unknown[]; limit?: PhoneAsideLimit; cut_off?: string } & PhoneAsideFigures);

/** Item 1320: an exchange's cut-off why for the phone (its end and its row), none when it was stopped. */
export function phoneAsideCut(t: Pick<PhoneAsideTurn, "cutOff" | "cancelled"> | null): { cut_off?: string } {
  return t && !t.cancelled && typeof t.cutOff === "string" && t.cutOff ? { cut_off: t.cutOff } : {};
}

/** An exchange started on the Mac, as the phone is told it. */
export function phoneAsideStart(chat: string, thread: number, turn: Pick<PhoneAsideTurn, "seq" | "question">, model: string | null = null): PhoneAsideStart {
  return { kind: "start", chat, thread, seq: turn.seq, question: turn.question, ...(model ? { model } : {}) };
}

/** Item 1297a: the model an exchange of `thread` asks with, as known at its start — the thread's own pick, else the
 *  model its newest earlier answer named; null (the chat's) when neither. */
export function asideStartModel(thread: { model?: string | null; turns: readonly { seq: number; model?: string | null }[] } | null, seq: number): string | null {
  if (!thread) return null;
  if (thread.model) return thread.model;
  for (let i = thread.turns.length - 1; i >= 0; i--) {
    const u = thread.turns[i]!;
    if (u.seq !== seq && u.model) return u.model;
  }
  return null;
}

/** How exchange `seq` ended, as the card shows it; `null` (gone: dismissed or
 *  its thread closed meanwhile) reads as cancelled with nothing. Item 1297c: with its figures, and its limit pause
 *  (`resumeAt`: when the thread's own entry continues it, if the caller knows). */
export function phoneAsideEnd(chat: string, thread: number, seq: number, t: PhoneAsideTurn | null, resumeAt: number | null = null): PhoneAsideEnd {
  const answer = t ? (t.answer ?? t.partial) : "";
  // Item 1201: the answer's calls go with its end, so the phone's sheet draws them as the chat's.
  const kept = t ? storeSegs(t.segments, answer) : null;
  const segs = kept && kept.length > 0 ? { segs: kept } : {};
  const figures = phoneAsideFigures(t);
  const cancelled = !t || t.cancelled;
  // A limit pause goes with the end either way (the CLI's limit reply may or may not be marked an error).
  const limit = t?.limit && !cancelled ? { limit: phoneAsideLimit(t.limit, resumeAt) } : {};
  // Item 1320: cut off before its result — the phone's sheet says so under it, as the Mac's aside does.
  const cut = phoneAsideCut(t);
  if (t && !t.cancelled && t.error === null) return { kind: "done", chat, thread, seq, answer, is_error: false, cost_usd: null, ...segs, ...figures, ...limit, ...cut };
  return { kind: "error", chat, thread, seq, error: t?.error ?? "the aside was cancelled", answer, cancelled, ...segs, ...figures, ...limit, ...cut };
}

/** Out on the relayed stream; outside the app (the suite) nothing. */
export function tellPhoneAside(e: PhoneAsideStart | PhoneAsideEnd): void {
  void Promise.resolve()
    .then(() => emit("aside-event", e))
    .catch(() => {});
}
