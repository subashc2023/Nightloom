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

export type Where =
  | { in: "shared" }
  /** Drawn in the chat only, with why an aside has no use for it. */
  | { in: "mainOnly"; why: string }
  /** The aside's own, added by `AsideTranscript.svelte` / its frame. */
  | { in: "asideOnly" }
  /** Should be shared and is not yet: what is missing. */
  | { in: "pending"; why: string };

const shared: Where = { in: "shared" };
const mainOnly = (why: string): Where => ({ in: "mainOnly", why });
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
  "send arrive motion": shared,
  "turn size estimate under his message": shared,
  "narrow-gutter tool placement": shared,
  "per-turn context share bar": shared,
  "per-reply plan use": shared,
  "pending bubbles (a message held mid-answer)": shared,
  "usage-limit pause card": shared,
  "drop files on the transcript": shared,
  "versions of an edited message": mainOnly("versions are session forks; an aside's edit replaces in place"),
  "in-place versions of a message stopped before reply text (item 1117)": mainOnly("read from the chat's log rewinds; an aside's Ask again already replaces in place"),
  "edit a reply's text, remove a block or a turn, restore": mainOnly("an aside keeps no context of its own to edit"),
  "save an edit in place": mainOnly("an aside's exchanges travel as text; Ask again replaces them"),
  "fork helpers from here, checkpoint line": mainOnly("an aside has no session of its own"),
  "ask aside on a selection, aside cards": mainOnly("an aside of an aside has no context to fork from"),
  "comment on a selection (item 754): chips over the chat's box": mainOnly("comments collect in the chat's message box; an aside's thread has Reply for its own box"),
  "turn-end question card with its X (items 753, 1032, 1054)": shared,
  "approval prompts, answer hand-back": mainOnly("an aside runs without prompts"),
  "budget stop card": mainOnly("the 85% hold is on the chat's turn"),
  "rewound-writes card": mainOnly("an aside writes nothing"),
  "rewind restore-files card (item 765)": mainOnly("an aside's exchanges have no turn snapshots; its rewind is the window's own"),
  "message tools greyed on a ChatGPT chat, with the reason (item 1120)": mainOnly("an aside runs on Claude only, so its tools are never greyed by the engine"),
  "Rewind, Edit and Redo greyed at a message sent into a running reply on a ChatGPT chat (1121 review)": mainOnly(
    "an aside's messages are its own questions, never sent into a running reply of the chat",
  ),
  "ChatGPT plan-limit line (item 1120)": mainOnly("a turn stopped by the ChatGPT plan's limit is a ChatGPT chat's; an aside runs on Claude only"),
  "subagent groups, council chip, next-chat hand-off": mainOnly("chat-turn features"),
  "tool-result images, attachments opened as tabs": mainOnly("no session file to read them from"),
  "keep-warm notice": mainOnly("the chat's cache; the aside rides it"),
  "connect error card, error banner": mainOnly("the chat's connection; an aside's error is a note under its exchange, in the same look"),
  "continued-from line": mainOnly("a chat's lineage"),
  "left-it open at the newest reply (item 771)": mainOnly("the nudge asks about listed chats; an aside is a thread inside one"),
  "session-cut notice (item 703), resumed": mainOnly("an aside runs no subagents to cut"),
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
  // Item 753: the turn-end question's card sits with the waiting calls' cards; item 1054: an aside's too.
  TurnAskHost: TRANSCRIPT_FEATURES["turn-end question card with its X (items 753, 1032, 1054)"]!,
  BudgetStopCard: TRANSCRIPT_FEATURES["budget stop card"]!,
  SessionCutNotice: TRANSCRIPT_FEATURES["session-cut notice (item 703), resumed"]!,
  // Item 763 (H3): the date and hand-off dividers and the scan card are drawn from the events, so an
  // aside's thread gets its date lines too (it has no hand-offs or scans to draw).
  ChatDividers: shared,
  ScanCard: shared,
  // Item 799: chapters are read from the events in every kind of transcript; an aside keeps its renames under
  // its own fold name (its one `inAside` guard), and lists chapters only once it has a mark past its start.
  ChapterRule: shared,
  ChapterContents: shared,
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
  isChat: 19,
  inPane: 8,
  // 8 since item 799: the chapters' scope (an aside keys its renames by its fold name).
  // 9 since item 771: "left it?"'s Open at the newest reply, the chat's only.
  // 10 since item 1056: the aside's ~~disabled~~ Fork helpers (blocker 2392; built 2026-12-01, same guard).
  // 12 since item 1117: the in-place versions' ‹ n/N › and the bubble showing an earlier one (log versions; an aside has none).
  inAside: 12,
  // 12 since item 1120: the greyed Fork button and the message tools' reasons on a ChatGPT chat, classified above.
  // 13 since the 1121 review: a ChatGPT chat's messages sent into a running reply (Rewind, Edit, Redo greyed), classified above.
  "src.chatActions": 13,
} as const;

/** The table as markdown rows, for a report. */
export function featureTable(): string {
  const say = (w: Where) =>
    w.in === "shared" ? "main and aside" : w.in === "asideOnly" ? "aside only" : w.in === "mainOnly" ? `main only — ${w.why}` : `not yet in asides — ${w.why}`;
  return Object.entries(TRANSCRIPT_FEATURES)
    .map(([name, w]) => `| ${name} | ${say(w)} |`)
    .join("\n");
}
