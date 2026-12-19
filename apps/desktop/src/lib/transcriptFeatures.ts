/**
 * Every feature of the chat screen's transcript, said once: whether an
 * aside has it too (item 674, 2026-11-12; his rule, blocker 1981: "if they
 * exist for main they should exist for asides, and which shouldn't …
 * shared ones shared and the non shared ones separated").
 *
 * Since 674 an aside is drawn by `Transcript.svelte` itself, so a feature
 * added there reaches an aside with no port. What can still differ is only
 * what the transcript guards by the kind of its source — and every such
 * guard is counted here (`KIND_GUARDS`) and every piece it mounts is
 * classified (`TRANSCRIPT_PIECES`); `transcriptFeatures.test.ts` fails
 * when a guard or a piece is added without being classified. `asideControls.ts`
 * is the same list for the composer.
 */

import { ASIDE_GAPS } from "./asideControls";

export type Where =
  | { in: "shared" }
  /** ~~Drawn in the chat only, with why an aside has no use for it.~~ Item 1192: drawn in the chat only — either his
   *  answered blocker approved it (`blocker`), or it is an open gap (`gap`, a key of `ASIDE_GAPS`). An agent's
   *  reason alone no longer writes a feature off. */
  | { in: "mainOnly"; why: string; gap?: string; blocker?: number }
  /** The aside's own, added by `AsideTranscript.svelte` / its frame. */
  | { in: "asideOnly" }
  /** Should be shared and is not yet: what is missing. */
  | { in: "pending"; why: string };

const shared: Where = { in: "shared" };
/** Item 1192: a chat-only feature is an open gap of `ASIDE_GAPS` (its words are the why). */
const gap = (key: string): Where => ({ in: "mainOnly", why: ASIDE_GAPS[key] ?? "", gap: key });
/** Item 1192c: a difference his answered blocker approved (it can never arise in an aside), with the words it had as a gap. */
const his = (key: string, blocker: number): Where => ({ in: "mainOnly", why: APPROVED_WHY[key] ?? "", blocker });
const APPROVED_WHY: Record<string, string> = {
  logLines: "the chat's own log lines (continued-from, dividers, session cut, 'left it?') — an aside has no log of its own (his blocker 2499)",
  nextChat: "the next-chat hand-off line — read from the chat's lineage; an aside has none (his blocker 2499)",
  chatgptMidTurn: "ChatGPT chat: Rewind, Edit and Redo greyed at a message sent into a running reply — an aside's box queues behind its running answer, so none is ever sent into one (his blocker 2502)",
};
const asideOnly: Where = { in: "asideOnly" };

/** The feature table (the 674 map's §1, as built). */
export const TRANSCRIPT_FEATURES: Record<string, Where> = {
  "reply rendering: markdown, maths, code, Run on shell blocks": shared,
  "thinking and tool rows, activity trace, step motion": shared,
  "thinking / tools toggles and their keys": shared,
  "folds kept across a switch": shared,
  "his bubble with images and file chips": shared,
  "copy his message": shared,
  "copy reply, reply footer (model, time, tokens)": shared,
  "edit his message in the chat's edit box (chips, paste, code keys, undo)": shared,
  "an open edit kept across a tab switch": shared,
  "rewind to here, with the rewind motion": shared,
  "redo under his last message / retry under the last reply": shared,
  "reply pill on a selection": shared,
  "dot ground and pointer push": shared,
  "navigator ribs, option-arrow steps": shared,
  "jump-down button with the speaking dots": shared,
  "reading place kept per view, render window": shared,
  "send near the foot follows the answer": shared,
  "reply stays drawn across its completion (ghost), turn-done nudge": shared,
  "presence: stops following while away": shared,
  "waiting moon before the first event": shared,
  // Item 1283: the live turn's starting line ("Starting Claude Code — the Mac is busy (load N)") — an aside's moon says
  // its own wait (`waitNote`: what it waits behind), so the chat's line is not drawn there; both say what they wait on.
  "a slow start says what it waits on": shared,
  "send arrive motion": shared,
  "turn size estimate under his message": shared,
  "narrow-gutter tool placement": shared,
  "per-turn context share bar": shared,
  "per-reply plan use": shared,
  "pending bubbles (a message held mid-answer)": shared,
  "usage-limit pause card": shared,
  "drop files on the transcript": shared,
  // ~~gap("versions")~~ ×2 — item 1192c: an aside's question asked again in place keeps what it replaced, and the same
  // ‹ n/N › (source `versionsAt`) steps through them; the chat's two kinds (another chat's version, a stopped one's
  // words) are one kind in an aside, where nothing is forked.
  "versions of an edited message": shared,
  "in-place versions of a message stopped before reply text (item 1117)": shared,
  "edit a reply's text, remove a block or a turn, restore": gap("editReply"),
  "save an edit in place": gap("editReply"),
  // ~~gap("checkpoint")~~ — item 1192b: an aside's fork point draws the same always-on checkpoint line.
  "fork helpers from here, checkpoint line": shared,
  // ~~gap("askAsideInAside")~~ — item 1220: an aside's pill asks a new aside from that aside's context (`askFrom`).
  "ask aside on a selection, aside cards": shared,
  // ~~gap("comments")~~ — item 1297a (2026-12-15): item 1191's Comment in an aside, asserted on the mounted aside (aside1191comment.dom.test.ts).
  "comment on a selection (item 754): chips over the chat's box": shared,
  "turn-end question card with its X (items 753, 1032, 1054)": shared,
  // ~~mainOnly("an aside runs without prompts")~~ — item 1192: an aside's tool calls ask through `asideApprovals` /
  // `resolveAsideApproval` into the same ApprovalPrompt (asideParity919 checks the counterparts).
  "approval prompts, answer hand-back": shared,
  // ~~gap("budgetStop")~~ — item 1192b: drawn in an aside's tab too (its card floats over the chat, which draws it).
  "budget stop card": shared,
  // ~~gap("rewoundWrites")~~ ×2 — item 1192d: an aside's Rewind puts back the files its exchanges changed (from its own
  // calls; its fork keeps no snapshot) and draws the same Files card for what nothing could put back.
  "rewound-writes card": shared,
  "rewind restore-files card (item 765)": shared,
  // ~~gap("chatgptOnly")~~ ×3 — item 1192c: a ChatGPT chat's aside draws the plan-limit line (source `planLimit`) and
  // greys Remove and Fork helpers with the chat's reasons (source `offWhy`); the mid-turn greying is narrowed.
  "message tools greyed on a ChatGPT chat, with the reason (item 1120)": shared,
  "Rewind, Edit and Redo greyed at a message sent into a running reply on a ChatGPT chat (1121 review)": his("chatgptMidTurn", 2502),
  "ChatGPT plan-limit line (item 1120)": shared,
  // ~~"subagent groups, council chip, next-chat hand-off": gap("subagents")~~ — item 1192b: split.
  "subagent groups, council chip": shared,
  "next-chat hand-off line": his("nextChat", 2499),
  // ~~"tool-result images, attachments opened as tabs": mainOnly("no session file to read them from")~~ — split
  // 2026-12-05 (item 1192): his pictures and files in a question open in the viewer (read from the aside's turn).
  "his pictures and files open in the viewer (item 1192)": shared,
  // Item 1192b: the model under a live answer (the aside's pick, else the chat's), and the chat's ☾ n asides pill in an aside's tab.
  "model name under a live answer": shared,
  "asides pill (☾ n) over the column": shared,
  // ~~gap("toolImages")~~ — item 1192d: kept from the aside's stream (its fork has no session file) and drawn by the
  // same ToolImagesView under the tool row.
  "tool-result images": shared,
  // ~~mainOnly("the chat's cache; the aside rides it")~~ — item 1192: an open gap (the box's chip is not the line).
  // ~~gap("keepWarmNotice")~~ — item 1192b: the line under an aside's latest message, for its chat's cache (`warmChat`).
  "keep-warm notice": shared,
  // ~~mainOnly("the chat's connection; an aside's error is a note under its exchange, in the same look")~~ — item 1192: the aside draws its own connect line and stalled note
  // (asideParity919 checks both counterparts).
  "connect error card, error banner": shared,
  "continued-from line": his("logLines", 2499),
  "left-it open at the newest reply (item 771)": his("logLines", 2499),
  "session-cut notice (item 703), resumed": his("logLines", 2499),
  "queued / stalled notice, one aside at a time": asideOnly,
  "stopped-here mark, error under an exchange": asideOnly,
  "quoted passage at the head, Fold into thread at the end": asideOnly,
  "header strip (item 673), tint and edge": asideOnly,
  // Item 1056: the chat's Fork helpers from here, on an aside's messages — ~~drawn disabled until blocker 2392 is
  // answered~~ built 2026-12-01 (2392's default): the aside's helpers fork from the chat plus the aside up to there.
  "fork helpers from an aside's exchange (blocker 2392)": asideOnly,
};

/** The pieces `Transcript.svelte` mounts: each classified. */
export const TRANSCRIPT_PIECES: Record<string, Where> = {
  BoxLayer: shared,
  LiveBox: shared,
  PasteOfferRow: shared,
  EditAttachments: shared,
  ConfirmDialog: shared,
  AssistantMessage: shared,
  WaitingMoon: shared,
  UserBubble: shared,
  // Item 837: his words typeset (the adopted agent's prompt here; his bubbles in UserBubble).
  MathText: shared,
  Icon: shared,
  Navigator: shared,
  PendingBubbles: TRANSCRIPT_FEATURES["pending bubbles (a message held mid-answer)"]!,
  KeepWarmNotice: TRANSCRIPT_FEATURES["keep-warm notice"]!,
  AsideLayer: TRANSCRIPT_FEATURES["ask aside on a selection, aside cards"]!,
  ApprovalPrompt: TRANSCRIPT_FEATURES["approval prompts, answer hand-back"]!,
  AskHandBack: TRANSCRIPT_FEATURES["approval prompts, answer hand-back"]!,
  // Item 1278b: a batch's live line — the chat's runs in the chat, an aside's own runs in the aside (`batchPlace`).
  BatchRunLine: shared,
  // Item 753: the turn-end question's card sits with the waiting calls' cards; item 1054: an aside's too.
  TurnAskHost: TRANSCRIPT_FEATURES["turn-end question card with its X (items 753, 1032, 1054)"]!,
  BudgetStopCard: TRANSCRIPT_FEATURES["budget stop card"]!,
  // Item 1294b: the usage-limit card (his L2 pick) — drawn from the source's `limit`, the chat's and an aside's.
  LimitCardView: shared,
  SessionCutNotice: TRANSCRIPT_FEATURES["session-cut notice (item 703), resumed"]!,
  // Item 763 (H3): the date and hand-off dividers and the scan card are drawn from the events, so an
  // aside's thread gets its date lines too (~~it has no hand-offs or scans to draw~~ item 1297 #7: a pinned aside's
  // compaction is projected as a `hand_off`, so its divider, Summary and Undo are drawn too; no scans).
  ChatDividers: shared,
  ScanCard: shared,
  // Item 799: chapters are read from the events in every kind of transcript; an aside keeps its renames under
  // its own fold name (its one `inAside` guard), and lists chapters only once it has a mark past its start.
  ChapterRule: shared,
  ChapterContents: shared,
  // Item 1192b: the chat's asides pill, over an aside's tab too.
  AsidesList: TRANSCRIPT_FEATURES["asides pill (☾ n) over the column"]!,
  // Item 1153: the rewound-writes card, its own component now.
  RewoundFilesCard: TRANSCRIPT_FEATURES["rewound-writes card"]!,
};

/**
 * How many times `Transcript.svelte` branches on what it draws. A new
 * branch is a feature the chat and an aside may no longer share: classify
 * it in `TRANSCRIPT_FEATURES`, then update the count.
 */
export const KIND_GUARDS = {
  // 17 since the merge of nightshift d5e4063b into dk-needs-you: each side added one chat-only guard
  // (TurnAskHost, SessionCutNotice), both classified above.
  // 18 since item 765: the rewind restore-files card, classified above.
  // 19 since item 1120: the ChatGPT plan-limit line, classified above.
  // 20 since item 1358: a send with no box launch counts as starting by the chat's `startingIn` mark (an aside's
  // follow-up goes live in the same flush as its bubble, so it needs none) — the send's entrance, shared.
  isChat: 20,
  // 9 since item 1358: a queued send's 313 landing is the open chat's transcript's (or an aside's), never a pane's.
  inPane: 9,
  // 8 since item 799: the chapters' scope (an aside keys its renames by its fold name).
  // 9 since item 771: "left it?"'s Open at the newest reply, the chat's only.
  // 10 since item 1056: the aside's ~~disabled~~ Fork helpers (blocker 2392; built 2026-12-01, same guard).
  // 12 since item 1117: the in-place versions' ‹ n/N › and the bubble showing an earlier one (log versions; an aside has none).
  // 10 since item 1192: the bubble's pictures and files open in the viewer in an aside too (two guards gone).
  // 11 since item 1192b: an aside's fork point draws the checkpoint line (classified: "fork helpers from here, checkpoint line", shared).
  // 12 since item 1192c: an aside's Fork helpers greyed with the chat's reason on a ChatGPT / Gemini chat (classified: "message tools greyed on a ChatGPT chat, with the reason", shared).
  // 14 since merge 2 (2026-12-06): item 1191's two (canComment, commentBoxKey — Comment in an aside goes to the aside's
  // box; row "comment on a selection" stays gap("comments") until the aside's selection layer is checked) on top of 1192c's 12.
  // 20 since item 1220: Ask aside on a passage of an aside's reply (canAsk, the passage's `in`, askBoxKey, the held
  // passage into the aside's box, askAboutSelection's askFrom, the ⌘⇧A chord) — classified: "ask aside on a selection,
  // aside cards", shared.
  // 21 since item 1283: the starting line skips an aside, whose moon has its own wait note (classified: "a slow start
  // says what it waits on", shared).
  // 25 since item 1297 (#7): an aside's own compaction — its live divider (Undo), its Undo going to the source's
  // `undoCompact`, its Undo never waiting on the chat's turn, and its view key (classified: ChatDividers, shared).
  inAside: 25,
  // 12 since item 1120: the greyed Fork button and the message tools' reasons on a ChatGPT chat, classified above.
  // 13 since the 1121 review: a ChatGPT chat's messages sent into a running reply (Rewind, Edit, Redo greyed), classified above.
  "src.chatActions": 13,
} as const;

/** The table as markdown rows, for a report. */
export function featureTable(): string {
  const say = (w: Where) =>
    w.in === "shared" ? "main and aside" : w.in === "asideOnly" ? "aside only" : w.in === "mainOnly" ? `main only — ${w.blocker ? `his blocker ${w.blocker}` : `open gap: ${w.why}`}` : `not yet in asides — ${w.why}`;
  return Object.entries(TRANSCRIPT_FEATURES)
    .map(([name, w]) => `| ${name} | ${say(w)} |`)
    .join("\n");
}
