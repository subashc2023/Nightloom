/**
 * Item 1166 (extends 1127): in a reply's prose the same pairs he types as symbols are shown as symbols —
 * `->` →, `>=` ≥, `<=` ≤, `!=` ≠, `<-` ←, `<->` ↔, `=>` ⇒, `<=>` ⇔, `~=` ≈, `+-` ±. Done at render, on the text nodes of
 * the finished HTML (after markdown, KaTeX and the sanitizer), so the stored message is never edited and markdown
 * parsing is never disturbed. Never inside code (`code`, `pre`, `kbd`, `samp`), a link, KaTeX or MathML, an SVG,
 * a URL written in the text; `...` is left as three dots; numbers are never formatted. A pair part of a longer run
 * (`-->`, `==>`, `!==`, `<--`, `>>=`) stays as written. Copying a reply copies what is shown (`symbolizeSource`).
 */

/** One text's pairs, as the box does them while typing (longest first: `<=>` and `<->` before `<=` and `<-`). */
const PAIRS = new RegExp(
  [
    String.raw`(?<![<>=-])<=>(?![=>])`,
    String.raw`(?<![<>=-])<->(?![->])`,
    String.raw`(?<![-<])->`,
    String.raw`(?<![<>=-])=>`,
    String.raw`(?<![<>=])>=(?!=)`,
    String.raw`(?<![<>=])<=(?![=>])`,
    String.raw`(?<![!=<>])!=(?!=)`,
    String.raw`(?<![~=])~=(?!=)`,
    String.raw`(?<!<)<-(?![->])`,
    String.raw`\+-`,
  ].join("|"),
  "g",
);

const SYMBOL: Record<string, string> = {
  "<=>": "⇔",
  "<->": "↔",
  "->": "→",
  "=>": "⇒",
  ">=": "≥",
  "<=": "≤",
  "!=": "≠",
  "~=": "≈",
  "<-": "←",
  "+-": "±",
};

/** A URL written in text: never touched. */
const URLISH = /(\b(?:https?|ftp|file):\/\/[^\s"]+|\bwww\.[^\s"]+)/;

/** Plain text (real `<` and `>`) with the pairs made symbols, except inside a URL. */
export function symbolize(s: string): string {
  if (!/[<>=!~+-][<>=-]/.test(s)) return s;
  return s
    .split(URLISH)
    .map((part, i) => (i % 2 === 1 ? part : part.replace(PAIRS, (m) => SYMBOL[m] ?? m)))
    .join("");
}

const VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"]);
const SKIP = new Set(["code", "pre", "kbd", "samp", "a", "script", "style", "textarea", "svg", "math", "annotation"]);
const TAG = /(<!--[\s\S]*?-->|<\/?[a-zA-Z][^\s>/]*(?:"[^"]*"|'[^']*'|[^>"'])*>)/;

/** Whether an opening tag is one whose content is left alone (code-like, a link, KaTeX or a math error). */
function skipsTag(name: string, tag: string): boolean {
  if (SKIP.has(name)) return true;
  const cls = /\sclass=(?:"([^"]*)"|'([^']*)')/.exec(tag);
  return !!cls && /(^|\s)(katex[\w-]*|math[\w-]*)(\s|$)/.test(cls[1] ?? cls[2] ?? "");
}

/** Sanitized reply HTML with its prose text nodes' pairs made symbols. */
export function symbolizeHtml(html: string): string {
  if (!/[<>=!~+-][<>=-]|&[lg]t;/.test(html)) return html;
  const parts = html.split(TAG);
  const stack: { name: string; skip: boolean }[] = [];
  let skipDepth = 0;
  for (let i = 0; i < parts.length; i++) {
    const p = parts[i];
    if (i % 2 === 0) {
      if (skipDepth > 0 || !p) continue;
      // Only `<` and `>` are entities that matter to a pair; `&amp;` stays as it is.
      const plain = p.replace(/&lt;/g, "<").replace(/&gt;/g, ">");
      const out = symbolize(plain);
      if (out !== plain) parts[i] = out.replace(/</g, "&lt;").replace(/>/g, "&gt;");
      continue;
    }
    if (p.startsWith("<!--")) continue;
    const close = p.startsWith("</");
    const name = (/^<\/?([a-zA-Z][^\s>/]*)/.exec(p)?.[1] ?? "").toLowerCase();
    if (close) {
      let k = stack.length - 1;
      while (k >= 0 && stack[k].name !== name) k--;
      if (k < 0) continue;
      while (stack.length > k) if (stack.pop()!.skip) skipDepth--;
      continue;
    }
    if (VOID.has(name) || p.endsWith("/>")) continue;
    const skip = skipsTag(name, p);
    stack.push({ name, skip });
    if (skip) skipDepth++;
  }
  return parts.join("");
}

const FENCE = /^[ \t]*(```|~~~)/;
/** Inline code, a formula, a link target or a URL in a markdown line: never touched. */
const KEEP = /(`+[^`]*`+|\$\$[^$]*\$\$|\$[^$\n]+\$|\\\([^)]*\\\)|\]\([^)\s]*\)|<(?:https?|ftp|mailto):[^>\s]+>|\b(?:https?|ftp|file):\/\/[^\s"]+|\bwww\.[^\s"]+)/;

/** A reply's markdown source with the pairs made symbols outside code, formulas and URLs: what Copy gives. */
export function symbolizeSource(md: string): string {
  if (!/[<>=!~+-][<>=-]/.test(md)) return md;
  let fence = false;
  return md
    .split("\n")
    .map((line) => {
      if (FENCE.test(line)) {
        fence = !fence;
        return line;
      }
      if (fence) return line;
      return line
        .split(KEEP)
        .map((part, i) => (i % 2 === 1 ? part : symbolize(part)))
        .join("");
    })
    .join("\n");
}
