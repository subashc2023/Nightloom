/**
 * Which of the chat's composer and message controls an aside draws
 * (nightshift backlog 283, 2026-10-02). The aside's box is the chat's
 * `Composer` and its exchanges the chat's message pieces, so every control
 * reaches an aside unless it is listed here as the chat's alone — and a
 * control added to the chat later reaches the asides with no extra work.
 * One list, so the report, the suite and the markup cannot disagree.
 */

/*
 * AGENTS MAY NOT ADD ENTRIES TO ASIDE_HIDDEN (item 1056, his "this is maybe the thirtieth fucking time that I've
 * asked you to match the functionality of asides and main chats"). Every entry below was hidden on an agent's own
 * reasoning, never his approval, and the suite passed whatever was listed — so no test protected him. Now a key
 * here needs an ANSWERED blocker of his in APPROVED_BY (`aside1056parity.test.ts` fails otherwise). A control that
 * cannot work in an aside yet is drawn there disabled, its tooltip naming the blocker that asks him.
 *
 * Struck 2026-11-30 (item 1056), each with what replaced it:
 * - ~~handoff: "the hand-off notice is about the chat's context filling; an aside adds nothing to it"~~ — drawn: the
 *   aside answers from that same context, so the chat's card shows in its box too.
 * - ~~schedule: "a scheduled send waits under a chat's id for a turn; an aside answers now, from the open chat"~~ —
 *   built: Send ▾ schedules into the aside (scheduleRuntime `deliverAside`).
 * - ~~council: "a council turn is a chat turn the chat's model chairs; an aside is one answer off the cache"~~ —
 *   ~~drawn disabled, blocker 2392.~~ Built 2026-12-01 (blocker 2392's default): the seats answer the aside's
 *   question off the chat's cache with its exchanges, the aside's fork chairs (`ask_aside`'s `council`).
 * - ~~askAside: "the box is already an aside's: its Send asks"~~ — built: Ask aside in an aside's box asks a new
 *   aside off the same chat, beside it.
 * - ~~ghost: "the CLI's predicted next prompt is the chat's"~~ — ~~drawn: the chat's prediction, as in the chat's box
 *   (blocker 2392 asks whether an aside should predict its own).~~ Built 2026-12-01 (blocker 2392's default): the
 *   aside's box shows the aside's own prediction, its fork's `prompt_suggestion` (`Aside.suggestion`).
 * - ~~fork: "Fork helpers from here checkpoints the chat's session; an aside has no session of its own"~~ — ~~drawn
 *   disabled on an aside's messages, blocker 2392.~~ Built 2026-12-01 (blocker 2392's default): a checkpoint helper
 *   the aside starts forks from the chat with the aside up to the picked exchange in front of its task
 *   (`Aside.forkAt`, `ask_aside`'s `fork`, the brief hook's `NIGHTLOOM_ASIDE_FORK`).
 * - ~~removeFromContext: "an aside keeps no context to remove from …"~~ — built: an aside message's trash drops that
 *   exchange from what later questions carry, with Undo.
 */
/** Drawn in the chat's composer and not in an aside's. Empty unless each key is in APPROVED_BY. */
export const ASIDE_HIDDEN: Record<string, string> = {};

/** For each key of ASIDE_HIDDEN: the id of an answered blocker in which he approved hiding it. */
export const APPROVED_BY: Record<string, number> = {};

/** Shown in an aside but not working there yet, each with the blocker that asks him (default: build it).
 *  ~~{ council: 2392, fork: 2392 }~~ — both built 2026-12-01 (item 1056, blocker 2392's default). */
export const ASIDE_PENDING: Record<string, number> = {};

export type ChatOnlyControl = "handoff" | "schedule" | "council" | "askAside" | "ghost" | "fork" | "removeFromContext";

/** The chat's controls an aside keeps, for the report and the suite. */
export const ASIDE_KEPT = [
  "attach",
  "pasteAsAttachment",
  "dropFiles",
  "model",
  "effort",
  "earlierDrafts",
  "slash",
  "clipRing",
  "format",
  "queue",
  "stop",
  "send",
  "tokens",
  "resize",
  // Item 605: the transcript toggles, now an aside's answer has both.
  "thinkingToggle",
  "toolsToggle",
  // Item 786: the cache chip and the keep-warm switch beside it.
  "cacheChip",
  "keepWarm",
  "copy",
  "edit",
  "rewind",
] as const;

/** Whether a composer draws `control`: everything in the chat's; in an
 *  aside's, all but `ASIDE_HIDDEN`. */
export function composerShows(control: ChatOnlyControl, inAside: boolean): boolean {
  return !inAside || !(control in ASIDE_HIDDEN);
}

/*
 * Item 853 (2026-11-18, his "for the fucking trillionth time i ask you to
 * make their functionality same in all the ways that matter"): the
 * *behaviours* of the chat's box, beside the controls above — each one's
 * state in an aside tab's box and an aside card's (floating, at the foot,
 * or the side panel's). `same`: the shared `Composer` does it, or the
 * window's routing (`composerTarget`, typeToCompose.ts) sends it to the box
 * meant. `fixed-853`: it was the chat's alone until item 853. `n/a`: it has
 * no meaning in an aside, with why. One table, so the report, the suite and
 * the code cannot disagree (`aside853parity.test.ts`).
 */
export type Parity = "same" | "fixed-853" | `n/a: ${string}`;

export const ASIDE_BEHAVIOURS: Record<string, { tab: Parity; card: Parity; where: string }> = {
  typeToFocus: { tab: "fixed-853", card: "fixed-853", where: "typeToCompose.ts composerTarget / composerSummon.svelte.ts boxMounted" },
  enterSendsFromAnywhere: { tab: "fixed-853", card: "fixed-853", where: "typeToCompose.ts typeToComposeKeydown (item 387)" },
  pasteFromOutside: { tab: "fixed-853", card: "fixed-853", where: "pasteToCompose.ts target, Composer registerPasteHandler (item 351)" },
  cmdL: { tab: "fixed-853", card: "fixed-853", where: "Composer summon effect, isSummonTarget (item 290)" },
  stopChord: { tab: "fixed-853", card: "fixed-853", where: "Composer ⌘. interceptor (item 398)" },
  escapeInBox: { tab: "same", card: "fixed-853", where: "AsideCard cardKeys honours an Escape the box took" },
  enterSend: { tab: "same", card: "same", where: "Composer onkeydown" },
  shiftEnterNewline: { tab: "same", card: "same", where: "Composer onkeydown" },
  pasteInBox: { tab: "same", card: "same", where: "Composer onpaste (images, math, code, long paste)" },
  pasteAsAttachment: { tab: "same", card: "same", where: "Composer pasteAsAttachment (⌥⌘V)" },
  clipRing: { tab: "same", card: "same", where: "Composer onkeydown ⌘⇧V" },
  dropFiles: { tab: "same", card: "same", where: "Composer ondrop + DropOverlay region (item 674)" },
  drafts: { tab: "same", card: "same", where: "asideDraftKey: kept per thread, survives a switch and a relaunch" },
  caretKept: { tab: "same", card: "same", where: "Composer CaretKeeper per key" },
  focusOnArrival: { tab: "same", card: "n/a: a floating card is placed beside the chat's box; AsideLayer focuses its box once placed", where: "Composer wantsFocus / AsideLayer" },
  queueUpArrow: { tab: "same", card: "same", where: "Composer onkeydown ↑ in an empty box edits the last queued row" },
  queue: { tab: "same", card: "same", where: "Composer asideDrain" },
  boxUndo: { tab: "same", card: "same", where: "Composer boxHistoryKey + menuInterceptors" },
  sizingAndReset: { tab: "same", card: "same", where: "Composer boxGrow / ⌥⌘↑↓ stepHeight (card: compact cap)" },
  slash: { tab: "same", card: "same", where: "Composer slash menu" },
  typedMath: { tab: "same", card: "same", where: "Composer mathShown" },
  replyQuote: { tab: "same", card: "same", where: "Composer takeReply(key) (item 481)" },
  rewindEditFocus: { tab: "same", card: "same", where: "Composer composerFocus.key (item 674)" },
  lockFocusBack: { tab: "same", card: "same", where: "Composer FocusThroughLock" },
  sendLater: { tab: "fixed-853", card: "fixed-853", where: "item 1056: Composer aside Send ▾ ScheduleMenu → scheduleRuntime deliverAside" },
  palette: { tab: "same", card: "same", where: "App.svelte ⌘K/⌘P: the window's, not a box's" },
  ghost: { tab: "fixed-853", card: "fixed-853", where: "item 1056: Composer ghost — the chat's prediction (blocker 2392)" },
  heldPassage: { tab: "n/a: the held passage is taken by Ask aside, which an aside's box is", card: "n/a: as tab", where: "Composer held (item 694)" },
  passageComments: { tab: "n/a: comments go with a chat message; an aside's question travels as text", card: "n/a: as tab", where: "Composer comments (item 754)" },
  prewarm: { tab: "n/a: prewarms the chat's next CLI process; an aside answers off the chat's cache", card: "n/a: as tab", where: "prewarm.ts wantsWarm" },
};

/**
 * Every place `Composer.svelte` gates a behaviour on `aside` (`if (aside`,
 * `aside ? undefined`, `(aside ||`), found by the suite in the gate line
 * and the two after it. A new gate with no row here fails the suite: a
 * behaviour wired to the chat's box alone must say why here first.
 */
export const COMPOSER_ASIDE_GATES: { match: string; behaviour: string; why: string }[] = [
  { match: "if (aside) await submitAsideCouncil(", behaviour: "council", why: "both: /council sends to this box's council — the aside's own (item 1056, blocker 2392), the chat's" },
  { match: "aside.suggestion = null;", behaviour: "ghost", why: "both: each box drops its own prediction — the aside's own (item 1056, blocker 2392), the chat's" },
  { match: "return () => dropHeld(k);", behaviour: "heldPassage", why: "chat-only: ASIDE_BEHAVIOURS.heldPassage" },
  { match: "untrack(() => dropHeld(key));", behaviour: "heldPassage", why: "chat-only: ASIDE_BEHAVIOURS.heldPassage" },
  { match: "takeCommentFocus(key)", behaviour: "passageComments", why: "chat-only: ASIDE_BEHAVIOURS.passageComments" },
  { match: "noteThread(chat, slug)", behaviour: "handoff", why: "chat-only: the hand-off tracking runs once, in the chat's box; an aside's box shows its card (item 1056)" },
  { match: "refreshThreadFlags(boundThread)", behaviour: "handoff", why: "chat-only: the hand-off tracking runs once, in the chat's box; an aside's box shows its card (item 1056)" },
  { match: "probeCodeProject(chat, root)", behaviour: "handoff", why: "chat-only: the hand-off tracking runs once, in the chat's box; an aside's box shows its card (item 1056)" },
  { match: 'if (handoff.stage === "due") untrack(() => probeCodeProject', behaviour: "handoff", why: "chat-only: the hand-off tracking runs once, in the chat's box; an aside's box shows its card (item 1056)" },
  { match: "const used = contextUsed();", behaviour: "handoff", why: "chat-only: the context fill is the chat's" },
  { match: "if (handoff.chat === app.activeSessionId) return;", behaviour: "handoff", why: "chat-only: the open chat takes its card back (item 914)" },
  { match: "void handoffCardUp;", behaviour: "handoff", why: "chat-only: the away check while the card waits (item 912)" },
  { match: "const fams = familyRows(AGENT_PILLS, newestIds, modelSeen.byAlias, cliNow, \"\")", behaviour: "handoff", why: "chat-only: the next chat's model rows are the chat's hand-off card (item 705); the aside shows the same card" },
  { match: "return asideDrain();", behaviour: "queue", why: "the aside's own drain: same behaviour" },
  { match: "stopSendFor(key)", behaviour: "queue", why: "chat-only: Send now interrupts a chat turn (item 536)" },
  { match: "registerScheduleDrain", behaviour: "sendLater", why: "the API-key engine's drain; an aside runs on Claude Code, whose scheduled entries go by deliverAside (item 1056)" },
  { match: "registerProviderDrain", behaviour: "queue", why: "chat-only: a provider turn off screen holds the chat's engine" },
  { match: "registerRunDrain", behaviour: "queue", why: "chat-only: a ran block's output is the chat's next turn (item 503)" },
  { match: "registerSendHeld", behaviour: "queue", why: "chat-only: Send now on a transcript bubble is the chat's (item 548)" },
  { match: "afterSend(key);", behaviour: "queue", why: "the aside's queue waits for its answer: same behaviour" },
  { match: "void asideDrain()", behaviour: "queue", why: "the aside's own drain: same behaviour" },
  { match: "return asideSubmit();", behaviour: "enterSend", why: "the aside's own send: same behaviour" },
  { match: '"claude-code" : "api"', behaviour: "attach", why: "an aside runs on Claude Code only (081)" },
  // Item 966: the app's slash commands run in an aside's box too, each on
  // the aside's own target — its model and effort, its name, its exchanges.
  { match: 'if (aside) pickAside("model", arg);', behaviour: "slash", why: "same: /model with a full id sets the aside's model (item 966)" },
  { match: "renameAside(aside, arg);", behaviour: "slash", why: "same: /rename names the aside (item 966)" },
  { match: "const last = aside.turns.length - 1;", behaviour: "slash", why: "same: /rewind drops the aside's last exchange (item 966)" },
];
