import { Marked, type MarkedExtension, type Token, type Tokens } from "marked";
import { liveFlags } from "./liveFlags";
import type { SessionEvent } from "./types";
import { refPlain } from "./refTag";

/**
 * The turn-end question (nightshift item 753, 2026-11-16): a turn that has to
 * end on a question for him ends on one tagged block,
 *
 *     <ask>
 *     The question, in full sentences.
 *     - The default answer
 *     - The other answer
 *     </ask>
 *
 * (`ASK_NOTE` in the service's `prompt.rs` tells every chat). The reply shows
 * the block as a quiet "Question for you" box; while it is the chat's last
 * word — no message of his after it — the transcript draws the question card
 * under it (`TurnAsk.svelte`, 712's `AskQuestions` with a click that sends),
 * and the Needs-you view lists it. A click sends the answer as his next
 * message and files it as an answered blocker (`needsBoard.svelte.ts`).
 *
 * The same rules as the hand-off tag (`handoffTag.ts`): read through one
 * tokenizer, so a tag inside a code fence or inline code is text, an unclosed
 * tag is text, and the last closed block wins.
 */

export const ASK_OPEN = "<ask>";
/** The box's label in a reply. */
export const ASK_LABEL = "Question for you";
/** The most answers a card draws; the prompt asks for one or two. */
export const ASK_MAX_OPTIONS = 4;

export interface Ask {
  question: string;
  /** The answers offered, the model's default first; may be empty (he types one). */
  options: string[];
}

interface AskToken extends Tokens.Generic {
  type: "ask";
  raw: string;
  ask: Ask;
}

// Item 1080 (his 2026-12-01 shot: "Should I make … ? - Yes, make both fixes - No, leave the repo as it is for now The
// researcher has reviewed …"): ~~`</ask>` had to end its line~~ — a reply whose next message's text runs straight on
// after `</ask>` (a subagent's hand-back woke the main thread mid-turn, and its new text joined the same segment with no
// break) failed this rule, and the whole block fell through as raw HTML: the tags dropped, the lines collapsed into
// one run-on paragraph. Text right after `</ask>` now starts the next block.
const BLOCK = /^ {0,3}<ask>[ \t]*\n?([\s\S]*?)<\/ask>[ \t]*(?:\n+|$|(?=\S))/;
const START = /^ {0,3}<ask>/m;
const OPTION = /^\s*(?:[-*•]|\d+[.)])\s+(.*\S)\s*$/;

/** The block's inside as a question and its answers: the lines before the
 *  first list line are the question (joined), each list line an answer, bold
 *  and backticks dropped. Null without a question. */
export function parseAsk(inner: string): Ask | null {
  const question: string[] = [];
  const options: string[] = [];
  // Item 993a: the box, the card and the Needs-you row draw these as plain words — a typed link is its name.
  for (const line of refPlain(inner).split("\n")) {
    const m = OPTION.exec(line);
    if (m) {
      const label = m[1].replace(/\*\*|__|`/g, "").trim();
      if (label && !options.includes(label) && options.length < ASK_MAX_OPTIONS) options.push(label);
    } else if (options.length === 0 && line.trim()) {
      question.push(line.trim());
    }
  }
  const q = question.join(" ").replace(/\*\*|__/g, "").trim();
  if (!q) return null;
  // Item 1081: an answer that is only a number ("- 1", "- Option 2") names a numbered choice in the question's
  // prose ("(1) keep the layout or (2) switch to tabs"): the card shows, and sends, that choice's words.
  const words: string[] = [];
  for (const o of options) {
    const w = numberedOption(q, o) ?? o;
    if (!words.includes(w)) words.push(w);
  }
  return { question: q, options: words };
}

const BARE_NUMBER = /^(?:option\s*|choice\s*|#)?(\d{1,2})[.):]?$/i;

/** Item 1081: a bare-number answer's words from the question's numbered prose — `"1. keep the layout"` —
 *  or null when the answer is not a bare number or the question names no such choice. */
export function numberedOption(question: string, label: string): string | null {
  const m = BARE_NUMBER.exec(label.trim());
  if (!m) return null;
  const n = m[1];
  const at = new RegExp(`(?:^|[\\s(\\[:])\\(?${n}[.):]\\)?\\s+(.+?)(?=[,;]?\\s+(?:or\\s+|and\\s+)?\\(?\\d{1,2}[.):]\\)?\\s|\\?|$)`).exec(question);
  if (!at) return null;
  const said = at[1].replace(/[\s,;.:—–-]+$/, "").replace(/\s+(?:or|and)$/i, "").trim();
  return said ? `${n}. ${said}` : null;
}

function escapeHtml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

export const askTag: MarkedExtension = {
  extensions: [
    {
      name: "ask",
      level: "block",
      start(src: string): number | undefined {
        const i = src.search(START);
        return i < 0 ? undefined : i;
      },
      tokenizer(src: string): AskToken | undefined {
        const m = BLOCK.exec(src);
        if (!m || m[1].includes(ASK_OPEN)) return undefined;
        const ask = parseAsk(m[1]);
        return ask ? { type: "ask", raw: m[0], ask } : undefined;
      },
      renderer(token: Tokens.Generic): string {
        const { question, options } = (token as AskToken).ask;
        const list = options.length
          ? `<ul class="nl-ask-o">${options.map((o) => `<li>${escapeHtml(o)}</li>`).join("")}</ul>`
          : "";
        return `<div class="nl-ask"><div class="nl-ask-h">${ASK_LABEL}</div><p class="nl-ask-q">${escapeHtml(question)}</p>${list}</div>\n`;
      },
    },
  ],
};

const askMarked = new Marked();
askMarked.use(askTag);

/** The last `<ask>` block of a reply; null when there is none (or only an
 *  unclosed or fenced one). */
export function extractAsk(text: string | null | undefined): Ask | null {
  if (!text || !text.includes(ASK_OPEN)) return null;
  let last: Ask | null = null;
  for (const t of askMarked.lexer(text) as Token[]) if (t.type === "ask") last = (t as unknown as AskToken).ask;
  return last;
}

/** A reply's words: its text blocks, in order. */
export function replyText(e: Extract<SessionEvent, { event: "assistant_message" }>): string {
  return e.blocks
    .map((b) => (b.type === "text" ? ((b as { text?: string }).text ?? "") : ""))
    .filter(Boolean)
    .join("\n\n");
}

/**
 * The question a chat is waiting on him with: its last message is a reply
 * that holds an `<ask>` block. Anything he sent after it answered it.
 * `index` is that reply's place in the log (the card's key).
 */
export function pendingAsk(events: readonly SessionEvent[]): { ask: Ask; index: number } | null {
  // Item 1154 (his words: "why does the question keep reverting to the odl version"): read the *live* log, as
  // the transcript draws it. A rewind (an edit of his answer, a stop and resend) leaves the reply with the
  // question last on screen while the raw log's last reply is a rewound one — ~~the card was not drawn, and the
  // reply's own box fell back to its open state (the old-looking box)~~ (item 1205, 2026-12-07: after a rewind
  // the question no longer comes back as the live card; its box holds the same Jarvis card, closed — see
  // `lastWord`). And a reply with no words (a tool call alone) is not the question's answer: the box's own rule
  // (`laterWords`) reads words only, so this does too.
  const last = lastWord(events);
  if (!last || last.dropped) return null;
  const e = events[last.index];
  if (e.event !== "assistant_message") return null;
  const ask = extractAsk(replyText(e));
  return ask ? { ask, index: last.index } : null;
}

/**
 * Item 1205 (his words: "Rewind doesn't remove an askuserquesiton that's happened since"; of a second rewind:
 * "now ask user question is showing up twice"): the chat's last message with words — his, or a reply with words
 * — read on the live log, and whether a message after it was dropped (rewound, or removed whole). A question
 * whose answer (or a later turn) a rewind or a Remove took away does not come back as the live "needs you" card
 * nor count as waiting on him: its reply's box keeps it, as the same card, closed, saying so (askSettled's
 * `rewoundAfter`). The message he rewound is back in his box; the card would be a second way to answer it.
 */
function lastWord(events: readonly SessionEvent[]): { index: number; dropped: boolean } | null {
  const evs = events as SessionEvent[];
  const live = liveFlags(evs);
  const removed = removedWhole(evs, live);
  let dropped = false;
  for (let i = evs.length - 1; i >= 0; i--) {
    const e = evs[i];
    const message = e.event === "user_message" || e.event === "assistant_message";
    if (!live[i] || removed[i]) {
      if (message) dropped = true;
      continue;
    }
    if (e.event === "user_message") return { index: i, dropped };
    if (e.event === "assistant_message" && replyText(e).trim()) return { index: i, dropped };
  }
  return null;
}

/** Item 1205: a message after the chat's last words was rewound or removed — the question those words may hold
 *  is not drawn as waiting (the phone's box reads this as the Mac's card reads `pendingAsk`). */
export function droppedSinceLastWord(events: readonly SessionEvent[]): boolean {
  return lastWord(events)?.dropped ?? false;
}

/** Events a live whole-event `elide` (Remove) took out, a later `unelide` winning — `edit.ts`'s `elideFlags`,
 *  repeated here because that module pulls in the app state. */
function removedWhole(events: SessionEvent[], live: boolean[]): boolean[] {
  const flags = events.map(() => false);
  events.forEach((e, i) => {
    if (!live[i] || (e.event !== "elide" && e.event !== "unelide") || e.block != null) return;
    for (const t of e.targets) if (t < flags.length) flags[t] = e.event === "elide";
  });
  return flags;
}

/** When he answered, as the blocker file says it: "2026-11-16 9:05 AM". */
export function answeredWhen(now: Date = new Date()): string {
  const p = (n: number) => String(n).padStart(2, "0");
  const h = now.getHours();
  return `${now.getFullYear()}-${p(now.getMonth() + 1)}-${p(now.getDate())} ${h % 12 || 12}:${p(now.getMinutes())} ${h < 12 ? "AM" : "PM"}`;
}
