/**
 * Item 1115 (his bug, 2026-12-03: "no formatting is copied into the notes"
 * / "can u make sure all the formatting that can be copied in is copied in
 * … the same way normal text chats work"): copied HTML pasted into a note
 * as the Markdown the note editor draws (`noteEditor.ts` draws GFM — headings,
 * emphasis, strike, code, fenced code, lists, task boxes, tables, quotes,
 * rules, links, images — and KaTeX math), so the paste looks in the note as
 * it did where it was copied.
 *
 * Before, a paste with no `<img>` went in as the clipboard's plain text:
 * every heading, list and bold run a bare line. Item 860's walk
 * (`mathPaste.ts` `htmlNoteText`) carried only headings, tables, math and
 * images, and only ran when the copy held an image.
 *
 * Sources read here, each by its own clipboard shape:
 * - a web page in Chrome: ordinary tags (`h1`, `strong`, `ul`, `pre` with a
 *   `language-…` class, GitHub's task-list `<input type=checkbox>`);
 * - Google Docs: one `<b style="font-weight:normal" id="docs-internal-guid-…">`
 *   round everything, each run a `<span style="font-weight:700;
 *   font-style:italic; text-decoration:line-through; font-family:'Courier New'">`,
 *   checklists as `<li role="checkbox" aria-checked>`;
 * - Word: `<p class=MsoListParagraph style='mso-list:l0 level2 lfo1'>` for
 *   list items (the marker a `<span style='mso-list:Ignore'>`), `<b>`/`<i>`;
 * - math as TeX from KaTeX, MathJax and MathML (`mathPaste.ts` `formulaOf`).
 *
 * Null when the HTML carries nothing beyond plain lines, so such a paste
 * stays the clipboard's own plain text, character for character.
 */
import { cleanTex, formulaOf, parseHtml, type Child, type El } from "./mathPaste";

export type OnImage = (img: El) => string | null;

const isEl = (c: Child): c is El => typeof c !== "string";
const kids = (e: El): El[] => e.children.filter(isEl);

const SKIP = new Set(["head", "style", "title", "meta", "link", "template", "noscript", "button", "svg", "script", "select", "option"]);
const BLOCK = new Set([
  "p", "div", "section", "article", "header", "footer", "main", "nav", "aside", "address", "center", "form", "fieldset",
  "details", "summary", "figure", "figcaption", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "pre",
  "blockquote", "table", "thead", "tbody", "tfoot", "tr", "td", "th", "caption", "hr", "dl", "dt", "dd", "body", "html",
]);
const MONO = /(^|[\s,'"])(courier|courier new|consolas|menlo|monaco|monospace|roboto mono|source code pro|sf mono|jetbrains mono|fira code|fira mono|lucida console|ubuntu mono|inconsolata|andale mono)(['",;]|$)/i;

function styleOf(e: El): string {
  return (e.attrs.style ?? "").toLowerCase();
}
/** One CSS property's value from the element's own `style`, or null. Matches
 *  the property alone: `mso-bidi-font-weight` is not `font-weight`. */
function prop(e: El, name: string): string | null {
  const m = new RegExp(`(?:^|[;\\s"'])${name}\\s*:\\s*([^;]+)`).exec(styleOf(e));
  return m ? m[1].trim() : null;
}
function classes(e: El): string[] {
  return (e.attrs.class ?? "").split(/\s+/).filter(Boolean);
}
function hidden(e: El): boolean {
  const d = prop(e, "display");
  if (d && /^none\b/.test(d)) return true;
  if (/mso-list\s*:\s*ignore/i.test(e.attrs.style ?? "")) return true; // Word's drawn list marker
  return false;
}

/** Bold on (true), off (false) or as its parent (null). */
function boldOf(e: El): boolean | null {
  const w = prop(e, "font-weight");
  if (w) {
    if (/^(bold|bolder)/.test(w)) return true;
    const n = parseInt(w, 10);
    if (Number.isFinite(n)) return n >= 600;
    if (/^(normal|lighter)/.test(w)) return false;
  }
  if (e.tag === "b" || e.tag === "strong") return true;
  return null;
}
function italicOf(e: El): boolean | null {
  const s = prop(e, "font-style");
  if (s) return /^(italic|oblique)/.test(s);
  if (e.tag === "i" || e.tag === "em" || e.tag === "cite" || e.tag === "var") return true;
  return null;
}
function strikeOf(e: El): boolean | null {
  const d = prop(e, "text-decoration") ?? prop(e, "text-decoration-line");
  if (d) return d.includes("line-through") ? true : null;
  if (e.tag === "s" || e.tag === "strike" || e.tag === "del") return true;
  return null;
}
function codeOf(e: El): boolean {
  if (e.tag === "code" || e.tag === "kbd" || e.tag === "samp" || e.tag === "tt") return true;
  const f = prop(e, "font-family");
  return !!f && MONO.test(f);
}

function textOf(e: Child): string {
  return isEl(e) ? (SKIP.has(e.tag) || hidden(e) ? "" : e.children.map(textOf).join("")) : e;
}

/** Whether `e` holds a block element somewhere inside (Google Docs puts
 *  every paragraph inside one `<b>`). Memoised per walk. */
function makeHasBlock(): (e: El) => boolean {
  const memo = new Map<El, boolean>();
  const go = (e: El): boolean => {
    const have = memo.get(e);
    if (have !== undefined) return have;
    let r = false;
    for (const k of kids(e)) {
      if (SKIP.has(k.tag)) continue;
      if (BLOCK.has(k.tag) || go(k)) {
        r = true;
        break;
      }
    }
    memo.set(e, r);
    return r;
  };
  return go;
}

/** A link's address as a note keeps it, or null for one it cannot follow. */
export function cleanHref(href: string | undefined): string | null {
  if (!href) return null;
  let h = href.trim();
  // Google's redirect wrapper (Docs, search results): the real address is `q`.
  const g = /^https?:\/\/(?:www\.)?google\.[a-z.]+\/url\?(.*)$/i.exec(h);
  if (g) {
    const q = new URLSearchParams(g[1]).get("q") ?? new URLSearchParams(g[1]).get("url");
    if (q) h = q;
  }
  if (!/^(https?:|mailto:)/i.test(h)) return null;
  return h.replace(/ /g, "%20").replace(/\(/g, "%28").replace(/\)/g, "%29");
}

/** `s` wrapped in `mark`, the marks hugging the words (spaces stay outside). */
function wrap(s: string, mark: string): string {
  const m = /^(\s*)([\s\S]*?)(\s*)$/.exec(s)!;
  if (!m[2]) return s;
  return `${m[1]}${mark}${m[2]}${mark}${m[3]}`;
}

/** Inline code: a backtick run longer than any inside. */
function codeSpan(s: string): string {
  const t = s.replace(/\s+/g, " ");
  if (!t.trim()) return t;
  const longest = Math.max(0, ...(t.match(/`+/g) ?? []).map((r) => r.length));
  const ticks = "`".repeat(longest + 1);
  const pad = t.startsWith("`") || t.endsWith("`") ? " " : "";
  return `${ticks}${pad}${t}${pad}${ticks}`;
}

/** A fenced block: a fence longer than any backtick run in the body. */
function fence(body: string, lang: string): string {
  const longest = Math.max(0, ...(body.match(/^\s*`{3,}/gm) ?? []).map((r) => r.trim().length));
  const ticks = "`".repeat(Math.max(3, longest + 1));
  return `${ticks}${lang}\n${body}\n${ticks}`;
}

const LANG_CLASS = /^(?:language|lang|highlight-source|highlight|brush)-([\w+#.-]+)$/i;
/** The language a code block names (`language-py`, GitHub's `highlight-source-python`, `data-language`). */
function langOf(pre: El): string {
  const look = [pre, ...kids(pre).filter((k) => k.tag === "code"), pre.parent, pre.parent?.parent].filter(Boolean) as El[];
  for (const e of look) {
    const d = e.attrs["data-language"] ?? e.attrs["data-lang"] ?? e.attrs.lang;
    if (d && /^[\w+#.-]{1,20}$/.test(d) && e.tag !== "html") return d.toLowerCase();
    for (const c of classes(e)) {
      const m = LANG_CLASS.exec(c);
      if (m && m[1].toLowerCase() !== "none") return m[1].toLowerCase();
    }
  }
  return "";
}

/** A code block's text, line breaks kept: `<br>` and each line-element
 *  (`div`, `p`, `tr` — VS Code and many sites put one line per `div`). */
function preText(e: El): string {
  const out: string[] = [];
  const endsNl = () => {
    for (let i = out.length - 1; i >= 0; i--) if (out[i]) return out[i].endsWith("\n");
    return true;
  };
  const go = (x: El) => {
    for (const c of x.children) {
      if (!isEl(c)) {
        out.push(c.replace(/ /g, " "));
        continue;
      }
      if (SKIP.has(c.tag) || hidden(c)) continue;
      if (c.tag === "br") {
        out.push("\n");
        continue;
      }
      const line = c.tag === "div" || c.tag === "p" || c.tag === "tr" || c.tag === "li";
      if (line && !endsNl()) out.push("\n");
      go(c);
      if (line && !endsNl()) out.push("\n");
    }
  };
  go(e);
  return out.join("").replace(/\r\n?/g, "\n").replace(/^\n+/, "").replace(/\s+$/, "");
}

/** A `div` drawn as code (VS Code's copy, many sites' editors). */
function isPreLike(e: El): boolean {
  if (e.tag === "pre") return true;
  const ws = prop(e, "white-space");
  const f = prop(e, "font-family");
  return !!ws && /^pre/.test(ws) && !!f && MONO.test(f) && BLOCK.has(e.tag);
}

/** A task item's box: `[x]`, `[ ]`, or null when the item has none. */
function taskOf(li: El): string | null {
  const checked = (v: string | undefined) => v === "true" || v === "mixed";
  if (li.attrs.role === "checkbox" || li.attrs["aria-checked"] !== undefined) return checked(li.attrs["aria-checked"]) ? "[x]" : "[ ]";
  const box = findOwn(li, (x) =>
    (x.tag === "input" && (x.attrs.type ?? "").toLowerCase() === "checkbox") ||
    x.attrs.role === "checkbox" ||
    classes(x).some((c) => c === "checkbox-on" || c === "checkbox-off"),
  );
  if (!box) return null;
  if (box.tag === "input") return box.attrs.checked !== undefined ? "[x]" : "[ ]";
  if (box.attrs.role === "checkbox") return checked(box.attrs["aria-checked"]) ? "[x]" : "[ ]";
  return classes(box).includes("checkbox-on") ? "[x]" : "[ ]";
}
/** The first element under `e` matching `pred`, not looking into nested lists. */
function findOwn(e: El, pred: (x: El) => boolean): El | null {
  for (const k of kids(e)) {
    if (k.tag === "ul" || k.tag === "ol") continue;
    if (pred(k)) return k;
    const f = findOwn(k, pred);
    if (f) return f;
  }
  return null;
}

interface Marks {
  bold: boolean;
  italic: boolean;
  strike: boolean;
  link: boolean;
  /** Inside a heading: its weight is the heading's, not `**`. */
  heading: boolean;
}
const NO_MARKS: Marks = { bold: false, italic: false, strike: false, link: false, heading: false };

/** A block of the result; `tight` blocks next to each other part by one line, not a blank one. */
interface Block {
  text: string;
  tight: boolean;
}

function joinBlocks(bs: Block[]): string {
  let out = "";
  bs.forEach((b, i) => {
    if (i > 0) out += bs[i - 1].tight && b.tight ? "\n" : "\n\n";
    out += b.text;
  });
  return out;
}

/** Each line of `s` with `first` before the first and `rest` before the others. */
function indent(s: string, first: string, rest: string): string {
  return s
    .split("\n")
    .map((l, i) => (i === 0 ? first + l : l ? rest + l : l))
    .join("\n");
}

/**
 * The HTML as note Markdown, each `<img>` handed to `onImage` (it returns
 * what stands in its place, or null for nothing). Null when the paste
 * carries nothing beyond plain lines, and on any failure, so the paste goes
 * in as the clipboard's plain text.
 */
export function htmlToNoteMarkdown(html: string, onImage?: OnImage): string | null {
  if (!html || !html.trim()) return null;
  try {
    return convert(html, onImage);
  } catch {
    return null;
  }
}

function convert(html: string, onImage?: OnImage): string | null {
  // Item 814: bare table rows (a copy inside one table) read as the table.
  if (/<tr[\s>]/i.test(html) && !/<table[\s>]/i.test(html)) html = `<table>${html}</table>`;
  const root = parseHtml(html);
  const scripts = new Map<string, El>();
  const collect = (e: El) => {
    if (e.tag === "script" && /^math\/tex/i.test(e.attrs.type ?? "") && e.attrs.id) scripts.set(e.attrs.id, e);
    kids(e).forEach(collect);
  };
  collect(root);
  const hasBlock = makeHasBlock();
  /** Formatting written: none means the paste is plain lines. */
  let marks = 0;

  /** A formula element as TeX, or null when `e` is not one. */
  const formula = (e: El): { tex: string; display: boolean } | "skip" | null => {
    const f = formulaOf(e, scripts);
    if (f === null || f === "skip") return f;
    if (e.attrs.id?.endsWith("-Frame")) {
      const s = scripts.get(e.attrs.id.slice(0, -"-Frame".length));
      if (s) s.attrs["data-frame-seen"] = "1";
    }
    const tex = cleanTex(f.tex, f.display);
    return tex ? { tex, display: f.display } : "skip";
  };

  // ---- inline ---------------------------------------------------------------
  const inline = (children: Child[], m: Marks): string => {
    let out = "";
    for (const c of children) {
      if (!isEl(c)) {
        out += c.replace(/ /g, " ").replace(/\s+/g, " ");
        continue;
      }
      if (SKIP.has(c.tag) || hidden(c)) continue;
      const f = formula(c);
      if (f === "skip") continue;
      if (f) {
        marks++;
        if (f.display) out += `\n$$${f.tex}$$\n`;
        else out += `${/[A-Za-z0-9_$]$/.test(out) ? " " : ""}$${f.tex}$`;
        continue;
      }
      switch (c.tag) {
        case "br":
          out += "\n";
          continue;
        case "img": {
          const s = onImage?.(c) ?? null;
          if (s) {
            marks++;
            out += s;
          }
          continue;
        }
        case "input":
          continue;
        case "a": {
          const inner = inline(c.children, { ...m, link: true });
          const href = m.link ? null : cleanHref(c.attrs.href);
          if (!href || !inner.trim()) {
            out += inner;
            continue;
          }
          marks++;
          const words = inner.replace(/\s+/g, " ").trim();
          const lead = /^\s/.test(inner) ? " " : "";
          const trail = /\s$/.test(inner) ? " " : "";
          out += words === href || words === c.attrs.href?.trim() ? `${lead}${href}${trail}` : `${lead}[${words}](${href})${trail}`;
          continue;
        }
      }
      if (codeOf(c) && !hasBlock(c)) {
        const t = textOf(c).replace(/\u00a0/g, " ");
        if (!t.trim()) {
          out += t.replace(/\s+/g, " ");
          continue;
        }
        marks++;
        // The spaces round it stay outside the backticks.
        out += `${/^\s/.test(t) ? " " : ""}${codeSpan(t.trim())}${/\s$/.test(t) ? " " : ""}`;
        continue;
      }
      if (BLOCK.has(c.tag)) {
        // A block met inside a line (a `<p>` in a `<span>`): its own line.
        out += `\n${inline(c.children, m)}\n`;
        continue;
      }
      const b = m.heading ? null : boldOf(c);
      const i = italicOf(c);
      const s = strikeOf(c);
      const next: Marks = {
        ...m,
        bold: m.bold || b === true,
        italic: m.italic || i === true,
        strike: m.strike || s === true,
      };
      let inner = inline(c.children, next);
      if (s === true && !m.strike && inner.trim()) (inner = wrap(inner, "~~")), marks++;
      if (i === true && !m.italic && inner.trim()) (inner = wrap(inner, "*")), marks++;
      if (b === true && !m.bold && inner.trim()) (inner = wrap(inner, "**")), marks++;
      out += inner;
    }
    return out;
  };

  /** A run of inline content as a paragraph: lines trimmed, at most one blank between. */
  const paragraph = (run: Child[], m: Marks): string => {
    const lines = inline(run, m)
      .split("\n")
      .map((l) => l.replace(/^[ \t]+|[ \t]+$/g, ""));
    return lines.join("\n").replace(/\n{3,}/g, "\n\n").trim();
  };

  // ---- blocks ---------------------------------------------------------------
  const blocks = (e: El, m: Marks = NO_MARKS): Block[] => {
    const out: Block[] = [];
    let run: Child[] = [];
    // Inline content directly in a `div`/`li` is a line, tight to its neighbours.
    const tightRun = e.tag === "div" || e.tag === "li" || e.tag === "td" || e.tag === "th" || e.tag === "dd" || e.tag === "dt";
    const flush = () => {
      if (run.length === 0) return;
      const t = paragraph(run, m);
      run = [];
      if (t) out.push({ text: t, tight: tightRun });
    };
    const cs = e.children;
    for (let i = 0; i < cs.length; i++) {
      const c = cs[i];
      if (!isEl(c)) {
        run.push(c);
        continue;
      }
      if (SKIP.has(c.tag) || hidden(c)) continue;
      const f = formula(c);
      if (f === "skip") continue;
      if (f) {
        if (f.display) {
          flush();
          marks++;
          out.push({ text: `$$${f.tex}$$`, tight: false });
        } else run.push(c);
        continue;
      }
      // Word's list: consecutive `mso-list` paragraphs.
      if (c.tag === "p" && /mso-list\s*:\s*l\d/i.test(c.attrs.style ?? "")) {
        flush();
        const items: El[] = [c];
        let j = i + 1;
        for (; j < cs.length; j++) {
          const n = cs[j];
          if (!isEl(n)) {
            if (n.trim()) break;
            continue;
          }
          if (n.tag === "p" && /mso-list\s*:\s*l\d/i.test(n.attrs.style ?? "")) items.push(n);
          else break;
        }
        i = j - 1;
        const t = wordList(items, m);
        if (t) out.push({ text: t, tight: false });
        continue;
      }
      if (!BLOCK.has(c.tag)) {
        if (hasBlock(c)) {
          // An inline element round blocks (Google Docs' `<b>` round the whole copy).
          flush();
          out.push(...blocks(c, m));
        } else run.push(c);
        continue;
      }
      flush();
      const h = /^h([1-6])$/.exec(c.tag);
      if (h) {
        const t = paragraph(c.children, { ...m, heading: true }).replace(/\s*\n\s*/g, " ");
        if (t) {
          marks++;
          out.push({ text: `${"#".repeat(Number(h[1]))} ${t}`, tight: false });
        }
        continue;
      }
      if (isPreLike(c)) {
        const body = preText(c);
        if (body.trim()) {
          marks++;
          out.push({ text: fence(body, langOf(c)), tight: false });
        }
        continue;
      }
      switch (c.tag) {
        case "ul":
        case "ol": {
          const t = list(c, m);
          // A list inside an item sits right under the item's line.
          if (t) out.push({ text: t, tight: e.tag === "li" });
          continue;
        }
        case "li": {
          // A bare item (the copy started inside a list).
          const t = item(c, "-", m);
          if (t) out.push({ text: t, tight: true });
          continue;
        }
        case "blockquote": {
          const t = joinBlocks(blocks(c, m));
          if (t) {
            marks++;
            out.push({ text: t.split("\n").map((l) => (l ? `> ${l}` : ">")).join("\n"), tight: false });
          }
          continue;
        }
        case "hr":
          marks++;
          out.push({ text: "---", tight: false });
          continue;
        case "table": {
          const t = table(c, m);
          if (t) out.push(...t);
          continue;
        }
        case "dt": {
          const t = paragraph(c.children, m);
          if (t) {
            marks++;
            out.push({ text: `**${t.replace(/\s*\n\s*/g, " ")}**`, tight: true });
          }
          continue;
        }
      }
      out.push(...blocks(c, m));
    }
    flush();
    return out;
  };

  /** One list item: `marker` (and its box), its blocks under it. */
  const item = (li: El, marker: string, m: Marks): string => {
    const box = taskOf(li);
    const head = box ? `${marker} ${box} ` : `${marker} `;
    if (box) marks++;
    const body = joinBlocks(blocks(li, m));
    marks++;
    if (!body) return box ? head.trimEnd() : "";
    return indent(body, head, " ".repeat(marker.length + 1));
  };

  const list = (e: El, m: Marks): string => {
    const ordered = e.tag === "ol";
    let n = Number.parseInt(e.attrs.start ?? "1", 10);
    if (!Number.isFinite(n)) n = 1;
    const lines: string[] = [];
    for (const k of kids(e)) {
      if (SKIP.has(k.tag) || hidden(k)) continue;
      if (k.tag === "li") {
        const t = item(k, ordered ? `${n}.` : "-", m);
        n++;
        if (t) lines.push(t);
      } else if (k.tag === "ul" || k.tag === "ol") {
        // A list straight inside a list (Google Docs' nesting): under the item before it.
        const t = list(k, m);
        if (!t) continue;
        const prev = lines.length ? lines[lines.length - 1] : null;
        const width = prev ? (/^(\d+\.|-)/.exec(prev)?.[1].length ?? 1) + 1 : 0;
        const sub = indent(t, " ".repeat(width), " ".repeat(width));
        if (prev !== null) lines[lines.length - 1] = `${prev}\n${sub}`;
        else lines.push(sub);
      } else {
        const t = joinBlocks(blocks(k, m));
        if (t) lines.push(t);
      }
    }
    return lines.join("\n");
  };

  /** Word's list paragraphs: each one's level from `mso-list: lN levelK`, its
   *  number from the drawn marker (`1.`, `a)`, `·`). */
  const wordList = (ps: El[], m: Marks): string => {
    const widths: number[] = [];
    const lines: string[] = [];
    for (const p of ps) {
      const level = Math.max(1, Number(/level(\d+)/i.exec(p.attrs.style ?? "")?.[1] ?? 1));
      const ign = findAll(p, (x) => /mso-list\s*:\s*ignore/i.test(x.attrs.style ?? ""))[0];
      const drawn = ign ? ign.children.map(textOf).join("").replace(/[\s ]+/g, "") : "";
      const num = /^\(?(\d+)[.)]$/.exec(drawn);
      const marker = num ? `${num[1]}.` : "-";
      widths.length = level - 1;
      while (widths.length < level - 1) widths.push(2);
      const pad = " ".repeat(widths.reduce((a, b) => a + b, 0));
      widths.push(marker.length + 1);
      const t = paragraph(p.children, m).replace(/\s*\n\s*/g, " ");
      marks++;
      lines.push(`${pad}${marker} ${t}`);
    }
    return lines.join("\n");
  };

  const table = (t: El, m: Marks): Block[] | null => {
    const rows: El[] = [];
    const gather = (x: El) => {
      for (const k of kids(x)) {
        if (k.tag === "tr") rows.push(k);
        else if (k.tag !== "table") gather(k);
      }
    };
    gather(t);
    const grid = rows.map((r) => kids(r).filter((k) => k.tag === "td" || k.tag === "th"));
    const width = Math.max(0, ...grid.map((r) => r.length));
    if (width === 0) return null;
    // One cell: a box round content (Google Docs' code block, a layout table), not a table.
    if (grid.length === 1 && width === 1) return blocks(grid[0][0], m);
    const cells = grid.map((r) =>
      r.map((cell) =>
        joinBlocks(blocks(cell, m))
          .replace(/\s*\n\s*/g, " ")
          .trim()
          .replace(/\|/g, "\\|"),
      ),
    );
    marks++;
    const line = (r: string[]) => "| " + Array.from({ length: width }, (_, i) => r[i] ?? "").join(" | ") + " |";
    const caption = kids(t).find((k) => k.tag === "caption");
    const out: Block[] = [];
    if (caption) {
      const c = paragraph(caption.children, m);
      if (c) out.push({ text: c, tight: false });
    }
    out.push({
      text: [line(cells[0]), "|" + "---|".repeat(width), ...cells.slice(1).map(line)].join("\n"),
      tight: false,
    });
    return out;
  };

  const text = joinBlocks(blocks(root))
    .split("\n")
    .map((l) => l.replace(/[ \t]+$/, ""))
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
  if (marks === 0 || !text) return null;
  return text;
}

function findAll(e: El, pred: (x: El) => boolean, out: El[] = []): El[] {
  for (const k of kids(e)) {
    if (pred(k)) out.push(k);
    findAll(k, pred, out);
  }
  return out;
}

/**
 * Plain text that carries list marks a PDF or a page drew as glyphs
 * (`•`, `●`, `◦`, `▪`): those lines as Markdown list items, so they draw as
 * a list. Null when there are none (the paste stays as it came).
 */
export function plainBullets(plain: string): string | null {
  const BULLET = /^([ \t]*)([•●▪■◆◦○▫])[ \t\u00a0]+(?=\S)/;
  let n = 0;
  const out = plain
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((l) => {
      const b = BULLET.exec(l);
      if (!b) return l;
      n++;
      const sub = /[◦○▫]/.test(b[2]) || b[1].replace(/\t/g, "  ").length >= 2 ? "  " : "";
      return `${sub}- ${l.slice(b[0].length)}`;
    });
  return n === 0 ? null : out.join("\n");
}

/** VS Code's `vscode-editor-data` clipboard entry: the language the copy is in. */
export function vscodeMode(data: string): string | null {
  if (!data) return null;
  try {
    const m = (JSON.parse(data) as { mode?: unknown }).mode;
    return typeof m === "string" && m ? m : null;
  } catch {
    return null;
  }
}

/** Image addresses pasted as text: one per line, nothing else. */
const IMAGE_URL = /^https?:\/\/\S+\.(?:png|jpe?g|gif|webp|svg|avif)(?:[?#]\S*)?$/i;
export function imageUrls(plain: string): string[] | null {
  const lines = plain.trim().split(/\s*\n\s*/);
  if (lines.length === 0 || lines.length > 20 || !lines.every((l) => IMAGE_URL.test(l))) return null;
  return lines;
}

/**
 * Markdown source copied from a page that shows it raw (a raw `.md` on
 * GitHub, a `<pre>` of a README) arrives as one unlabelled `<pre>`; it is
 * the note's own kind of text, so it goes in as its source, drawn — not as
 * a code block. True when `plain` has Markdown's block marks on two lines.
 */
export function looksLikeMarkdown(plain: string): boolean {
  const marks = plain.split(/\r?\n/).filter((l) => /^(#{1,6} \S|\s*[-*+] \S|\s*\d+[.)] \S|> |```|\|.*\|\s*$|\s*[-*+] \[[ xX]\] )/.test(l));
  return marks.length >= 2;
}

/** Whether `md` is one code block with no language and nothing else. */
export function bareFence(md: string): boolean {
  const m = /^(`{3,})\n([\s\S]*)\n\1$/.exec(md);
  return !!m && !m[2].includes(`\n${m[1]}`);
}
