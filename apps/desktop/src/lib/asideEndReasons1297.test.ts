/*
 * Item 1297a (2026-12-15), the 1297 audit's blind spot (b): every surface the chat keys on a reply's `stop_reason`
 * (the footer's "stopped · …" / "cut off · …", the stand-in reply, the signed-out notice — `replyFooter.ts`) reaches
 * an aside only if `asideEvents` writes that stop reason. Until 1296 it wrote the classifier's alone, and the
 * signed-out card went missing in asides (item 1296) with every parity test green. This suite fails on each kind of
 * end `replyFooter.ts` knows that no aside exchange can produce — or names, in PENDING, what is building it.
 */
import { describe, expect, it } from "vitest";
import { asideEvents } from "./asideTranscript";
import { REFUSED_LINE, REFUSED_REASON, isSignedOut, stopNote } from "./replyFooter";
import type { AsideTurn, Segment } from "./state.svelte";

/** Each kind of end `replyFooter.ts` draws, by its stop reason. */
const KINDS: Record<string, (r: string) => boolean> = {
  refused: (r) => r === REFUSED_REASON,
  signedOut: (r) => isSignedOut(r),
  error: (r) => r.startsWith("error: ") && r !== REFUSED_REASON && !isSignedOut(r),
  cutOff: (r) => r.startsWith("cut off: "),
  stopped: (r) => r === "stopped",
};

/**
 * Kinds no aside exchange produces yet, each with what closes it. NOT a write-off: a kind produced fails the suite
 * ("remove the row"), and the list may only shrink. Never add a row.
 */
// ~~signedOut (1296), error and stopped (1297c, the audit's #1-#3)~~ — produced since nightshift 7e29a73d/a235dc29
// (rows removed 2026-12-15 at the merge of eefcf19b).
// ~~cutOff (no aside exchange recorded a stream that ended before its result)~~ — produced since item 1297d
// (2026-12-16): Rust's `AsideResult.cut_off` → `AsideTurn.cutOff` → `cut off: <why>`.
const PENDING: Record<string, string> = {};
const PENDING_MAX = 0;

const turn = (over: Partial<AsideTurn> & Record<string, unknown>): AsideTurn =>
  ({ seq: 1, question: "q", partial: "", answer: null, error: null, cancelled: false, cacheRead: 0, ...over }) as AsideTurn;
const said: Segment[] = [{ kind: "text", text: "Part of an answer." }];

/** The ways an aside exchange ends, as the store keeps them (asides.svelte.ts `AsideTurn`). */
const ENDINGS: AsideTurn[] = [
  turn({ answer: "Fine.", partial: "Fine.", segments: [{ kind: "text", text: "Fine." }] }),
  turn({ answer: "Part of an answer.", partial: "Part of an answer.", segments: said, error: REFUSED_LINE }),
  turn({ answer: "", error: "Not logged in · Please run /login", signedOut: true }),
  turn({ answer: "Part of an answer.", partial: "Part of an answer.", segments: said, error: "API Error: 529 Overloaded" }),
  turn({ answer: "", error: "API Error: 529 Overloaded" }),
  turn({ answer: "Part of an answer.", partial: "Part of an answer.", segments: said, cancelled: true }),
  turn({ answer: "", cancelled: true }),
  turn({ answer: "Part of an answer.", partial: "Part of an answer.", segments: said, error: "cut off: the stream ended before its result" }),
  // Item 1297d: the stream ended before its result (`AsideResult.cut_off`).
  turn({ answer: "Part of an answer.", partial: "Part of an answer.", segments: said, cutOff: "the CLI exited (exit status: 1)" }),
];

function producedKinds(): Set<string> {
  const out = new Set<string>();
  for (const t of ENDINGS) {
    // Each alone, and before a later question (an earlier exchange is drawn whole; the last may be the live one).
    for (const turns of [[t], [t, turn({ seq: 2, answer: "x", partial: "x" })]]) {
      for (const e of asideEvents({ turns }).events) {
        if (e.event !== "assistant_message" || !e.stop_reason) continue;
        for (const [k, is] of Object.entries(KINDS)) if (is(e.stop_reason)) out.add(k);
      }
    }
  }
  return out;
}

describe("1297a: an aside can end every way the chat's footer knows", () => {
  it("each kind is one the footer draws (the kinds cover replyFooter's stop notes)", () => {
    const probes = [REFUSED_REASON, "error: signed out: Not logged in", "error: API Error: 500", "cut off: no result", "stopped"];
    for (const p of probes) {
      expect(stopNote(p), p).not.toBeNull();
      expect(Object.values(KINDS).filter((is) => is(p)).length, p).toBe(1);
    }
    expect(stopNote("end_turn")).toBeNull();
  });

  it("every kind is produced by some aside exchange, or pending with what closes it", () => {
    const made = producedKinds();
    const missing = Object.keys(KINDS).filter((k) => !made.has(k) && !(k in PENDING));
    expect(missing, "asideEvents never writes these stop reasons — the chat's surfaces for them never reach an aside").toEqual([]);
  });

  it("a pending kind that is produced now leaves the list, and the list does not grow", () => {
    const made = producedKinds();
    const stale = Object.keys(PENDING).filter((k) => made.has(k) || !(k in KINDS));
    expect(stale, "built: remove its PENDING row and lower PENDING_MAX").toEqual([]);
    expect(Object.keys(PENDING).length).toBeLessThanOrEqual(PENDING_MAX);
  });
});
