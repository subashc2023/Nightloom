// What each engine can do in a chat (item 1120).
//
// Until this item the window asked one question in ~200 places:
// `engine === "claude-code"`, and the other answer meant the API engine. A
// third engine — `codex`, a ChatGPT plan through OpenAI's Codex CLI — is
// neither: it streams and asks approval like the API engine, but its
// history lives in Codex's own thread, so every control that rewrites
// Nightloom's log (rewind, edit, fork, compact) would change the screen and
// nothing about the conversation. This table is the one place that says
// what a Codex chat has in this build (blocker 2448: the reduced engine;
// parity is item 1121). Every greyed control reads it: `true`, or the one
// line the control shows as its hint.

import type { Engine } from "./catalog";

/** `true`: it works. A string: greyed, and this is the reason shown. */
export type Cap = true | string;

export interface EngineCaps {
  rewind: Cap;
  /** Item 1121: remove or restore one message or one block in the middle of the log. */
  removeOne: Cap;
  /** Item 1121: a rewind also puts the files its turns changed back (item 1087's confirm, 765's card). */
  rewindFiles: Cap;
  /** 1121 review, finding 8: Edit's Save — reword a message or a reply in place, in the middle of the log. */
  saveEdit: Cap;
  /** Where helper subagents fork from (the transcript's "Fork helpers from here", `/fork`). */
  fork: Cap;
  /** Item 1121 wave 2 (d): Fork from here — a new chat that starts from a message (the phone's `fork` op). */
  forkChat: Cap;
  editResend: Cap;
  asides: Cap;
  compact: Cap;
  keepWarm: Cap;
  cacheChip: Cap;
  handOff: Cap;
  subagents: Cap;
  /** Item 1183: the Ask / note box in a helper's tab (Claude Code's hook carries it). */
  askHelper: Cap;
  attachments: Cap;
  council: Cap;
  home: Cap;
  phone: Cap;
  planGauges: Cap;
  /** A turn cut by a restart resumes by itself. */
  autoResume: Cap;
}

const ALL: EngineCaps = {
  rewind: true,
  removeOne: true,
  rewindFiles: true,
  saveEdit: true,
  fork: true,
  forkChat: true,
  editResend: true,
  asides: true,
  compact: true,
  keepWarm: true,
  cacheChip: true,
  handOff: true,
  subagents: true,
  askHelper: true,
  attachments: true,
  council: true,
  home: true,
  phone: true,
  planGauges: true,
  autoResume: true,
};

const CC_ONLY = "runs on the Claude Code engine";

/** The API engine, in words it already uses elsewhere; nothing here is new
 *  behaviour — these sites tested `=== "claude-code"` before this item. */
const PROVIDER: EngineCaps = {
  ...ALL,
  fork: `Helpers fork on the Claude Code engine`,
  asides: "Asides run on the Claude Code engine",
  keepWarm: `Keep-warm ${CC_ONLY}`,
  handOff: `The hand-off ${CC_ONLY}`,
  subagents: `Subagents run on the Claude Code engine`,
  askHelper: `Asking a helper ${CC_ONLY}`,
  council: "The council runs on the Claude Code engine",
  home: `Home ${CC_ONLY}`,
  planGauges: "The plan gauges are the Claude plan's",
  autoResume: "Only a Claude Code turn resumes by itself",
};

/** Item 1121: the sentence Rust refuses a middle cut with (contract `1121-contract-2026-12-03.md`). */
export const CODEX_REMOVE_ONE = "Codex's history can only be cut from its end, so one message in the middle cannot be removed.";
/** 1121 review, finding 8: the sentence Rust refuses Edit's Save with on a ChatGPT chat (`edits.rs` `edit_message`). */
export const CODEX_SAVE_EDIT =
  "Codex's history can only be cut from its end, so a message in the middle cannot be reworded. Edit and send it again instead.";
/** 1121 review, finding 1: Rewind, Edit and Redo at a message sent into a running reply
 *  (`codexMidTurn.ts`; Rust's `thread_sync::MID_TURN_REFUSAL`). */
export const CODEX_MID_TURN =
  "Codex's history can only be cut where a reply starts, so a message sent into a running reply cannot be rewound to, edited or forked from — use the message that started that reply.";
/** Item 1121: what a rewind on a ChatGPT chat does not do. */
export const CODEX_REWIND_FILES = "Rewind on a ChatGPT chat restores the conversation only, not files";
/** Item 1121: where a Claude chat's compaction divider shows the ledger. */
export const CODEX_COMPACT_SUMMARY = "Codex keeps its summary to itself (it compacts on OpenAI's server).";

/** Item 1121 wave 2 (c): the chat's council runs on a ChatGPT chat (ChatGPT seats, the chat chairs); an aside's
 *  council is not built there yet — its question would go as a plain aside. */
export const CODEX_ASIDE_COUNCIL = "An aside's council is not built for ChatGPT chats yet. Send to the council from the chat's own box.";

/** Item 1121 wave 2 (c): why Home's chat stays on Claude — it reads his mail and calendar through his Claude
 *  account's connectors (item 804), which Codex cannot reach. */
export const CODEX_HOME = "Home reads your mail and calendar through your Claude account, which a ChatGPT chat cannot use.";

/** Item 1183: why a ChatGPT chat's helpers have no fork point — Codex starts each from its task alone
 *  (measured: the helper's thread opened with its prompt only). One line, as every greyed reason here. */
export const CODEX_FORK = "ChatGPT's helpers start fresh from their task; a fork point is Claude's";
/** Item 1183: the helper tab's Ask box on a ChatGPT chat — notes ride Claude Code's hook. */
export const CODEX_ASK_HELPER = "A ChatGPT helper reports to the chat's agent; talking to it directly is Claude's";
/** Item 1183: the same two for a Gemini chat. */
export const GEMINI_FORK = "Gemini's helpers start fresh from their task; a fork point is Claude's";
export const GEMINI_ASK_HELPER = "A Gemini helper reports to the chat's agent; talking to it directly is Claude's";

/** Item 1183: the engine a subagent row's helper ran on, by the type Rust gives it
 *  (`codex/helpers.rs`, `gemini/helpers.rs`); null for a Claude Code subagent. */
export function helperEngine(subagentType: string | null | undefined): Engine | null {
  if (subagentType === "ChatGPT helper") return "codex";
  if (subagentType === "Gemini helper") return "gemini";
  return null;
}

/** Item 1121: rewind, edit, redo, asides, compaction and attachments run on a ChatGPT chat (the Codex thread
 *  follows Nightloom's log); what stays greyed says why. Item 1120's "not built yet" lines are gone. */
const CODEX: EngineCaps = {
  ...ALL,
  removeOne: CODEX_REMOVE_ONE,
  rewindFiles: CODEX_REWIND_FILES,
  saveEdit: CODEX_SAVE_EDIT,
  // ~~"Helpers fork for subagents, which run on Claude"~~, ~~subagents: "Subagents run on Claude"~~ — item 1183:
  // Codex's own helpers show in the subagents panel; only the fork point and talking to a helper stay Claude's.
  fork: CODEX_FORK,
  keepWarm: "Keep-warm is for Claude's prompt cache",
  cacheChip: "ChatGPT plan: tokens only, no cache timer or cost",
  askHelper: CODEX_ASK_HELPER,
  home: CODEX_HOME,
  // ~~"This chat is on ChatGPT, which runs on the Mac only. Send from the Mac."~~ — item 1121 wave 2 (d): the
  // phone with the Mac reachable runs a ChatGPT chat as the window does; Away alone refuses (Rust's `PHONE_REFUSAL`).
  // ~~"The plan gauges are the Claude plan's"~~ — item 1182: the ChatGPT plan's own gauges, pace and resets.
  planGauges: true,
  autoResume: "A ChatGPT reply cut by a restart is not resumed; the next message continues its thread",
};

/** ~~Item 1125: Rust's `gemini::COMPACT_GREYED` — Compact on a Gemini chat.~~ Unused since item 1181 (Compact runs there). */
export const GEMINI_COMPACT = "Compaction on a Gemini chat comes later — Antigravity compacts by itself when the context is full.";
/** Item 1125: what a rewind on a Gemini chat does not do. */
export const GEMINI_REWIND_FILES = "Rewind on a Gemini chat restores the conversation only, not files";
/** Item 1125: Rust's `gemini::PHONE_REFUSAL` — Away (the Mac asleep) refuses a Gemini chat's send. */
export const GEMINI_PHONE = "This chat runs on Gemini, which Away cannot reach — send it when your Mac is awake.";
/** Item 1181: the chat's council runs on a Gemini chat (Gemini seats, the chat chairs); an aside's council is not
 *  built there yet — as on ChatGPT (`CODEX_ASIDE_COUNCIL`). */
export const GEMINI_ASIDE_COUNCIL = "An aside's council is not built for Gemini chats yet. Send to the council from the chat's own box.";

/** Item 1125: a Gemini chat (Google AI Pro through the Antigravity CLI). Its session follows Nightloom's log
 *  by re-seeding (ACP has no fork), so rewind, edit, redo, remove-one, Save and forks all work; what stays
 *  greyed says why. */
const GEMINI: EngineCaps = {
  ...ALL,
  rewindFiles: GEMINI_REWIND_FILES,
  // ~~"Helpers fork for subagents, which run on Claude"~~, ~~subagents: "Subagents run on Claude"~~ — item 1183.
  // compact, hand-off and council: on since item 1181.
  fork: GEMINI_FORK,
  keepWarm: "Keep-warm is for Claude's prompt cache",
  cacheChip: "Gemini plan: no cache timer or cost",
  askHelper: GEMINI_ASK_HELPER,
  home: "Home reads your mail and calendar through your Claude account, which a Gemini chat cannot use.",
  // ~~"The plan gauges are the Claude plan's"~~ — item 1182: `agy usage` gives the Google AI Pro plan's own.
  planGauges: true,
  autoResume: "A Gemini reply cut by a restart is not resumed; the next message continues the chat",
};

/** What a chat on `engine` can do. An unknown or absent engine reads as the
 *  API engine's, the answer every `!== "claude-code"` test gave before. */
export function engineCaps(engine: Engine | string | null | undefined): EngineCaps {
  if (engine === "claude-code") return ALL;
  if (engine === "codex") return CODEX;
  if (engine === "gemini") return GEMINI;
  return PROVIDER;
}

/** The reason a cap is off, or null when it works. */
export function offReason(engine: Engine | string | null | undefined, cap: keyof EngineCaps): string | null {
  const c = engineCaps(engine)[cap];
  return c === true ? null : c;
}

/** Whether `engine` is the Codex one: for the few places that route (which
 *  connect, which send, which model field) rather than gate. Gates read
 *  `engineCaps`. */
export function isCodex(engine: Engine | string | null | undefined): boolean {
  return engine === "codex";
}

/** Item 1125: whether `engine` is the Gemini one (routing only; gates read `engineCaps`). */
/**
 * Item 1265 follow-up (2026-12-15): a ChatGPT or Gemini aside is not pinned where it branched — said in its box, so
 * he knows its questions read the main chat as it stands now (its newer replies included), and why. A Claude Code
 * aside is pinned (its own saved session); null for it and for any other engine.
 * - ChatGPT: its fork lives only while the chat's app-server runs, and a fork is cut at the chat's newest point, so a
 *   later question (or one after a restart) re-forks the chat where it stands.
 * - Gemini: Antigravity has no fork; each aside session is seeded with the chat as text, re-seeded once the chat moves.
 */
export function unpinnedAsideNote(engine: Engine | string | null | undefined): { line: string; tip: string } | null {
  if (engine === "codex")
    return {
      line: "not pinned · reads the main chat as it is now",
      tip: "ChatGPT asides can't stay where they branched: a fork lasts only while the chat's app-server runs\nEach later question re-forks the main chat as it stands, its newer replies included",
    };
  if (engine === "gemini")
    return {
      line: "not pinned · reads the main chat as it is now",
      tip: "Gemini has no fork: an aside is seeded with the main chat as text\nOnce the main chat moves, the next question re-seeds it as it stands, its newer replies included",
    };
  return null;
}

export function isGemini(engine: Engine | string | null | undefined): boolean {
  return engine === "gemini";
}

/** Item 1125: a CLI engine that is not Claude Code — ChatGPT (Codex) or Gemini (Antigravity): it owns its
 *  loop and history, streams like the API engine and takes the CLI-chat paths (attachments, asides). */
export function isOtherCli(engine: Engine | string | null | undefined): boolean {
  return engine === "codex" || engine === "gemini";
}

/** Item 1121 wave 2 (c): whether the context-full hand-off reads the fill on this engine — Claude Code and,
 *  since this item, ChatGPT. The API engine's chats keep their own wrap-up path (unchanged). */
export function handsOffOn(engine: Engine | string | null | undefined): boolean {
  // Item 1181: and Gemini (its turn's usage against its 1M window; the next chat stays on Gemini).
  return engine === "claude-code" || engine === "codex" || engine === "gemini";
}

/** The cap a phone action on a chat needs (`remoteHandlers.runAct`'s ops):
 *  every op that rewrites Nightloom's log. Null for the rest. */
export function actCap(op: string): keyof EngineCaps | null {
  switch (op) {
    case "edit":
      return "editResend";
    case "remove":
    case "restore":
    case "remove_block":
    case "restore_block":
      return "removeOne";
    case "rewind":
    case "unrewind":
      return "rewind";
    // Item 1121 wave 2 (d): the phone's fork is Fork from here (a new chat); the checkpoint is the helpers' fork point.
    case "fork":
      return "forkChat";
    case "checkpoint":
      return "fork";
    case "compact":
    case "uncompact":
      return "compact";
    default:
      return null;
  }
}

/** The account a chat's engine bills: the picker's group, and what decides
 *  "same company" (item 1120). The API engine is its own, by key. */
export type Company = "claude" | "chatgpt" | "gemini" | "api";
export function companyOf(engine: Engine | string | null | undefined): Company {
  return engine === "claude-code" ? "claude" : engine === "codex" ? "chatgpt" : engine === "gemini" ? "gemini" : "api";
}
export const COMPANY_LABEL: Readonly<Record<Company, string>> = Object.freeze({
  claude: "Claude",
  chatgpt: "ChatGPT",
  gemini: "Gemini",
  api: "API key",
});

/** The engine by the name he reads: the New chat page's kind card, the
 *  phone's status line, a toast. */
export function engineLabel(engine: Engine | string | null | undefined): string {
  return engine === "claude-code" ? "Claude Code" : engine === "codex" ? "ChatGPT" : engine === "gemini" ? "Gemini" : "Build";
}

/** The top bar chip's second word on a subscription engine; null on the API
 *  engine, whose chip names its provider. */
export function engineChipWord(engine: Engine | string | null | undefined): string | null {
  return engine === "claude-code" ? "subscription" : engine === "codex" ? "ChatGPT" : engine === "gemini" ? "Google AI Pro" : null;
}
