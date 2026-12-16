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

/*
 * Item 1192 (2026-12-05, his "what happened to making sure asides have the same functionality as main chats … for
 * the trillionth time"). Until today the three parity tables (`TRANSCRIPT_FEATURES`, `ASIDE_BEHAVIOURS`, the
 * DECISIONS of `asideParity919.test.ts`) accepted an agent's own "n/a: …" / mainOnly reason, so a gap could be
 * written off and the suite stayed green. Now every row is one of:
 *   - the same code, or a counterpart the test finds in the aside's code;
 *   - `his: <id>` — one of his ANSWERED blockers approved the difference (checked on disk where the blockers are);
 *   - `gap: <key>` — a key of ASIDE_GAPS below: a difference found open, said plainly, with what closes it.
 * ASIDE_GAPS MAY ONLY SHRINK: `asideHidden1056.test.ts` pins its size. A new chat-only feature cannot be written
 * off — it gets an aside path, or he answers a blocker.
 */
/** Every way an aside (Mac tab or card, or the phone's Ask aside sheet) still differs from the chat, found open
 *  2026-12-05 (item 1192). Plain words for him: what the chat has — what closes it. MAY ONLY SHRINK. */
export const ASIDE_GAPS: Record<string, string> = {
  // --- Mac aside (tab and card) ---
  // ~~versions: "‹ n/N › on an edited message (and the in-place versions of item 1117) — an aside's edit or Ask again replaces the old exchange in place, so there is nothing to step back to"~~ — closed 2026-12-05 (item 1192c): Edit / Ask again keep what they replaced (AsideTurn.versions, stored), the shared ‹ n/N › steps through them; aside1056parity.dom.test.ts asserts it.
  editReply: "edit a reply's text, remove one block, save an edit in place, restore — the chat edits its own log; an aside has only Edit/Rewind/Retry of his message and Remove exchange",
  // ~~checkpoint: "the checkpoint line under his message and its fork marker — an aside's fork helpers are its own (item 1056), the chat's checkpoint line is not drawn"~~ — closed 2026-12-05 (item 1192b), shared code; aside1056parity.dom.test.ts asserts it.
  // ~~askAsideInAside: "Ask aside on a selection inside an aside (an aside of an aside) — the selection layer mounts in the chat only; items 1190/1191 are reworking it"~~ — closed 2026-12-06 (item 1220): the pill's Ask aside in an aside's reply opens a new aside that starts from that aside's context (`TranscriptSource.askFrom`, `asideParentOf`), and so does the box's Ask aside (`AsideAsk.parent`); aside1220branch.test.ts asserts both.
  // ~~comments: "Comment on a selection, the comment chips and the yellow highlight — item 1191 (in progress, w-1190)"~~ — closed 2026-12-15 (item 1297a tidy, the 1297 audit): item 1191 landed 2026-12-06 (`passageComments` above); aside1191comment.dom.test.ts mounts the real AsideTranscript and asserts the pill offers Comment and the chip lands in the aside's own box. No separate "yellow highlight" was found in lib/ (searched `highlight` with `comment` across .ts/.svelte).
  // ~~heldPassage: "the held passage (text Ask aside took from the transcript waits in the box) — tied to Ask aside inside an aside"~~ — closed 2026-12-06 (item 1220): a passage of an aside's reply is held for that aside's box (`focusIsAsideBox`), its chip shows there, and the box's Ask aside asks about it.
  // ~~toolImages: "screenshots and images a tool returned, under its row — read from the chat's session file; an aside has none of its own yet (needs the aside fork's session file, a backend change)"~~ — closed 2026-12-06 (item 1192d): the aside's translator keeps its tool results' images from the stream (Rust `keep_images`, `AsideResult.tool_images`) and the aside seeds them for the shared tool row; translate.rs and toolImages.test.ts assert it.
  // ~~liveModel: "the model name under an answer while it runs — an aside shows it once the answer lands"~~ — closed 2026-12-05 (item 1192b), shared code; aside1056parity.dom.test.ts asserts it.
  // ~~subagents: "subagent groups, the council chip on a reply, the next-chat hand-off line — not wired for an aside's answer"~~ — item 1192b:
  // a landed aside answer keeps its subagent rows (asideTranscript.ts subagentBlocks), the council chip reads the
  // aside's council record as the chat's does; what is left is the hand-off line alone.
  // ~~nextChat: "the next-chat hand-off line under a reply (continue in a new chat from here) — read from the chat's lineage; an aside has none"~~ — approved 2026-12-05 by his blocker 2499 ("yeah sure", 9:02 PM): it can never arise in an aside.
  // ~~keepWarmNotice: "the keep-warm line under his latest message (kept warm until when, with its toggle) — an aside's box has the cache chip and keep-warm switch (item 786), not the line"~~ — closed 2026-12-05 (item 1192b), shared code; aside1056parity.dom.test.ts asserts it.
  // ~~budgetStop: "the 85% budget stop card — the hold is on the chat's turn"~~ — closed 2026-12-05 (item 1192b), shared code; aside1056parity.dom.test.ts asserts it.
  // ~~rewoundWrites: "the rewound-writes card and the restore-files card after a rewind — an aside's exchanges keep no file snapshots"~~ — closed 2026-12-06 (item 1192d): an aside's Rewind puts back the files its rewound exchanges changed from its own calls (files it made to the trash, its Edit calls undone, Undo puts them back) and draws the chat's Files card for the rest; aside1192d.dom.test.ts asserts it.
  // ~~logLines: "the continued-from line, the hand-off and compaction dividers, the session-cut notice, the 'left it?' Open at newest reply — all read from the chat's own log"~~ — approved 2026-12-05 by his blocker 2499 ("yeah sure", 9:02 PM): it can never arise in an aside.
  //   Item 1297 (#7, 2026-12-15): ~~for the compaction divider~~ the premise went false with 1265g (a pinned aside compacts
  //   by itself) — its thread now draws the chat's compaction divider, Summary, Undo and the rail's view switch
  //   (`asideCompactView.svelte.ts`). The rest of the row stands.
  // ~~chatgptOnly: "ChatGPT-chat notices (tools greyed with the reason, the plan-limit line) — asides always run on Claude, so these never come up there (blocker 2498 asks to write this one off)"~~ — item 1192c: blocker 2498's premise was false (a ChatGPT chat's aside runs on ChatGPT, codex/aside.rs); built: the plan-limit line under the aside's exchange and its Remove / Fork helpers greyed with the chat's reasons. What is left is narrowed below.
  // ~~chatgptMidTurn: "ChatGPT chat: Rewind, Edit and Redo greyed at a message sent into a running reply — an aside's box queues behind its running answer (no inbox), so no aside message is ever sent into one (blocker 2502 asks to approve it)"~~ — approved 2026-12-06 by his blocker 2502 ("sure", 1:43 PM): it can never arise in an aside.
  // ~~composerChips: "the preview chip, the per-message usage-cap chip and …"~~ — item 1192b: the preview chip is drawn in an aside's box now.
  // ~~composerChips: "the per-message usage-cap chip and the 'continued from a hand-off' note in the box — the chat's brief hook and lineage"~~ — closed 2026-12-05 (item 1192c): the aside's box draws the chat's cap chip (read-only, blocker 2501) and the note; aside1056parity.dom.test.ts asserts both.
  // ~~prewarm: "prewarming the next answer's process — an aside answers off the chat's warm cache"~~ — closed 2026-12-05 (item 1192c): an aside's box starts the aside's next process (prewarm_aside, its own warm slot); warm.rs and aside1056parity.dom.test.ts assert it.
  // --- phone: the Ask aside sheet (remote/AsideSheet.svelte) draws an exchange's question and markdown answer only ---
  phoneSelection: "phone: Reply / Add to reply / Ask aside / Comment on a selected passage",
  // ~~phoneTrace: "phone: thinking blocks, tool rows and subagent rows in an aside's answer (the sheet gets the answer's text only)"~~ — closed 2026-12-06 (item 1201): Away sends an aside's calls as they run and keeps them with the exchange (the Mac's stored shape); the sheet draws them with the main chat's own tool box (subagent steps included) and the chat's dots; thinking text is drawn nowhere on the phone (blocker 2521). remote/aside1201.dom.test.ts asserts it.
  phoneApprovals: "phone: permission cards for an aside's tool calls",
  // ~~phoneMessageTools: "phone: Edit / Rewind / Retry / Fork helpers / Remove exchange on an aside's messages"~~ — item 1201: the chat's Copy + More row under an aside's answer (and each earlier one): Copy your question, Edit your question, Ask again. Left (blocker 2522):
  phoneMessageTools: "phone: Rewind / Fork helpers / Remove exchange on an aside's messages (Copy, Edit and Ask again are built)",
  phoneComposer: "phone: attach, model and effort, mic and queue in the aside's box",
  // ~~phoneRun: "phone: Run on a shell code block in an aside's answer (Copy works)"~~ — closed 2026-12-06 (item 1201): the phone's main chat has no Run on any code block; the aside's blocks are now dressed by the chat's own codeBlocks (language header + Copy). remote/aside1201.dom.test.ts asserts it.
  phoneRail: "phone: the Contents / scroll rail and chapters in an aside",
};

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
 * meant. `fixed-853`: it was the chat's alone until item 853. ~~`n/a`: it has
 * no meaning in an aside, with why.~~ (item 1192) `gap: <key>`: an ASIDE_GAPS
 * entry; `his: <id>`: his answered blocker. One table, so the report, the suite and
 * the code cannot disagree (`aside853parity.test.ts`).
 */
// ~~`n/a: ${string}`~~ — item 1192: an agent's reason no longer writes a behaviour off; a gap or his blocker does.
export type Parity = "same" | "fixed-853" | `gap: ${string}` | `his: ${number}`;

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
  // ~~card: "n/a: a floating card is placed beside the chat's box; AsideLayer focuses its box once placed"~~ — item
  // 1192: that is the same behaviour (the box takes focus on arrival), only placed first.
  focusOnArrival: { tab: "same", card: "same", where: "Composer wantsFocus / AsideLayer focuses the card's box once placed" },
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
  // ~~n/a~~ rows below became ASIDE_GAPS keys (item 1192): an agent's reason no longer writes one off.
  // ~~heldPassage: { tab: "gap: heldPassage", card: "gap: heldPassage", … }~~ — item 1220.
  heldPassage: { tab: "same", card: "same", where: "Composer held (item 694); an aside's box holds a passage of its reply since item 1220" },
  // ~~passageComments: gap: comments~~ — merge 2026-12-06: item 1191 landed (an aside's box takes Comment chips).
  passageComments: { tab: "same", card: "same", where: "Composer comments (item 754); an aside's box since item 1191 — the chip goes with its next question" },
  // ~~prewarm: { tab: "gap: prewarm", card: "gap: prewarm", where: "prewarm.ts wantsWarm" }~~ — item 1192c.
  prewarm: { tab: "same", card: "same", where: "Composer prewarmAside → prewarm_aside, the aside's own warm slot (item 1192c)" },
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
  // ~~{ match: "return () => dropHeld(k);" / "untrack(() => dropHeld(key));", why: "chat-only" }~~ — item 1220: both boxes
  // hold a passage, so neither effect is gated on `aside` any more.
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

/** Item 1192: whether a parity row's value is allowed — the same code, a gap listed in ASIDE_GAPS, or his
 *  answered blocker (`his: <id>`; the id is checked on disk by asideHidden1056.test.ts). Never an agent's reason. */
export function parityRowOk(v: string): boolean {
  const gap = /^gap: (\w+)$/.exec(v);
  if (gap) return gap[1]! in ASIDE_GAPS;
  return /^his: \d+$/.test(v);
}

/*
 * Item 1192: the MOUNTED check (`aside1056parity.dom.test.ts`, "1192"). The chat's transcript and an aside's are drawn
 * on the same exchange; every control the chat's drawing offers must be in the aside's, and every probe below must
 * act the same in both. WHEN YOU ADD A BEHAVIOUR TO THE CHAT'S TRANSCRIPT THAT A CLICK OR KEY RUNS, ADD ITS PROBE.
 * New buttons and links need no probe: they are looked for by their signature.
 */

/** Classes that say a control's state, not what it is. */
const STATE_CLASS = /^(on|off|shown|open|active|hover|hovered|speaking|copied|busy|pressed|disabled|done|dim|live|fresh|svelte-.*|s-.*)$/;

/** Each control a drawing offers, as `tag.class.class[aria-label]` — the same control in the chat and an aside reads
 *  the same. Hidden ones (`aria-hidden`, `hidden`) are left out. */
export function controlSignatures(root: HTMLElement): string[] {
  const out: string[] = [];
  for (const el of root.querySelectorAll<HTMLElement>('button, a[href], summary, [role="button"], input, select, textarea')) {
    if (el.closest('[aria-hidden="true"], [hidden]')) continue;
    const cls = [...el.classList].filter((c) => !STATE_CLASS.test(c)).sort();
    const label = el.getAttribute("aria-label");
    out.push(`${el.tagName.toLowerCase()}${cls.length ? "." + cls.join(".") : ""}${label ? `[${label}]` : ""}`);
  }
  return out;
}

/** A control signature drawn in the chat and not in an aside → the ASIDE_GAPS key that says so. May only shrink. */
export const ASIDE_CONTROL_GAPS: Record<string, string> = {
  "button.tool-btn[Edit this reply]": "editReply",
  "button.danger.tool-btn[Remove this reply from the chat history]": "editReply",
};

/** The same control under the aside's own words: the chat's signature → the aside's (the test finds it drawn). */
export const ASIDE_CONTROL_SAME: Record<string, string> = {
  // His message's trash drops the exchange from what later questions carry (item 1056), with Undo.
  "button.danger.tool-btn[Remove this message from the chat history]": "button.danger.tool-btn[Remove this exchange from the aside]",
};

export interface ProbeCtx {
  app: { tabs: { floating?: { content: unknown } | null } };
  attachmentBytes: (c: never) => { media_type: string; data: string; name: string } | null;
}

/** A behaviour run on a drawing; its result must be the same in the chat and an aside. */
export const ASIDE_PROBES: Record<string, (root: HTMLElement, ctx: ProbeCtx) => Promise<unknown>> = {
  // Item 1192: his picture opens in front, its bytes read.
  "his picture opens in the viewer": async (root, { app, attachmentBytes }) => {
    root.querySelector<HTMLButtonElement>(".user-image-btn")?.click();
    const c = app.tabs.floating?.content as { kind?: string } | undefined;
    return c?.kind === "attachment" ? attachmentBytes(c as never) : null;
  },
  // Item 1192: his file opens in front, its bytes read.
  "his file opens in the viewer": async (root, { app, attachmentBytes }) => {
    root.querySelector<HTMLButtonElement>("button.attach-name")?.click();
    const c = app.tabs.floating?.content as { kind?: string } | undefined;
    return c?.kind === "attachment" ? attachmentBytes(c as never) : null;
  },
};
