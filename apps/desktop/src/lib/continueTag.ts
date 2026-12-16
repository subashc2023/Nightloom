import type { MarkedExtension, Tokens } from "marked";

/**
 * Item 1287 (his words, 2026-12-15: "clearly I was seeing something that either wasn't meant for me … it's talking
 * about me in the third person"): a reply's `<continue-later>` line (543b, `chatResume.ts` `extractContinue`) is the
 * model's note to its own later run, which Nightloom reads at the turn's end and schedules. ~~Drawn as its bare text
 * (the sanitizer drops the unknown tag and keeps the words), in the chat and in an aside alike~~ — now a small
 * labelled note, so it reads as what it is: left for the continuation, not said to him. Same place as
 * `extractContinue` reads it: a tag that starts a line outside a code block; one shown inside a fence or inline code
 * stays text. ~~Every reply goes through `renderReply` (the chat, an aside, the phone's page)~~ — the phone's replies
 * go through `renderMarkdown`'s phone instance (item 1312 found it bare there); both instances use this, so all draw it alike.
 */

interface ContinueToken extends Tokens.Generic {
  type: "continueLater";
  raw: string;
  at: string;
  text: string;
}

const START = /^ {0,3}<continue-later[\s>]/m;
const BLOCK = /^ {0,3}<continue-later(?:\s+at\s*=\s*"([^"]*)")?\s*>([\s\S]*?)<\/continue-later>[ \t]*(?:\n+|$)/;

function escapeHtml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/** When the note says it goes, in words: `reset`, `weekly`, `+80m`, `06:35`. */
export function continueWhen(at: string): string {
  const a = at.trim().toLowerCase() || "reset";
  if (a === "reset") return "after the 5-hour reset";
  if (a === "weekly") return "after the weekly reset";
  const rel = /^\+(\d+(?:\.\d+)?)\s*(m|min|h)$/.exec(a);
  if (rel) return `in ${rel[1]} ${rel[2] === "h" ? "h" : "min"}`;
  return `at ${a}`;
}

export const CONTINUE_LABEL = "Note to itself for when Nightloom continues it";

export const continueTag: MarkedExtension = {
  extensions: [
    {
      name: "continueLater",
      level: "block",
      start(src: string): number | undefined {
        const i = src.search(START);
        return i < 0 ? undefined : i;
      },
      tokenizer(src: string): ContinueToken | undefined {
        const m = BLOCK.exec(src);
        if (!m) return undefined;
        return { type: "continueLater", raw: m[0], at: (m[1] ?? "reset").trim(), text: m[2].trim() };
      },
      renderer(token: Tokens.Generic): string {
        const t = token as ContinueToken;
        const text = t.text ? `<div class="continue-note-text">${escapeHtml(t.text)}</div>` : "";
        return (
          `<div class="continue-note" data-continue-at="${escapeHtml(t.at)}">` +
          `<div class="continue-note-label">${CONTINUE_LABEL} · ${escapeHtml(continueWhen(t.at))}</div>${text}</div>\n`
        );
      },
    },
  ],
};
