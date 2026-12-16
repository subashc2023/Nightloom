/**
 * An aside thread as the chat's events (item 674, 2026-11-12; his "I dont
 * get why we aren't jus using a common shared code base … for asides and
 * main"). `Transcript.svelte` draws a chat from its `SessionEvent`s; this
 * projects an aside's exchanges into the same shape, so the one transcript
 * draws both and a feature added to it reaches an aside with no port.
 *
 * Pure: no store, no clock. Per exchange, in order —
 *
 * - his question → a `user_message` (its attachments as the bubble's
 *   images and documents);
 * - a settled answer → an `assistant_message` whose blocks are the
 *   exchange's `segments` (thinking, text, calls — a call's result as the
 *   `tool_result` event after it, as the log holds one), or one text block
 *   from `partial` for a turn read back without segments;
 * - the exchange still being asked → its question only: the answer is the
 *   transcript's *live* turn (`asideLive`), as the chat's running reply is;
 * - `cancelled` / `error` → a note under the exchange's last drawn item.
 *
 * `turnOf` maps an event's index (what the transcript's controls name)
 * back to the exchange, and `seqOf` to its sequence number — the fold
 * scope's turn, the same for the live answer and the recorded one, so a
 * fold clicked while it streams holds when it settles.
 *
 * The events of the asking exchange read only its question, attachments
 * and start: a streamed delta never rebuilds them.
 */
import { changesLine } from "./asideNotes";
import { pendingAsk, type Ask } from "./askTag";
import type { Aside, AsideTurn, Segment } from "./state.svelte";
import type { ContentBlock, DocumentInput, ImageInput, SessionEvent } from "./types";
import type { TurnSize } from "./tokens";
import { exchangeSizes } from "./asideFigures";
import { estimateView, type ReplyUsageView } from "./replyUsage";
import { NO_REPLY_PREFIX, REFUSED_REASON, SIGNED_OUT_REASON, STOPPED_BEFORE_REPLY, asideSignedOut, refusedError, signedOutWords } from "./replyFooter";
import type { AsideCompactView } from "./api";

export interface AsideNote {
  /** Item 775: `changes` — the files the answer changed, and whether the
   *  main chat has heard. */
  kind: "stopped" | "error" | "changes";
  text: string;
}

export interface AsideEvents {
  events: SessionEvent[];
  /** Per event index, the exchange it belongs to. */
  turnOf: number[];
  /** Per event index, that exchange's `seq` (the fold scope's turn). */
  seqOf: number[];
  /** Notes drawn under the item at an event index. */
  notes: Map<number, AsideNote[]>;
  /** Replies whose tokens were not kept (a stored turn): a bare footer. */
  bare: Set<number>;
  /** Per event index, the per-turn figure (`exchangeSizes`), as
   *  `turnSizes` gives the chat's: his question's share bar, the reply's size. */
  sizes: (TurnSize | null)[];
  /** Per reply's event index, its share of the plan (`estimateView`). */
  planUse: Map<number, ReplyUsageView>;
}

/** The exchange still being asked, or null (`asideAsking`, kept pure). */
export function askingOf(a: Pick<Aside, "turns"> | null): AsideTurn | null {
  const t = a?.turns[a.turns.length - 1] ?? null;
  return t && t.answer === null && t.error === null && !t.cancelled ? t : null;
}

/** An exchange's reply as segments: its own, or its text alone. */
export function segsOfTurn(t: AsideTurn): Segment[] {
  if (t.segments && t.segments.length > 0) return t.segments;
  return t.partial ? [{ kind: "text", text: t.partial }] : [];
}

const iso = (ms: number): string => new Date(ms).toISOString();

const firstLine = (t: string): string => (t.split("\n").find((l) => l.trim()) ?? "").trim().slice(0, 160);

/**
 * Item 1192b: a subagent's rows under the call that spawned it, as the chat's log records them
 * (`agent/record.rs` `push_subagent` / `subagent_block`): one line per call, its result's first line under it, its
 * words as they are — so the shared transcript nests the block under the parent's row, as it does a chat's. Before,
 * a landed aside answer dropped the children its live segments had, and the subagent rows went with them.
 */
export function subagentBlocks(parent: string, children: readonly Segment[]): string[] {
  const lines: string[] = [];
  const nested: string[] = [];
  for (const c of children) {
    if (c.kind === "text") lines.push(c.text);
    else if (c.kind === "thinking" && c.text.trim()) lines.push(`✦ ${firstLine(c.text)}`);
    else if (c.kind === "redacted") lines.push("✦ (thinking withheld)");
    else if (c.kind === "tool") {
      lines.push(`▸ ${c.call.name} ${firstLine(JSON.stringify(c.call.input ?? {}))}`);
      if (c.call.result) lines.push(`  ↳ ${c.call.result.is_error ? "error: " : ""}${firstLine(c.call.result.content)}`);
      if (c.call.children?.length) nested.push(...subagentBlocks(c.call.id, c.call.children));
    }
  }
  if (lines.length === 0) return nested;
  return [`<subagent parent="${parent}">\n${lines.join("\n").replace(/\n+$/, "")}\n</subagent>`, ...nested];
}

/** When the question was sent, as far as the exchange knows. */
function askedAt(t: AsideTurn): string {
  if (t.startedAt !== undefined) return iso(t.startedAt);
  if (t.at && t.tookMs !== undefined) {
    const end = new Date(t.at).getTime();
    if (!Number.isNaN(end)) return iso(end - t.tookMs);
  }
  return t.at ?? "";
}

/** Item 1205: the question the thread's last answer ended on, unless a rewind (or Remove) of a later exchange
 *  is the thread's newest change (`Aside.rewoundAt`) — then none: his question is back in the box, and the
 *  reply's box keeps the question as the closed card. Every place that asks "does this aside wait on him" reads it. */
export function asideAskRewound(aside: Pick<Aside, "turns" | "rewoundAt">): boolean {
  return aside.rewoundAt !== undefined && aside.rewoundAt === aside.turns.length && aside.turns.length > 0;
}
export function asidePendingAsk(aside: Pick<Aside, "turns" | "rewoundAt">): { ask: Ask; index: number } | null {
  return asideAskRewound(aside) ? null : pendingAsk(asideEvents(aside).events);
}

/** Item 1272: `model` — the model this aside asks (its pick, else the chat's): an exchange that never learned who
 *  answered (stopped before its result) is drawn under it rather than "aside". */
export function asideEvents(
  aside: Pick<Aside, "turns">,
  waiting: (noteId: string) => boolean = () => false,
  model: string | null = null,
  compact: AsideCompactView | null = null,
): AsideEvents {
  const events: SessionEvent[] = [];
  const turnOf: number[] = [];
  const seqOf: number[] = [];
  const notes = new Map<number, AsideNote[]>();
  const bare = new Set<number>();
  const sizes: (TurnSize | null)[] = [];
  const planUse = new Map<number, ReplyUsageView>();
  const asking = askingOf(aside);
  const fig = exchangeSizes(aside);
  // Item 1297 (#7): the thread's compaction, as the chat's log records its own — a `hand_off` (reason `compact`)
  // before the first exchange asked after it (else at the thread's end), and, once his Undo took it back, the
  // session it left named after it (how `handOffsOf` reads an undone compaction).
  const cAt = compact ? compactPlace(aside.turns, compact.at_ms) : -1;
  const putCompact = (put: (e: SessionEvent) => number, before: number): void => {
    if (!compact) return;
    const prior = [...aside.turns.slice(0, before)].reverse().find((x) => x.context != null || x.usage);
    put({
      event: "hand_off",
      brief: compact.seed,
      context: prior?.context ?? (prior?.usage ? prior.usage.input_tokens + prior.usage.output_tokens : 0),
      reason: "compact",
      compact: {
        from_session: compact.from_session,
        record: compact.record,
        turn: compact.turn,
        ...(compact.trigger === "auto-cold" || compact.trigger === "fly" || compact.trigger === "busy-stretch" ? { trigger: compact.trigger } : {}),
      },
      at: iso(compact.at_ms),
    });
    if (compact.undone) put({ event: "agent_session", agent: "claude-code", id: compact.from_session, at: iso(compact.at_ms) });
  };
  aside.turns.forEach((t, i) => {
    const put = (e: SessionEvent, size: TurnSize | null = null): number => {
      events.push(e);
      turnOf.push(i);
      seqOf.push(t.seq);
      sizes.push(size);
      return events.length - 1;
    };
    if (i === cAt) putCompact(put, i);
    const images: ImageInput[] = [];
    const documents: DocumentInput[] = [];
    for (const a of t.attachments ?? []) {
      if (a.kind === "image" && a.data) images.push({ media_type: a.media_type, data: a.data });
      // Everything else as a chip: a document, a file, an image read back
      // without its bytes (the store keeps names only).
      else documents.push({ media_type: a.media_type, name: a.name, data: a.data } as DocumentInput);
    }
    let last = put({
      event: "user_message",
      text: t.question,
      ...(images.length ? { images } : {}),
      ...(documents.length ? { documents } : {}),
      at: askedAt(t),
    }, fig[i]?.question ?? null);
    if (t === asking) return;
    // Item 1296: refused because Claude Code is signed out — the chat's stand-in (backlog 409: `record_signed_out`'s
    // "No reply: …" with the signed-out mark), so the shared transcript draws its signed-out notice with Sign in and
    // Retry; never the CLI's sentence as the answer and again as the error note.
    if (asideSignedOut(t)) {
      const why = (t.error && signedOutWords(t.error) ? t.error : t.answer?.trim() || t.error || "").trim();
      last = put(
        {
          event: "assistant_message",
          model: t.model ?? model ?? "aside",
          blocks: [{ type: "text", text: `${NO_REPLY_PREFIX}${why}` }],
          stop_reason: `${SIGNED_OUT_REASON}${why}`,
          usage: { input_tokens: 0, output_tokens: 0 },
          at: t.at ?? "",
        },
        fig[i]?.answer ?? null,
      );
      bare.add(last);
      return;
    }
    const segs = segsOfTurn(t);
    const blocks: ContentBlock[] = [];
    const results: SessionEvent[] = [];
    // Item 1056: a council exchange's seat blocks and record follow the chair's answer, as a chat's council turn
    // records them (agent_turn.rs) — the shared AssistantMessage draws them as CouncilBlocks.
    const council = (t.council ?? []).map((text): ContentBlock => ({ type: "text", text }));
    for (const s of segs) {
      // Item 1273: his message that joined the answer mid-reply — the reply so far, then his message, in place.
      if (s.kind === "notice" && s.delivered) {
        if (blocks.length > 0) {
          last = put({ event: "assistant_message", model: t.model ?? model ?? "aside", blocks: blocks.splice(0), stop_reason: null, usage: { input_tokens: 0, output_tokens: 0 }, at: t.at ?? "" });
          bare.add(last);
          for (const r of results.splice(0)) put(r);
        }
        last = put({ event: "user_message", text: s.delivered.text, at: t.at ?? askedAt(t) });
        continue;
      }
      if (s.kind === "thinking") blocks.push({ type: "thinking", text: s.text });
      else if (s.kind === "redacted") blocks.push({ type: "redacted_thinking", data: "" });
      else if (s.kind === "text") blocks.push({ type: "text", text: s.text });
      else if (s.kind === "tool") {
        blocks.push({ type: "tool_use", id: s.call.id, name: s.call.name, input: s.call.input });
        // Item 1192b: its subagent's rows, nested under it by the shared transcript.
        if (s.call.children?.length) for (const text of subagentBlocks(s.call.id, s.call.children)) blocks.push({ type: "text", text });
        if (s.call.result)
          results.push({
            event: "tool_result",
            tool_use_id: s.call.id,
            name: s.call.name,
            content: s.call.result.content,
            is_error: s.call.result.is_error,
            at: t.at ?? "",
          });
      }
      // Notices, retry lines and the like are the live turn's alone.
    }
    blocks.push(...council);
    // Item 1198: a reply the API's safety classifier stopped says so in its
    // footer's one line, beside Redo, as the chat's does — never the error
    // banner, which drew the reply a second time.
    const refusal = refusedError(t.error);
    const refusedHere = refusal.refused && blocks.length > 0;
    // Item 674's follow-up: the limit that stopped the last answer is the
    // transcript's limit card (`AsideTranscript`), not a stop note as well.
    const limitHere = !!t.limit && i === aside.turns.length - 1;
    // Item 1297 #1-#3 (his rule: every main-chat surface in asides): the exchange's end written as the chat's
    // `stop_reason`, so the shared transcript draws what the chat draws — an answer that ended on an error gets the
    // footer's "stopped · <error>" (202) ~~and a red note under it~~; one with no answer gets Nightloom's stand-in
    // ("No reply: …" / "Stopped before any reply arrived.", 361/407/665); a signed-out one its notice (above).
    // Item 1297d: a stream that ended before its result says "cut off · <why>" under what it said, as the chat's
    // reply does (backlog 332); with nothing said, the chat's stand-in "No reply: <why>" (item 896, `record_unanswered`).
    const cutOff = !t.cancelled && typeof t.cutOff === "string" && t.cutOff ? t.cutOff : null;
    const error = refusedHere ? refusal.rest : (t.error ?? (blocks.length === 0 ? cutOff : null));
    const endReason = refusedHere ? REFUSED_REASON : error && !limitHere ? `error: ${error}` : cutOff && !limitHere ? `cut off: ${cutOff}` : null;
    if (blocks.length === 0 && !limitHere && (t.cancelled || error)) {
      const stopped = t.cancelled && !error;
      last = put(
        {
          event: "assistant_message",
          model: t.model ?? model ?? "aside",
          blocks: [{ type: "text", text: stopped ? STOPPED_BEFORE_REPLY : `${NO_REPLY_PREFIX}${error}` }],
          stop_reason: stopped ? "stopped" : `error: ${error}`,
          usage: { input_tokens: 0, output_tokens: 0 },
          at: t.at ?? "",
        },
        fig[i]?.answer ?? null,
      );
      bare.add(last);
      if (t.changes && t.changes.length > 0 && t.noteId)
        notes.set(last, [{ kind: "changes", text: changesLine(t.changes, waiting(t.noteId)) }]);
      return;
    }
    if (blocks.length > 0) {
      last = put({
        event: "assistant_message",
        model: t.model ?? model ?? "aside",
        blocks,
        stop_reason: endReason,
        usage: {
          input_tokens: t.usage?.input_tokens ?? 0,
          output_tokens: t.usage?.output_tokens ?? 0,
          ...(t.usage?.cache_read_tokens !== undefined ? { cache_read_tokens: t.usage.cache_read_tokens } : {}),
        },
        // Item 1297 (#8): the reply's $ on its footer, as the chat's — what this answer itself added (`added`, item
        // 675), never the CLI's figure on the fork (the whole chat's running cost, kept off on purpose).
        ...(typeof t.added === "number" ? { cost: t.added } : {}),
        at: t.at ?? "",
      }, fig[i]?.answer ?? null);
      if (t.usage === undefined) bare.add(last);
      const plan = estimateView(t.planEst, t.added);
      if (plan) planUse.set(last, plan);
      for (const r of results) put(r);
      // Blocker 2694: its helpers' spend, after the answer, as a chat turn records it.
      if (t.helpers && t.helpers.length > 0) put({ event: "helper_spend", runs: t.helpers, at: t.at ?? "" });
    }
    const ns: AsideNote[] = [];
    if (t.cancelled) ns.push({ kind: "stopped", text: "stopped here" });
    if (t.changes && t.changes.length > 0 && t.noteId)
      ns.push({ kind: "changes", text: changesLine(t.changes, waiting(t.noteId)) });
    // Item 1297: an error rides the reply's stop reason (its footer) now; a note only for the classifier's other words
    // beside its own line (1198), which the footer's one line does not carry.
    if (refusedHere && error) ns.push({ kind: "error", text: error });
    if (ns.length) notes.set(last, ns);
  });
  if (compact && cAt === aside.turns.length && aside.turns.length > 0) {
    const t = aside.turns[aside.turns.length - 1];
    putCompact((e) => {
      events.push(e);
      turnOf.push(aside.turns.length - 1);
      seqOf.push(t.seq);
      sizes.push(null);
      return events.length - 1;
    }, aside.turns.length);
  }
  return { events, turnOf, seqOf, notes, bare, sizes, planUse };
}

/** Item 1297 (#7): the exchange a compaction made at `atMs` goes before — the first asked after it; the thread's
 *  length when none was (it waits for the next question). */
export function compactPlace(turns: readonly AsideTurn[], atMs: number): number {
  const i = turns.findIndex((t) => {
    const asked = askedAt(t);
    const ms = asked ? new Date(asked).getTime() : NaN;
    return !Number.isNaN(ms) && ms > atMs;
  });
  return i < 0 ? turns.length : i;
}

/** The asking exchange as the transcript's live turn, or null. */
export function asideLive(aside: Pick<Aside, "turns">): { segments: Segment[]; since: number | null } | null {
  const t = askingOf(aside);
  return t ? { segments: segsOfTurn(t), since: t.startedAt ?? null } : null;
}
