// @ts-ignore -- node's own module: the suite runs in node; the app's tsconfig carries no node types.
import { existsSync, readdirSync, readFileSync } from "node:fs";
// @ts-ignore -- as above.
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { ASIDE_GAPS } from "./asideControls";

// Item 919 (his bug, 2026-11-23): asides kept missing what the main chat has
// — 698, 699, 732, 768, 774, 775, 776, 777, 786 each fixed one feature with a
// test of that one feature, and the next miss reached him. This test is the
// general one. It holds NO list of capabilities: it reads the window's code
// for everything drawn or set for the chat alone —
//
//   1. every branch of the shared transcript and the composer gated to the
//      chat (`T.isChat`, `!aside`, the else of an `aside` branch), and every
//      component inside one;
//   2. every field of the chat's TranscriptSource (`chatSource()`) that the
//      aside's source (`AsideTranscript.svelte`) leaves out or fixes to an
//      empty constant (`[]`, `null`, `false`, `{}`);
//
// — and fails on each one that has no row in DECISIONS below: a counterpart
// the aside has (checked: the named text is in the named file), ~~or "n/a: …"
// saying why an aside goes without~~ (item 1192: an ASIDE_GAPS key, or his
// answered blocker — an agent's reason no longer writes one off). A new chat-only branch, component or
// source field fails CI until someone decides its aside behaviour. The
// backend's half (hooks, flags, MCP servers, AgentSpec fields) is
// `crates/nightloom-service/src/agent/aside_parity.rs`. The composer's
// script-level gates are item 853's `aside853parity.test.ts`.
//
// `PARITY_ROOT` points the scan at another tree's `src` (how the report
// showed it failing on the code before 919).

const env = (globalThis as unknown as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};
// `fileURLToPath`, not `.pathname`: on Windows the pathname is `/D:/…` (item 1021).
const ROOT = env.PARITY_ROOT ?? fileURLToPath(new URL("..", import.meta.url));
const read = (rel: string): string => readFileSync(`${ROOT.replace(/[\\/]$/, "")}/${rel}`, "utf8");
// Item 1192: his blockers, beside the worktrees on his Mac (as asideHidden1056.test.ts finds them).
const cwd = (globalThis as unknown as { process: { cwd(): string } }).process.cwd();
const BLOCKERS = [`${cwd}/../../../nightshift-code/blockers/`, `${cwd}/../../../../nightshift-code/blockers/`];
/** A counterpart's file, or nothing when the file is not there. */
const readOr = (rel: string) => {
  try {
    return read(rel);
  } catch {
    return "";
  }
};

/** What the aside does with each chat-only thing: `counterpart: <file> :: <text>`
 *  (the text must be in that file), ~~or `n/a: <why>`~~ (item 1192: an agent's reason no longer writes a gap off)
 *  `gap: <ASIDE_GAPS key>` (an open difference, listed for him, asideControls.ts), `his: <id>` (his answered
 *  blocker), `within: <key>` (a piece inside a decided branch) or `branch` (a branch whose pieces each have a row). Keys: `<file>: <condition>`
 *  for a gated branch, `<file>: <condition> > <Component>` for a component in
 *  one, `source.<field>` for a TranscriptSource field. */
const DECISIONS: Record<string, string> = {
  // --- the top bar and the right rail (item 1297a: scanned since 2026-12-15) ---
  'lib/TopBar.svelte: !T.aside && (T.runSign !== "idle" || T.modeText || T.continuedFrom || T.threadChipShown || T.mainable)': "branch",
  'lib/TopBar.svelte: !T.aside && (T.runSign !== "idle" || T.modeText || T.continuedFrom || T.threadChipShown || T.mainable) > ChatRunSign':
    "counterpart: lib/TopBar.svelte :: <ChatRunSign aside={T.aside} session={T.asideChat} />",
  // The chat's kind chip; an aside's bar has its own (item 605/657), opening the same card scoped to the aside.
  "lib/TopBar.svelte: else of T.aside": 'counterpart: lib/TopBar.svelte :: class="ns-chip model aside-kind"',
  // ~~"lib/RightRail.svelte: (!T.aside && app.activeSessionId) || T.ccShown" → `{#if T.ccShown}`~~ — 1297b (#13) widened
  // the gate to the aside's chat in the same condition: the actions row and Hand off the chat show beside an aside.
  "lib/RightRail.svelte: (!T.aside && app.activeSessionId) || T.ccShown || (T.aside && T.asideChat && T.asideChat === app.activeSessionId)":
    "counterpart: lib/RightRail.svelte :: (T.aside && T.asideChat && T.asideChat === app.activeSessionId)",
  "lib/RightRail.svelte: (!T.aside && app.activeSessionId) || (T.aside && T.asideChat && T.asideChat === app.activeSessionId)":
    'counterpart: lib/RightRail.svelte :: {T.aside ? "Hand off the chat" : "Hand off now"}',
  // Item 1297d (re-scan 2026-12-16): the Context view switch (#7) — built by 1297b as its own branch beside the chat's.
  "lib/RightRail.svelte: !T.aside && app.activeSessionId": "branch",
  "lib/RightRail.svelte: !T.aside && app.activeSessionId > ContextViewSwitch":
    "counterpart: lib/RightRail.svelte :: {:else if T.aside && asideCompacts(T.aside)}",
  // --- the composer (Composer.svelte) ---
  "lib/Composer.svelte: !aside && app.activeSessionId": "counterpart: lib/Composer.svelte :: {:else if aside && app.activeSessionId}",
  // ~~"n/a: the preview is the chat's dev server (430); an aside's `preview` tool reaches the same chat's preview, whose chip the chat shows"~~ — item 1192
  // ~~"gap: composerChips"~~ — item 1192b: the aside's box draws the chat's PreviewChip too.
  "lib/Composer.svelte: !aside && app.activeSessionId > PreviewChip": "counterpart: lib/Composer.svelte :: <!-- Item 1192b: the chat's preview in an aside's box too",
  "lib/Composer.svelte: !aside && app.activeSessionId > BrowserChip": "counterpart: lib/Composer.svelte :: <BrowserChip chat={asideBrowserSession(",
  // ~~"n/a: the message's usage cap (538) is set by the chat's brief hook, which an aside does not run (081)"~~ — item 1192
  // ~~"gap: composerChips"~~ — item 1192c (blocker 2501): the aside's box draws the chat's cap chip, read-only.
  "lib/Composer.svelte: !aside && app.activeSessionId > TurnCapChip": "counterpart: lib/Composer.svelte :: <TurnCapChip plain={classic()} readonly />",
  // ~~"n/a: see each component below"~~ — item 1192
  // Item 1292: the pending-changes strip (× per change) — the chat's and the aside thread's.
  "lib/Composer.svelte: !aside && app.activeSessionId > PendingChanges": "counterpart: lib/Composer.svelte :: aside={{ uid: aside.uid, since: aside.turns[0]?.startedAt ?? 0 }}",
  "lib/Composer.svelte: aside && !aside.draft && aside.uid && (asideChat ?? app.activeSessionId)": "branch",
  "lib/Composer.svelte: aside && !aside.draft && aside.uid && (asideChat ?? app.activeSessionId) > PendingChanges": "counterpart: lib/Composer.svelte :: <PendingChanges chat={app.activeSessionId}",
  "lib/Composer.svelte: else of aside": "branch",
  // ~~"n/a: an icon inside the chat's own controls below"~~ — item 1192
  "lib/Composer.svelte: else of aside > Icon": "within: lib/Composer.svelte: else of aside",
  "lib/Composer.svelte: else of aside > FilamentMark": "counterpart: lib/Composer.svelte :: <FilamentMark kind=\"aside\" />",
  // ~~"n/a: a council (149) seats several models on the chat's message; an aside is one question on the chat's warm cache (283: no council)"~~ — item 1192
  "lib/Composer.svelte: else of aside > CouncilPopover": "counterpart: lib/Composer.svelte :: onsend={(p) => void submitAsideCouncil(p)}",
  // ~~"n/a: a scheduled send (548) is the chat's next message at a time; an aside answers now (283: no schedule ▾)"~~ — item 1192
  "lib/Composer.svelte: else of aside > ScheduleMenu": "counterpart: lib/aside1056parity.dom.test.ts :: scheduleSend: (r) =>",
  // ~~"n/a: the note of a chat continued from a hand-off (086); an aside is never continued from one"~~ — item 1192
  // ~~"lib/Composer.svelte: !aside && handoff.noStartPromptChat … && !text": "gap: composerChips"~~ — item 1192c: the note's
  // branch is no longer the chat's alone (an aside's box in that chat says it too), so it has no key.
  // ~~"n/a: as its branch"~~ — item 1192
  "T.isChat && app.checkpoint && checkpointOwner(T.userIndexes, app.checkpoint) === item.index > Icon": "within: T.isChat && app.checkpoint && checkpointOwner(T.userIndexes, app.checkpoint) === item.index",
  // ~~"n/a: the layer that draws asides over the chat; an aside does not hold asides of its own"~~ — item 1192
  // ~~"gap: askAsideInAside"~~ — item 1220: an aside's pill opens a new aside (a card over the chat's layer, or a tab).
  "T.isChat > AsideLayer": "counterpart: lib/AsideTranscript.svelte :: const child = owner === app.activeSessionId ? draftAside(quote, null, aside) : draftAsideIn(owner, quote, aside);",
  // --- the shared transcript (Transcript.svelte / TranscriptClassic.svelte) ---
  // ~~"n/a: a checkpoint fork starts from the chat's own messages; an aside's exchanges are not the chat's log (104)"~~ — item 1192
  // ~~"gap: checkpoint"~~ — item 1192b: the aside's fork point draws the same line in the else-if beside it.
  "T.isChat && app.checkpoint && checkpointOwner(T.userIndexes, app.checkpoint) === item.index": "counterpart: lib/Transcript.svelte :: {:else if T.inAside && T.src.forkOwner === item.index}",
  // ~~"n/a: see each component below"~~ — item 1192
  "T.isChat": "branch",
  "T.isChat > AskHandBack": "counterpart: lib/asideAsk.svelte.ts :: resolveAsideApproval",
  // ~~n/a: "an aside … asks in its answer"~~ (struck 2026-11-30, item 1054: its answer's <ask> showed with no X).
  "T.isChat > TurnAskHost": "counterpart: lib/Transcript.svelte :: <TurnAskHost of={T.src.turnAsk} />",
  // ~~"n/a: the 85% stop line holds the chat's turn (189); an aside runs only while the chat's turn does not (the agent lock)"~~ — item 1192
  // ~~"gap: budgetStop"~~ — item 1192b: the condition reads `(T.isChat || T.src.budgetStop)`; an aside's tab sets it.
  "(T.isChat || T.src.budgetStop) && app.busy && app.budgetSession && app.turnBudget?.pending_since_ms": "counterpart: lib/AsideTranscript.svelte :: budgetStop: frame === \"full\"",
  "(T.isChat || T.src.budgetStop) && app.busy && app.budgetSession && app.turnBudget?.pending_since_ms > BudgetStopCard": "within: (T.isChat || T.src.budgetStop) && app.busy && app.budgetSession && app.turnBudget?.pending_since_ms",
  // ~~"n/a: as its branch"~~ — item 1192
  "T.isChat && app.busy && app.budgetSession && app.turnBudget?.pending_since_ms > BudgetStopCard": "within: T.isChat && app.busy && app.budgetSession && app.turnBudget?.pending_since_ms",
  "T.isChat && app.error": "counterpart: lib/AsideTranscript.svelte :: aside-stalled",
  // ~~"counterpart: lib/AsideTranscript.svelte :: rewind"~~ — item 1192
  // ~~"gap: rewoundWrites"~~ — item 1192d: since item 1153 this card is never drawn (every restore runs at once, `auto`);
  // an aside's Rewind puts its files back at once the same way, from its own calls (its fork keeps no snapshot).
  "T.isChat && app.rewindRestore && !app.rewindRestore.auto && app.rewindRestore.session === app.activeSessionId": "counterpart: lib/asideRewind.svelte.ts :: rewindAsideFiles(uid, ev.events, from)",
  // Item 1153: the card is its own component now (same decision as before).
  // ~~"n/a: the rewound files are the chat's checkpoints; an aside's changes go to the chat as a note (775)"~~ — item 1192
  // ~~"T.isChat > RewoundFilesCard": "gap: rewoundWrites"~~ — item 1192d: the condition reads `T.isChat || T.src.rewoundAside`.
  "T.isChat || T.src.rewoundAside": "counterpart: lib/AsideTranscript.svelte :: rewoundAside: aside.uid ?? null",
  "T.isChat || T.src.rewoundAside > RewoundFilesCard": "within: T.isChat || T.src.rewoundAside",
  // ~~"T.isChat && !app.connection && app.connectError && !app.connecting": "counterpart: lib/AsideTranscript.svelte :: An
  // aside is answered by Claude Code — connect it to ask"~~ — item 1297 (#9): words only, no Retry; an aside's tab now
  // draws the chat's card itself (`connectCard`).
  "(T.isChat || T.src.connectCard) && !app.connection && app.connectError && !app.connecting":
    "counterpart: lib/AsideTranscript.svelte :: connectCard: frame === \"full\"",
  // Item 1120: a ChatGPT (Codex) chat's plan-limit line. Asides run on Claude only (`engineCaps` asides).
  // ~~"n/a: the line is a ChatGPT chat's turn stopped by its plan limit; an aside never runs on ChatGPT (engineCaps: asides)"~~ — item 1192
  // ~~"T.isChat && codexLimitOf(app.activeSessionId)": "gap: chatgptOnly"~~ — item 1192c: a ChatGPT chat's aside draws the
  // line too, from its own exchange (blocker 2498's premise was false: such an aside runs on ChatGPT, codex/aside.rs).
  "T.isChat ? codexLimitOf(app.activeSessionId) : T.src.planLimit": "counterpart: lib/AsideTranscript.svelte :: planLimit: asking ? null",
  // ~~"n/a: dividers mark the chat's log (its compactions and cuts); an aside has no log of its own"~~ — item 1192
  // ~~logLines"~~ — his blocker 2499 (answered 2026-12-05 9:02 PM, "yeah sure").
  "T.isChat > ChatDividers": "his: 2499",
  // ~~"n/a: the chat's own session cut; an aside forks whatever the chat has"~~ — item 1192
  // ~~logLines"~~ — his blocker 2499 (answered 2026-12-05 9:02 PM, "yeah sure").
  "T.isChat > SessionCutNotice": "his: 2499",
  // ~~"counterpart: lib/Composer.svelte :: asideHit"~~ — item 1192
  // ~~"gap: keepWarmNotice"~~ — item 1192b: the line reads `T.chatId ?? T.src.warmChat`; an aside's is its chat's.
  "T.isChat > KeepWarmNotice": "counterpart: lib/AsideTranscript.svelte :: warmChat: open ? owner : null",
  // --- the TranscriptSource the aside hands the shared transcript ---
  "source.approvals": "counterpart: lib/AsideTranscript.svelte :: approvals: asideApprovals(",
  // ~~"n/a: an aside is not a chat; `runFrom` names the chat it belongs to"~~ — item 1192
  "source.chat": "counterpart: lib/AsideTranscript.svelte :: runFrom: { chat: owner",
  // ~~"n/a: an aside forks the chat's session and keeps no session of its own (081)"~~ — item 1192
  // ~~"gap: toolImages"~~ — item 1192d: the aside's fork writes no session file, so its translator keeps the images
  // from the stream (Rust `Translator::keep_images`, `AsideResult.tool_images`); the aside seeds them where the shared
  // tool rows look.
  "source.cliSession": "counterpart: lib/AsideTranscript.svelte :: seedToolImages(id, got)",
  // ~~"n/a: an aside's answer is drawn under the model it ran on once it lands (283); its composer's picker shows the pick meanwhile"~~ — item 1192
  // ~~"gap: liveModel"~~ — item 1192b: the aside hands its live model (AsideTranscript `liveModel:`).
  "source.liveModel": "counterpart: lib/AsideTranscript.svelte :: liveModel: asking ?",
  // ~~"n/a: the chat's picker; an aside's own is in its composer (283)"~~ — item 1192
  // ~~"gap: liveModel"~~ — item 1192b.
  "source.livePick": "counterpart: lib/AsideTranscript.svelte :: livePick: asking ?",
  // ~~"n/a: branch, fork and edit act on the chat's log; an aside's rewind/edit/retry are its `actions`"~~ — item 1192
  "source.chatActions": "gap: editReply",
};

/** Every chat-only branch of a Svelte file's markup: its condition and the components inside it. */
export function chatOnlyBranches(src: string): { cond: string; components: string[] }[] {
  // Item 1297d: markup comments out first — a struck gate quoted in one (RightRail's "~~`{#if !T.aside}`~~", 1297b's
  // note on the to-do panel) opened a branch that never closed, and kept the panel "chat-only" after it was built.
  const markup = src.slice(src.lastIndexOf("</script>") + 1).replace(/<!--[\s\S]*?-->/g, "");
  const out: { cond: string; components: string[] }[] = [];
  const stack: { cond: string; chatOnly: boolean; at: number }[] = [];
  const tok = /\{#if\s+([^}]*)\}|\{:else\s+if\s+([^}]*)\}|\{:else\}|\{\/if\}|<([A-Z][A-Za-z0-9]*)\b/g;
  // Item 1297a: `!T.aside` too — TopBar's and RightRail's gate (the 1297 audit found the agents chip and the to-do
  // panel missing there, where this scan never looked).
  const chatOnly = (c: string) => /\bT\.isChat\b/.test(c) || /(^|[^\w.!])!(T\.)?aside\b/.test(c);
  // Only a bare `aside` makes its else the chat's alone (`aside && x`'s else holds asides too).
  const positiveAside = (c: string) => /^\s*(T\.)?aside\s*$/.test(c);
  for (let m = tok.exec(markup); m; m = tok.exec(markup)) {
    if (m[1] !== undefined) {
      const cond = m[1].trim();
      stack.push({ cond, chatOnly: chatOnly(cond), at: out.length });
      if (chatOnly(cond)) out.push({ cond, components: [] });
    } else if (m[2] !== undefined) {
      const top = stack[stack.length - 1];
      if (top) {
        const cond = m[2].trim();
        top.chatOnly = chatOnly(cond);
        top.cond = cond;
        if (top.chatOnly) out.push({ cond, components: [] });
      }
    } else if (m[0] === "{:else}") {
      const top = stack[stack.length - 1];
      if (top) {
        top.chatOnly = positiveAside(top.cond);
        if (top.chatOnly) out.push({ cond: `else of ${top.cond}`, components: [] });
      }
    } else if (m[0] === "{/if}") {
      stack.pop();
    } else if (m[3]) {
      // The innermost chat-only branch holds it.
      for (let i = stack.length - 1; i >= 0; i--) {
        if (!stack[i].chatOnly) continue;
        const branch = [...out].reverse().find((b) => b.cond === stack[i].cond || b.cond === `else of ${stack[i].cond}`);
        if (branch && !branch.components.includes(m[3])) branch.components.push(m[3]);
        break;
      }
    }
  }
  return out;
}

/** The fields of the object literal after `anchor`, each with its value's text. */
export function objectFields(src: string, anchor: string): Record<string, string> {
  const start = src.indexOf("{", src.indexOf(anchor));
  let depth = 0;
  let end = start;
  for (let i = start; i < src.length; i++) {
    if (src[i] === "{" || src[i] === "(" || src[i] === "[") depth++;
    else if (src[i] === "}" || src[i] === ")" || src[i] === "]") depth--;
    if (depth === 0) {
      end = i;
      break;
    }
  }
  // Line comments out first: a comma in one would split a field.
  const body = src.slice(start + 1, end).replace(/(^|\s)\/\/[^\n]*/g, "$1");
  const fields: Record<string, string> = {};
  let d = 0;
  let cur = "";
  const flush = () => {
    const m = /^\s*(?:\/\/[^\n]*\n\s*)*([A-Za-z_]\w*)\s*:\s*([\s\S]*)$/.exec(cur);
    if (m) fields[m[1]] = m[2].trim();
    else {
      const short = /^\s*(?:\/\/[^\n]*\n\s*)*([A-Za-z_]\w*)\s*$/.exec(cur);
      if (short) fields[short[1]] = short[1];
    }
    cur = "";
  };
  for (const ch of body) {
    if ("{([".includes(ch)) d++;
    if ("})]".includes(ch)) d--;
    if (ch === "," && d === 0) flush();
    else cur += ch;
  }
  flush();
  return fields;
}

const EMPTY = /^(\[\]|null|false|\{\}|undefined)$/;

/** Every chat-only thing the window's code has, as decision keys. */
export function chatOnlyKeys(): string[] {
  const keys: string[] = [];
  for (const b of chatOnlyBranches(read("lib/Composer.svelte"))) {
    keys.push(`lib/Composer.svelte: ${b.cond}`);
    for (const c of b.components) keys.push(`lib/Composer.svelte: ${b.cond} > ${c}`);
  }
  for (const f of ["lib/Transcript.svelte", "lib/TranscriptClassic.svelte"])
    for (const b of chatOnlyBranches(read(f))) {
      keys.push(b.cond);
      for (const c of b.components) keys.push(`${b.cond} > ${c}`);
    }
  // Item 1297a: the chat's views outside the transcript — the top bar and the right rail.
  for (const f of ["lib/TopBar.svelte", "lib/RightRail.svelte"])
    for (const b of chatOnlyBranches(read(f))) {
      keys.push(`${f}: ${b.cond}`);
      for (const c of b.components) keys.push(`${f}: ${b.cond} > ${c}`);
    }
  const sources = read("lib/transcriptSource.svelte.ts");
  const chat = objectFields(sources.slice(sources.indexOf("export function chatSource()")), "return {");
  const aside = objectFields(read("lib/AsideTranscript.svelte"), "const source = $derived<TranscriptSource>(");
  for (const [k, v] of Object.entries(chat)) {
    if (EMPTY.test(v)) continue;
    if (!(k in aside) || EMPTY.test(aside[k])) keys.push(`source.${k}`);
  }
  return [...new Set(keys)];
}

/**
 * Item 1297a (2026-12-15): gaps the first scan of TopBar and RightRail found that an agent is building in the same
 * wave (w-1297b, from the 1297 audit's table) or that wait on the orchestrator — NOT a write-off: each row fails the
 * suite once its gate is gone ("remove the row"), and the list may only shrink (pinned below). Never add a row.
 */
const PENDING_1297: Record<string, string> = {
  // ~~the agents chip (#11)~~ — built by 1297b (f63c4a6c), row removed at the merge 2026-12-15.
  // ~~the Context view switch (#7) and Hand off now (#13)~~ — built by 1297b; decided above as counterparts (1297d, 2026-12-16).
  // ~~the to-do panel (#12)~~ — built by 1297b (`<TaskPanel column aside={T.aside} />`); the scan saw its gate only in
  // the comment that strikes it (rows removed 1297d, 2026-12-16).
  'lib/TopBar.svelte: !T.aside && (T.runSign !== "idle" || T.modeText || T.continuedFrom || T.threadChipShown || T.mainable) > ThreadChip':
    "the research-thread chip (281) — reads the open chat's events; found by this scan, not in the audit's table; for the orchestrator",
};
const PENDING_1297_MAX = 1;

describe("1297a: the top bar's and right rail's pending gaps only shrink", () => {
  it("each pending row is still a chat-only gate, and the list does not grow", () => {
    const keys = new Set(chatOnlyKeys());
    const stale = Object.keys(PENDING_1297).filter((k) => !keys.has(k) || k in DECISIONS);
    expect(stale, "built or decided: remove its PENDING_1297 row and lower PENDING_1297_MAX").toEqual([]);
    expect(Object.keys(PENDING_1297).length).toBeLessThanOrEqual(PENDING_1297_MAX);
  });
});

describe("919: every chat-only thing in the window has its aside behaviour decided", () => {
  it("the scan reads the code (it finds the gates it must)", () => {
    const keys = chatOnlyKeys();
    expect(keys.length).toBeGreaterThan(10);
    expect(keys).toContain("T.isChat > TurnAskHost");
    expect(keys).toContain("source.cliSession");
  });

  it("every chat-only branch, component and source field has a row", () => {
    const missing = chatOnlyKeys().filter((k) => !(k in DECISIONS) && !(k in PENDING_1297));
    expect(missing, `decide each in DECISIONS (asideParity919.test.ts): a counterpart in asides, an ASIDE_GAPS key, or his answered blocker`).toEqual([]);
  });

  it("every counterpart it names is there", () => {
    const flat = (t: string) => t.replace(/\s+/g, " ");
    const keys = new Set(chatOnlyKeys());
    const broken: string[] = [];
    for (const [k, v] of Object.entries(DECISIONS)) {
      if (!keys.has(k)) continue;
      const m = /^counterpart: (\S+) :: ([\s\S]+)$/.exec(v);
      const gap = /^gap: (\w+)$/.exec(v);
      const within = /^within: ([\s\S]+)$/.exec(v);
      if (gap) {
        if (!(gap[1]! in ASIDE_GAPS)) broken.push(`${k}: ${gap[1]} is not in ASIDE_GAPS`);
      } else if (within) {
        if (!(within[1]! in DECISIONS) || !/^(gap: |his: |counterpart: |branch$)/.test(DECISIONS[within[1]!]!)) broken.push(`${k}: within an undecided ${within[1]}`);
      } else if (v === "branch") {
        if (!Object.keys(DECISIONS).some((o) => o.startsWith(`${k} > `))) broken.push(`${k}: a branch with no pieces`);
      } else if (/^his: \d+$/.test(v)) {
        const id = v.slice(5);
        const dir = BLOCKERS.find((d) => existsSync(d));
        if (dir) {
          const f = readdirSync(dir).find((n: string) => n.startsWith(`${id}-`));
          if (!f || !/status:\s*answered/.test(readFileSync(dir + f, "utf8"))) broken.push(`${k}: blocker ${id} is not one of his answered ones`);
        }
      } else if (!m) broken.push(`${k}: not a decision (an agent's n/a no longer counts, item 1192): ${v}`);
      // Item 1223: whitespace-blind, so a formatter's line break (1203 split `<BrowserChip chat=…`) is not a lost counterpart.
      else if (m && !flat(readOr(m[1])).includes(flat(m[2]))) broken.push(`${k}: no counterpart — ${m[1]} lacks ${m[2]}`);
    }
    expect(broken).toEqual([]);
  });

  it("the parser follows else branches and nesting", () => {
    const b = chatOnlyBranches(
      `<script></script>{#if aside}<A />{:else}<B />{/if}{#if !aside && x}<C />{#if y}<D />{/if}{:else if aside}<E />{/if}`,
    );
    expect(b).toEqual([
      { cond: "else of aside", components: ["B"] },
      { cond: "!aside && x", components: ["C", "D"] },
    ]);
  });
});
