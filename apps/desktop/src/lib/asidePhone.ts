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

/** The part of an exchange these read. */
export interface PhoneAsideTurn {
  seq: number;
  question: string;
  partial: string;
  answer: string | null;
  error: string | null;
  cancelled: boolean;
  segments?: Segment[];
}

export interface PhoneAsideStart {
  kind: "start";
  chat: string;
  thread: number;
  seq: number;
  question: string;
}

export type PhoneAsideEnd =
  | { kind: "done"; chat: string; thread: number; seq: number; answer: string; is_error: false; cost_usd: null; segs?: unknown[] }
  | { kind: "error"; chat: string; thread: number; seq: number; error: string; answer: string; cancelled: boolean; segs?: unknown[] };

/** An exchange started on the Mac, as the phone is told it. */
export function phoneAsideStart(chat: string, thread: number, turn: Pick<PhoneAsideTurn, "seq" | "question">): PhoneAsideStart {
  return { kind: "start", chat, thread, seq: turn.seq, question: turn.question };
}

/** How exchange `seq` ended, as the card shows it; `null` (gone: dismissed or
 *  its thread closed meanwhile) reads as cancelled with nothing. */
export function phoneAsideEnd(chat: string, thread: number, seq: number, t: PhoneAsideTurn | null): PhoneAsideEnd {
  const answer = t ? (t.answer ?? t.partial) : "";
  // Item 1201: the answer's calls go with its end, so the phone's sheet draws them as the chat's.
  const kept = t ? storeSegs(t.segments, answer) : null;
  const segs = kept && kept.length > 0 ? { segs: kept } : {};
  if (t && !t.cancelled && t.error === null) return { kind: "done", chat, thread, seq, answer, is_error: false, cost_usd: null, ...segs };
  const cancelled = !t || t.cancelled;
  return { kind: "error", chat, thread, seq, error: t?.error ?? "the aside was cancelled", answer, cancelled, ...segs };
}

/** Out on the relayed stream; outside the app (the suite) nothing. */
export function tellPhoneAside(e: PhoneAsideStart | PhoneAsideEnd): void {
  void Promise.resolve()
    .then(() => emit("aside-event", e))
    .catch(() => {});
}
