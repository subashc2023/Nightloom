/**
 * Item 1155 (his report, 2026-12-04, a reply showing
 * `![Sample Exam 4](/Users/…/exam4/Exam 4-example.pdf)` as raw text): CommonMark
 * ends a link's target at the first space, so a local path holding one —
 * a Finder name like "Exam 4-example.pdf" — was no link at all, and the reply
 * drew its markdown. Models write these paths bare, never `<…>`-wrapped. This
 * inline tokenizer reads `![alt](path)` and `[text](path)` whose target is a
 * local path with spaces (balanced parentheses kept, an optional `"title"`
 * dropped) and hands marked the same `image` / `link` token its own tokenizer
 * would have, so every renderer downstream (1070's file card, 875's picture,
 * a link) treats it as any other. A target with no space is left to marked —
 * it already reads those, parentheses and `%20` included. A web URL, a target
 * on another line, or one in `<…>` is never claimed. Inside code it is never
 * asked (marked claims a code span before any inline extension sees it).
 */
import type { TokenizerAndRendererExtension, Tokens } from "marked";

/** `![alt](` or `[text](`; the label may hold one level of `[…]` and escapes. */
const HEAD = /^(!?)\[((?:\\[\s\S]|\[[^\]\n]*\]|[^\\[\]\n])*)\]\(/;
const SCHEME = /^[a-z][a-z0-9+.-]*:/i;
/** A target that is plainly a path: rooted, home, dot-relative, a file URL — or ends in a file's extension. */
const PATHLIKE = /^(?:\/|~\/|\.\.?\/|file:\/\/)/;
const EXT = /\.[A-Za-z0-9]{1,8}$/;

/** A link's target from `from` (just past its `(`) to its matching `)`: null when marked should read it itself. */
export function scanLocalTarget(src: string, from: number): { end: number; href: string; title: string | null } | null {
  let i = from;
  while (src[i] === " " || src[i] === "\t") i++;
  if (src[i] === "<") return null;
  const start = i;
  let depth = 0;
  for (; i < src.length; i++) {
    const c = src[i];
    if (c === "\n") return null;
    if (c === "\\") {
      i++;
      continue;
    }
    if (c === "(") depth++;
    else if (c === ")") {
      if (depth === 0) break;
      depth--;
    }
  }
  if (i >= src.length) return null;
  let inner = src.slice(start, i).trimEnd();
  let title: string | null = null;
  const t = /^(.*?)\s+"([^"\n]*)"$/.exec(inner);
  if (t) {
    inner = t[1];
    title = t[2];
  }
  if (!/\s/.test(inner)) return null;
  const href = inner.replace(/\\([!-/:-@[-`{-~])/g, "$1");
  if (href.startsWith("file://")) return { end: i + 1, href, title };
  if (SCHEME.test(href) || href.startsWith("//")) return null;
  if (!PATHLIKE.test(href) && !EXT.test(href)) return null;
  return { end: i + 1, href, title };
}

export const localLink: TokenizerAndRendererExtension = {
  name: "localLink",
  level: "inline",
  start(src: string) {
    const at = src.search(/!?\[/);
    return at < 0 ? undefined : at;
  },
  tokenizer(src: string) {
    const head = HEAD.exec(src);
    if (!head) return undefined;
    const target = scanLocalTarget(src, head[0].length);
    if (!target) return undefined;
    const raw = src.slice(0, target.end);
    const text = head[2];
    if (head[1] === "!") {
      const token: Tokens.Image = { type: "image", raw, href: target.href, title: target.title, text, tokens: this.lexer.inlineTokens(text) };
      return token;
    }
    this.lexer.state.inLink = true;
    const token: Tokens.Link = { type: "link", raw, href: target.href, title: target.title, text, tokens: this.lexer.inlineTokens(text) };
    this.lexer.state.inLink = false;
    return token;
  },
};

/**
 * Item 1155: the file an anchor's `href` names on this Mac — `/…`, `~/…`, a relative path or `file://…`,
 * percent-decoded — or null for anything else (a web link, `#`, a `mailto:`). A click on one opens the file
 * (`replyFileInline`); nowhere does it let the webview navigate to it (`App.svelte`).
 */
export function localHrefPath(href: string | null | undefined): string | null {
  if (!href) return null;
  let h = href.trim();
  // `file://`, or no scheme at all: in the app's webview any scheme-less href is a page of the app itself, never
  // wanted — it names a file (absolute, `~/`, or relative to the chat's folder).
  if (!/^file:\/\//i.test(h) && (h === "" || SCHEME.test(h) || h.startsWith("//") || /^[#?]/.test(h))) return null;
  try {
    h = decodeURI(h);
  } catch {
    // Not valid percent-encoding: as written.
  }
  return h.replace(/^file:\/\//i, "");
}

/** For `marked.use`. */
export const localLinks = { extensions: [localLink] };
