/**
 * Item 456: maths typed in plain text, offered back as LaTeX (`s^2` → `$s^2$`).
 *
 * The rules are the item-455 prototype's (nightshift-code
 * `notes/runner-design/455-math/`, measured there on 187 sentences: 0 of 53
 * unseen prose sentences fired, 64% of unseen maths converted whole), which is
 * why this is a suggestion he accepts and never an automatic rewrite.
 *
 * Two stages. Detection — the rules below — decides WHICH runs of words are
 * maths. Conversion turns a detected run into TeX with asciimath2tex (an
 * AsciiMath-to-TeX converter; AsciiMath is a plain-text maths notation such
 * as `sum_(i=1)^n` or `sqrt x`). AsciiMath cannot do the detecting itself: it
 * converts any input, so "a/b testing" would come back as
 * `\frac{a}{b} t e s t \in g`, and "choose" as `ch \infty se`.
 *
 * `findTypedMath(text)` returns the spans, each with its offsets, the text as
 * typed and the TeX; `applyTypedMath(text, spans)` wraps them as `$…$`.
 */

import AsciiMathParser from "asciimath2tex";
import katex from "katex";
import { findBareLatex } from "./bareLatex";
import { keepsSymbols, texSymbols } from "./mathFidelity";

export interface TypedMathSpan {
  /** Offsets into the text, the span as typed. */
  from: number;
  to: number;
  /** The text as typed: `s^2`, "s squared". */
  src: string;
  /** The TeX, without delimiters: `s^{2}`. */
  tex: string;
  /** Item 479: already LaTeX, typed without its dollars (`\sigma{1, 2, 4}`);
   *  `tex` is `src` (item 1208: `log_{10}` gets its backslash), and the offer is "Wrap as maths". */
  bare?: boolean;
  /** Item 479: a bare run that is its whole line — wrapped as `$$…$$`. */
  display?: boolean;
  /** Item 1327: a display run with bold/heading text glued to its end (`...)**Heading:**`); accepting puts that text
   *  on its own line, after the `$$...$$`. */
  split?: boolean;
  /** Item 490: a formula opened with `$` and never closed (`$O (1)`, what
   *  a cross-line accept used to leave); `tex` is the text after the `$`,
   *  and accepting adds only the closing `$`. */
  close?: boolean;
}

/** The delimited text a span is replaced with on accept: `$…$`, or `$$…$$`
 *  for a bare-LaTeX line (item 479). */
export function wrapTypedMath(s: TypedMathSpan): string {
  if (s.close) return `${s.src}$`;
  return s.display ? `$$${s.tex}$$${s.split ? "\n" : ""}` : `$${s.tex}$`;
}

/** Item 490: one chip per distinct formula. `span` is the first, `all`
 *  every occurrence (accepting or keeping the chip acts on all of them). */
export interface TypedMathGroup {
  span: TypedMathSpan;
  all: TypedMathSpan[];
  count: number;
}
export function groupTypedMath(spans: TypedMathSpan[]): TypedMathGroup[] {
  const by = new Map<string, TypedMathGroup>();
  for (const s of spans) {
    const k = `${s.src}\u0000${s.tex}\u0000${s.display ? 1 : 0}${s.close ? 1 : 0}`;
    const g = by.get(k);
    if (g) {
      g.all.push(s);
      g.count++;
    } else by.set(k, { span: s, all: [s], count: 1 });
  }
  return [...by.values()];
}

let parser: AsciiMathParser | null = null;
function am(src: string): string {
  parser ??= new AsciiMathParser();
  // Item 1249: AsciiMath reads a lone f or g as a function name and wraps the next token as its argument
  // (`f = 2x` → `f{=} 2 x`, `x = f + g` → `x = f{+} g`), which sets the operator as a plain symbol (no spacing).
  // A variable named f or g is just a letter; f(x) keeps its call.
  return parser.parse(src).replace(/(?<![\\A-Za-z])([fg])\{(?!\\left\b)([^{}]*)\}/g, "$1 $2");
}

const GREEK = new Set(
  "alpha beta gamma delta epsilon varepsilon zeta eta theta vartheta iota kappa lambda mu nu xi pi rho sigma tau upsilon phi varphi chi psi omega Gamma Delta Theta Lambda Xi Pi Sigma Phi Psi Omega".split(
    " ",
  ),
);
const FUNCS = new Set("sin cos tan sec csc cot log ln exp lim det".split(" "));
/** One-letter English words: never start a juxtaposition, never take "squared". */
const WEAK = new Set(["a", "A", "I"]);
/** Slash compounds that are prose, not fractions. */
const SLASH_PROSE = /^(and\/or|w\/o|w\/|s\/he|n\/a|i\/o|c\/o|tcp\/ip|a\/c|b\/w|y\/n)$/i;
const ORD: Record<string, string> = { second: "2", third: "3", fourth: "4", fifth: "5", nth: "n", kth: "k", mth: "m" };

const isNum = (s: string) => /^\d+(\.\d+)?$/.test(s);
const isLetter = (s: string) => /^[A-Za-z]$/.test(s);
/** dx, dy, dt */
const isDiff = (s: string) => /^d[a-z]$/.test(s);
/** A coefficient times letters: 3x, 4ac, 2Ax; not 2nd, 5th, 10am, 4px. */
const isCoef = (s: string) =>
  /^\d+[A-Za-z]{1,2}$/.test(s) && !/^\d+(st|nd|rd|th|am|pm|px|ms|kb|mb|gb|km|cm|mm|kg|lb|hz|ox|s|h|m|k)$/i.test(s);
function balanced(s: string): boolean {
  let d = 0;
  for (const c of s) {
    if (c === "(") d++;
    else if (c === ")") d--;
    if (d < 0) return false;
  }
  return d === 0;
}

// ---- protected regions: code, quotes, existing maths, URLs, paths, flags ----

export function protectedRanges(text: string): [number, number][] {
  const out: [number, number][] = [];
  const add = (re: RegExp) => {
    for (const m of text.matchAll(re)) out.push([m.index, m.index + m[0].length]);
  };
  add(/```[\s\S]*?(```|$)/g); // a fence, closed or still being typed
  add(/`[^`\n]*`/g);
  add(/^>.*$/gm); // a quoted passage is someone else's words
  add(/\$\$[\s\S]*?\$\$/g);
  add(/\\\([\s\S]*?\\\)|\\\[[\s\S]*?\\\]/g);
  add(/\$[^\s$][^$\n]*?[^\s$]\$|\$[^\s$]\$/g); // an existing inline formula
  add(/\$\d[\d,.]*/g); // prices
  add(/\b[a-z][a-z0-9+.-]*:\/\/\S+/gi);
  add(/\S+@\S+\.\S+/g);
  // Paths and flags — item 1249: not a power or a call ("e^(-14/3)/e^(-10/3)",
  // "-T/p^2"), and not a sign after an operator ("= -x/3").
  const notMaths = (re: RegExp) => {
    for (const m of text.matchAll(re)) if (!/[\^()]/.test(m[0])) out.push([m.index, m.index + m[0].length]);
  };
  notMaths(/(^|\s)(~?\.{0,2}\/\S+|\S+\/\S+\/\S*|\S+\/\S+\.[a-z]{1,5}\b)/gi); // paths
  notMaths(/(?<![=<>+*/(]\s?)(^|\s)--?[A-Za-z]\S*/g); // command-line flags
  // Item 1249: a line of C-family or JS code is code, not formulas — `for (int i = 0; i < n; i++)` offered `i = 0`,
  // `if (a[k] > max) max = a[k];` offered `a[k]`, `let total = a + b` offered `a + b`. Signs that are code, not maths:
  // a statement ending in `;`, an increment, a control word with its brackets and a body, a declaration of a word.
  for (const m of text.matchAll(/^.*$/gm)) {
    const l = m[0];
    if (
      (/;\s*$/.test(l) && /[=(]|\breturn\b/.test(l)) ||
      /\w\+\+\s*[;)]|--\s*[;)]/.test(l) ||
      /\b(?:for|while|if|switch)\s*\(.*\)\s*(?:\{|;|\w+\s*[+\-*/]?=[^=]|return\b)/.test(l) ||
      /^\s*(?:let|const|var)\s+[A-Za-z_]\w{2,}\s*=/.test(l)
    )
      out.push([m.index, m.index + l.length]);
  }
  add(/\b\d{1,4}[-/.]\d{1,2}[-/.]\d{1,4}\b/g); // dates
  add(/\b\d+\.\d+\.\d+\b/g); // versions
  // Item 490: a list marker at the start of a line ("4.", "2)", "-") is the
  // list's, never a formula's: "O(1)⏎4." once ran together as `O(1) 4`.
  add(/^[ \t]*(\d{1,3}[.)]|[-*+•])(?=[ \t]|$)/gm);
  // Item 688 (his bug, 2026-11-13): a Markdown table row is the table's —
  // its cell pipes read as absolute value (`| 3.2 |` offered as |3.2|).
  add(/^[ \t]*\|.*\|[ \t]*$/gm);
  // Item 687: a MIPS register (`$t0,`, `$ra`) is code, not a formula left open.
  add(/\$(zero|at|v[01]|a[0-3]|t\d|s\d|k[01]|gp|sp|fp|ra)(?=[\s,)?;:]|$)/gm);
  return out;
}

// ---- tokens --------------------------------------------------------------

interface Tok {
  s: string;
  from: number;
  to: number;
  prot: boolean;
  punct?: boolean;
  next?: string;
}

function tokenize(text: string, prot: [number, number][] = protectedRanges(text)): Tok[] {
  const inProt = (a: number, b: number) => prot.some(([p, q]) => a < q && b > p);
  const toks: Tok[] = [];
  // A prime is maths, not a closing quote: y'', f'(x).
  const primed = (x: string) => /^[A-Za-z]'+$/.test(x) || /^[A-Za-z]+'+\(/.test(x);
  for (const m of text.matchAll(/\S+/g)) {
    let s = m[0];
    let from = m.index;
    while (/^["'“‘]/.test(s)) (s = s.slice(1)), from++;
    let punct = false;
    while (/[.,;:?!"'”’]$/.test(s) && !primed(s) && !(s.endsWith("!") && /^[A-Za-z0-9)]+!$/.test(s) && s.length <= 3)) {
      s = s.slice(0, -1);
      punct = true;
    }
    if (!s) continue;
    // Item 1152 (his bug, 2026-12-04): an "=" typed onto a formula with no
    // spaces ("2^31/2^12=", asking for the answer; "2^50/2^12=2^", the answer
    // half typed) is its own operator — glued, it made the whole token
    // unreadable and the formula plain. Split only a token that is not
    // already maths whole ("i=1", "2^10=1024" stay one token), with one "="
    // and nothing of "==", "<=", ">=", "!=" (code and comparisons).
    const eq = /^([^=<>!]+)=([^=<>!]*)$/.exec(s);
    if (eq && balanced(s) && strongToken(s) === null) {
      const [, l, r] = eq;
      const at = from + l.length;
      toks.push({ s: l, from, to: at, prot: inProt(from, at), punct: false });
      toks.push({ s: "=", from: at, to: at + 1, prot: inProt(at, at + 1), punct: r ? false : punct });
      if (r) toks.push({ s: r, from: at + 1, to: at + 1 + r.length, prot: inProt(at + 1, at + 1 + r.length), punct });
      continue;
    }
    toks.push({ s, from, to: from + s.length, prot: inProt(from, from + s.length), punct });
  }
  const merged: Tok[] = [];
  for (let i = 0; i < toks.length; i++) {
    let t = toks[i];
    // A token that opens an unbalanced paren takes what follows: "O(n log n)".
    if (!t.prot && !balanced(t.s) && t.s.includes("(")) {
      let j = i;
      let s = t.s;
      while (j + 1 < toks.length && j - i < 6 && !balanced(s)) {
        j++;
        s = text.slice(t.from, toks[j].to);
      }
      // Re-take a closing paren that the punctuation strip removed.
      let to = t.from + s.length;
      while (!balanced(s) && text[to] === ")") (s += ")"), to++;
      if (balanced(s) && !toks.slice(i, j + 1).some((x) => x.prot)) {
        t = { s, from: t.from, to, prot: false, punct: toks[j].punct && to === toks[j].to };
        i = j;
      }
    }
    // "|x - 3|": an absolute value spread over several tokens.
    if (!t.prot && t.s.startsWith("|") && !t.s.slice(1).includes("|")) {
      for (let j = i + 1; j < toks.length && j - i < 6; j++) {
        if (toks[j].s.includes("|")) {
          const s = text.slice(t.from, toks[j].to);
          if (!toks[j].prot && (s.endsWith("|") || /\|[<>=]/.test(s))) {
            t = { s, from: t.from, to: toks[j].to, prot: false, punct: toks[j].punct };
            i = j;
          }
          break;
        }
      }
    }
    // A stray paren that no merge claimed: "(see x^2)".
    while (t.s.endsWith(")") && !balanced(t.s)) t = { ...t, s: t.s.slice(0, -1), to: t.to - 1 };
    while (t.s.startsWith("(") && !balanced(t.s)) t = { ...t, s: t.s.slice(1), from: t.from + 1 };
    if (t.s) merged.push(t);
  }
  return merged;
}

// ---- classifying one token -------------------------------------------------

/** An operand inside a compact token like "i=1", "x+y", "3x-4", "(a+b)". */
function compactOperand(p: string): boolean {
  if (!p) return false;
  if (isNum(p) || isLetter(p) || GREEK.has(p) || isDiff(p) || isCoef(p)) return true;
  if (/^\(.*\)$/.test(p)) return compactExpr(p.slice(1, -1)) !== null;
  return strongToken(p) !== null;
}

/** "x+y", "i=1", "x<=5": operands joined by operators with no spaces. */
function compactExpr(s: string): string | null {
  const parts = s.split(/(<=|>=|!=|->|[=<>+\-*|])/);
  if (parts.length < 3) return null;
  let letters = false;
  for (let k = 0; k < parts.length; k += 2) {
    if (!compactOperand(parts[k])) return null;
    // Item 1152: a power is maths without a letter — "2^31/2^12=2^19".
    if (/[A-Za-z^]/.test(parts[k])) letters = true;
  }
  return letters ? s : null;
}

function strongPow(p: string): boolean {
  const e = p.slice(1);
  if (/^\(.+\)$/.test(e) && balanced(e)) return true;
  return /^(\d{1,3}|[A-Za-z]|-1|T)$/.test(e);
}

/** A token that is maths on its own: its AsciiMath source, or null. */
function strongToken(s: string, t?: Tok): string | null {
  if (/[@#&\\$`]/.test(s)) return null;
  // |x - 3|, |x|^2
  if (/^\|.+\|/.test(s)) {
    const m2 = /^\|(.+)\|(.*)$/.exec(s);
    if (m2) {
      const inner = m2[1].replace(/\s+/g, "");
      const rest = m2[2].replace(/\s+/g, "");
      if ((compactOperand(inner) || compactExpr(inner)) && (!rest || compactExpr("0" + rest) || strongPow(rest))) return s;
    }
  }
  // Item 1208 (his bug, 2026-12-06): a named function with an index or a
  // power before its argument — log_2(10), log_b(x), log_{10}(100),
  // log_(10)(x), sin^2(x), sin^(-1)(x) — read as one word and stayed plain.
  // The index is short (a number, a letter, a letter and digit, or a
  // bracketed expression), so code names (log_level(x), cos_sim(a, b),
  // exp_backoff(3)) stay out. Braces become AsciiMath's parentheses.
  let m =
    /^([a-z]+)(?:_(\{[^{}]+\}|\([^()]+\)|\d{1,3}|[A-Za-z]\d?))?(?:\^(\{[^{}]+\}|\([^()]+\)|\d{1,2}|[A-Za-z]))?(\(.+\))(\^.+)?$/.exec(s);
  if (m && FUNCS.has(m[1]) && m[1] !== "det" && (m[2] || m[3]) && balanced(m[4]) && (!m[5] || strongPow(m[5]))) {
    const part = (p: string) => {
      if (!/^[{(]/.test(p)) return true;
      const inner = p.slice(1, -1);
      return /^[A-Za-z0-9]+$/.test(inner) || /^-\d{1,2}$/.test(inner) || compactExpr(inner.replace(/\s+/g, "")) !== null;
    };
    if ((!m[2] || part(m[2])) && (!m[3] || part(m[3]))) return s.replace(/[{}]/g, (c) => (c === "{" ? "(" : ")"));
  }
  // f(x), sin(x), sqrt(x), P(A|B), O(n log n), E[X], and powers of them: sin(x)^2
  m =/^([A-Za-z]+)'*(\(.*\)|\[.*\])(\^.+)?$/.exec(s);
  if (m && balanced(m[2].replace(/\[/g, "(").replace(/\]/g, ")"))) {
    const name = m[1];
    const inner = m[2].slice(1, -1);
    // Item 837 (his 834): a Greek name is a letter — as the argument
    // (`L(lambda)`, which read as a word and cost the whole line its offer)
    // and as the name (`Sigma(x)`, `Phi(z)`, `Gamma(n)`), capital or small.
    const words = inner.replace(/\b(log|ln|sin|cos|tan|exp)\b/g, "").replace(/[A-Za-z]+/g, (w) => (GREEK.has(w) ? "g" : w));
    const ok =
      name === "sqrt" ||
      FUNCS.has(name) ||
      ((name.length === 1 || name === "Var" || GREEK.has(name)) &&
        /^[A-Za-z0-9|,=+\- ^_()']+$/.test(inner) &&
        !/[A-Za-z]{3,}/.test(words));
    if (ok && (!m[3] || strongPow(m[3]))) return s;
  }
  // a primed variable: y', y''
  if (/^[A-Za-z]'+$/.test(s) && !WEAK.has(s[0])) return s;
  // y_hat, x_bar
  m = /^([A-Za-z]|[a-z]+)_(hat|bar)$/.exec(s);
  if (m && (isLetter(m[1]) || GREEK.has(m[1]))) return `${m[2]}(${m[1]})`;
  // slash fraction: X/Y (not 24/7, and/or, A/B testing)
  if (/^[^/]+\/[^/]+$/.test(s) && !SLASH_PROSE.test(s)) {
    const [a, b] = s.split("/");
    const side = (p: string) =>
      isNum(p) ||
      isLetter(p) ||
      isDiff(p) ||
      (/^\(.+\)$/.test(p) && balanced(p) && compactOperand(p)) ||
      /^[A-Za-z]\(.+\)$/.test(p) ||
      (strongToken(p) !== null && !p.includes("/"));
    const abTest = isLetter(a) && isLetter(b) && !!t?.next && /^(test|tests|testing|split|variant|variants)$/i.test(t.next);
    if (side(a) && side(b) && !(isNum(a) && isNum(b)) && !abTest) return s;
  }
  // (y - y_hat)^2: a bracketed expression raised to a power
  m = /^\((.+)\)(\^.+)$/.exec(s);
  if (m && balanced(`(${m[1]})`) && strongPow(m[2]) && compactExpr(m[1].replace(/\s+/g, ""))) return s;
  // powers: s^2, e^(i pi), A^T, 2^10, x^(n-1); not ^C
  if (/^[A-Za-z0-9]+\^/.test(s)) {
    const [base, ...rest] = s.split("^");
    const baseOk = isNum(base) || isLetter(base) || GREEK.has(base) || /^\d+[A-Za-z]$/.test(base);
    if (baseOk && rest.length === 1 && strongPow("^" + rest[0])) return s;
  }
  // subscripts: x_1, a_n, theta_0, a_(n-1), lim_(x->0); not file_name, __init__
  m = /^([A-Za-z]+)_(\(.+\)|[A-Za-z0-9]{1,3})(\^.+)?$/.exec(s);
  if (m && (isLetter(m[1]) || GREEK.has(m[1]) || FUNCS.has(m[1]) || m[1] === "sum" || m[1] === "int" || m[1] === "prod")) {
    const sub = m[2];
    const subOk = /^\(.+\)$/.test(sub)
      ? compactExpr(sub.slice(1, -1)) !== null || /^[A-Za-z0-9]+$/.test(sub.slice(1, -1))
      : /^(\d{1,3}|[A-Za-z]|[A-Za-z]{2}|[A-Za-z]\d)$/.test(sub) && sub.length !== 3;
    if (subOk && (!m[3] || strongPow(m[3]))) return s;
  }
  // factorial: n!
  if (/^([A-Za-z]|\d+)!$/.test(s) && !WEAK.has(s[0])) return s;
  // compact expressions: i=1, x+y, x<=5 (but not C++, x-ray, DEBUG=true, 1-2)
  if (compactExpr(s)) return s;
  return null;
}

type Kind = "STRONG" | "ATOM" | "GREEK" | "FUNC" | "OP" | "WORD";
interface Item {
  kind: Kind;
  from: number;
  to: number;
  am?: string;
  tex?: string;
  num?: boolean;
  weak?: boolean;
  diff?: boolean;
  coef?: boolean;
  spoken?: boolean;
  punct?: boolean;
  /** A word that looks like maths but was not understood: "t_(1/2)". */
  mathy?: boolean;
  /** Item 1152: a power still being typed, its exponent not yet there: "2^". */
  open?: boolean;
}
type Cls = Omit<Item, "from" | "to">;

function classify(t: Tok): Cls {
  const s = t.s;
  if (t.prot) return { kind: "WORD" };
  if (/^(=|\+|-|\*|<|>|<=|>=|!=|\/|->|\|)$/.test(s)) return { kind: "OP", am: s };
  if (GREEK.has(s)) return { kind: "GREEK", am: s };
  if (FUNCS.has(s)) return { kind: "FUNC", am: s };
  if (isNum(s)) return { kind: "ATOM", am: s, num: true };
  if (isLetter(s)) return { kind: "ATOM", am: s, weak: WEAK.has(s) };
  if (isDiff(s)) return { kind: "ATOM", am: s, diff: true };
  if (isCoef(s)) return { kind: "ATOM", am: s, coef: true }; // 3x (but "2x faster")
  const st = strongToken(s, t);
  if (st) return { kind: "STRONG", am: st };
  return { kind: "WORD" };
}

// ---- spoken phrases -> items -----------------------------------------------

const SPOKEN_OPS: [string[], string][] = [
  [["greater", "than", "or", "equal", "to"], ">="],
  [["less", "than", "or", "equal", "to"], "<="],
  [["not", "equal", "to"], "!="],
  [["greater", "than"], ">"],
  [["less", "than"], "<"],
  [["plus"], "+"],
  [["minus"], "-"],
  [["times"], "*"],
  [["equals"], "="],
  [["over"], "/"],
];

const operandItem = (it: Cls | undefined) => !!it && (it.kind === "ATOM" || it.kind === "GREEK" || it.kind === "STRONG");

function items(text: string, prot?: [number, number][]): Item[] {
  const toks = tokenize(text, prot);
  const cls = toks.map((t, k) => classify({ ...t, next: toks[k + 1]?.s.toLowerCase() }));
  const low = toks.map((t) => (t.prot ? "\u0000" : t.s.toLowerCase()));
  const at = (i: number, words: string[]) => words.every((w, k) => low[i + k] === w);
  const out: Item[] = [];
  const push = (kind: Kind, from: number, to: number, extra: Cls | Partial<Item>) => out.push({ ...extra, kind, from, to });
  let i = 0;
  while (i < toks.length) {
    const t = toks[i];
    const c = cls[i];
    // "square root of X", "cube root of X": the radicand is the whole typed
    // run that follows ("square root of b^2 - 4ac"), up to a word or a comma.
    let rooted = false;
    for (const [w, idx] of [["square", 2], ["cube", 3]] as const) {
      if (at(i, [w, "root", "of"]) && operandItem(cls[i + 3]) && !cls[i + 3].weak) {
        let j = i + 3;
        const parts = [cls[j].am];
        while (
          !toks[j].punct &&
          j + 2 < toks.length &&
          cls[j + 1].kind === "OP" &&
          (operandItem(cls[j + 2]) || cls[j + 2].coef)
        ) {
          parts.push(cls[j + 1].am, cls[j + 2].am);
          j += 2;
        }
        const x = parts.join(" ");
        push("STRONG", t.from, toks[j].to, { am: idx === 2 ? `sqrt(${x})` : `root(3)(${x})`, punct: toks[j].punct });
        i = j + 1;
        rooted = true;
        break;
      }
    }
    if (rooted) continue;
    // "sum from i=1 to n [of]", "integral from 0 to 1 of"
    const big = at(i, ["sum", "from"]) ? "sum" : at(i, ["integral", "from"]) ? "int" : null;
    if (big && low[i + 3] === "to" && toks[i + 4]) {
      const lo = toks[i + 2].s;
      const hi = toks[i + 4].s;
      const okLo = !toks[i + 2].prot && (isNum(lo) || isLetter(lo) || compactExpr(lo) !== null);
      const okHi = !toks[i + 4].prot && (isNum(hi) || isLetter(hi) || GREEK.has(hi) || hi === "infinity");
      if (okLo && okHi) {
        const h = hi === "infinity" ? "oo" : hi;
        let j = i + 5;
        if (low[j] === "of") j++;
        push("STRONG", t.from, toks[i + 4].to, { am: `${big}_(${lo})^(${h})` });
        i = j;
        continue;
      }
    }
    // X squared / cubed / to the power of N / to the Nth [power] / sub N / choose K
    if (operandItem(c) && !c.weak) {
      let j = i + 1;
      let src = c.am ?? "";
      let to = t.to;
      let tex: string | null = null;
      let changed = true;
      while (changed) {
        changed = false;
        if (low[j] === "squared" || low[j] === "cubed") {
          src = `${src}^${low[j] === "squared" ? 2 : 3}`;
          to = toks[j].to;
          j++;
          changed = true;
        } else if (at(j, ["to", "the", "power", "of"]) && operandItem(cls[j + 4])) {
          src = `${src}^(${cls[j + 4].am})`;
          to = toks[j + 4].to;
          j += 5;
          changed = true;
        } else if (at(j, ["to", "the"]) && toks[j + 2]) {
          const o = low[j + 2];
          const n = ORD[o] ?? /^(\d+)(st|nd|rd|th)$/.exec(o)?.[1];
          if (n !== undefined) {
            src = `${src}^(${n})`;
            to = toks[j + 2].to;
            j += 3;
            if (low[j] === "power") (to = toks[j].to), j++;
            changed = true;
          }
        } else if ((low[j] === "sub" || low[j] === "subscript") && operandItem(cls[j + 1])) {
          src = `${src}_(${cls[j + 1].am})`;
          to = toks[j + 1].to;
          j += 2;
          changed = true;
        } else if (low[j] === "choose" && operandItem(cls[j + 1])) {
          tex = `\\binom{${texOf(src)}}{${texOf(cls[j + 1].am ?? "")}}`;
          to = toks[j + 1].to;
          j += 2;
          break;
        }
      }
      if (j > i + 1) {
        push("STRONG", t.from, to, tex ? { tex, punct: toks[j - 1].punct } : { am: src, punct: toks[j - 1].punct });
        i = j;
        continue;
      }
    }
    // spoken operators
    const op = SPOKEN_OPS.find(([words]) => at(i, words));
    if (op) {
      push("OP", t.from, toks[i + op[0].length - 1].to, { am: op[1], spoken: true });
      i += op[0].length;
      continue;
    }
    push(c.kind, t.from, t.to, {
      ...c,
      punct: t.punct,
      mathy: c.kind === "WORD" && !t.prot && /[_^=]|\w\(/.test(t.s),
      open: c.kind === "WORD" && !t.prot && /^[A-Za-z0-9]+\^$/.test(t.s),
    });
    i++;
  }
  return out;
}

// ---- runs of items -> spans -------------------------------------------------

/** "2 pi r", "pi r^2", "A^T A", "n x^(n-1)", "P(B|A) P(A)", "i^2 dx", "delta x" */
function juxtaposable(a: Item, b: Item): boolean {
  if (a.weak && b.kind !== "STRONG") return false;
  if (b.kind === "WORD" || a.kind === "WORD") return false;
  if (b.diff) return a.kind === "STRONG" || a.kind === "ATOM" || a.kind === "GREEK";
  if (a.kind === "FUNC") return b.kind !== "OP";
  if (b.kind === "FUNC") return false;
  if (a.kind === "STRONG" || b.kind === "STRONG") return !(a.num && b.num) && !b.weak;
  if (a.kind === "GREEK" || b.kind === "GREEK") return !a.coef && !b.coef && !b.weak;
  return false;
}

function accept(run: Item[]): boolean {
  if (run.some((x) => x.kind === "STRONG")) return true;
  const hasOp = run.some((x) => x.kind === "OP");
  const hasVar = run.some((x) => (x.kind === "ATOM" && !x.num) || x.kind === "GREEK");
  if (hasOp && hasVar) {
    const operands = run.filter((x) => x.kind !== "OP");
    // "a + b" between two one-letter words is too thin.
    if (operands.every((x) => x.weak)) return false;
    if (operands.some((x) => x.coef) && !run.some((x) => x.am === "=" || x.am === "+" || x.am === "-")) return false;
    return true;
  }
  // "2 pi r", "delta x": a Greek letter beside an operand
  return run.length >= 2 && run.some((x) => x.kind === "GREEK");
}

function spansOf(its: Item[]): Item[][] {
  const spans: Item[][] = [];
  let cur: Item[] = [];
  // A run with an operator cut off either edge is half a formula
  // ("$w = w - \eta$ * grad", "$T(n)$ = 2T(n/2)"): dropped, never half-wrapped.
  // A spoken operator left dangling is only a word ("the game is over").
  let lead = false;
  /** `after`: the item that ended the run — undefined at the end of the line
   *  or at punctuation. */
  const flush = (after?: Item) => {
    let dangling = lead;
    // Item 1152 (his bug, 2026-12-04): a typed "=" that ends the run with
    // nothing after it on the line ("2^31/2^12 =", asking for the answer) or
    // only a prose word ("= about half") is not half a formula: the formula
    // before it is offered — with its "=" when the line ends there. So is one
    // whose answer is half typed ("= 2^", the exponent still to come). Only
    // when what precedes it is maths on its own (`accept` below), so this
    // offers nothing a prose word in the "=" 's place would not. A maths-shaped
    // word after it ("= 2T(n/2)") still means the formula runs on, unread: dropped.
    const last = cur[cur.length - 1];
    const asks =
      !!last &&
      last.kind === "OP" &&
      last.am === "=" &&
      !last.spoken &&
      cur.length >= 2 &&
      cur[cur.length - 2].kind !== "OP" &&
      (!after || (after.kind === "WORD" && (!after.mathy || !!after.open)));
    const eq = asks ? cur.pop()! : null;
    // Pop/shift first, then OR: `dangling ||= !cur.pop()…` skips the pop once
    // dangling is true and spins forever — "(n/2)^2 -> 4 * (" froze the app (item 647).
    while (cur.length && cur[cur.length - 1].kind === "OP") {
      const op = cur.pop()!;
      dangling = dangling || !op.spoken;
    }
    while (cur.length && cur[0].kind === "OP") {
      const op = cur.shift()!;
      dangling = dangling || !op.spoken;
    }
    if (cur.length && !dangling && accept(cur)) spans.push(eq && !after ? [...cur, eq] : cur);
    cur = [];
    lead = false;
  };
  for (let n = 0; n < its.length; n++) {
    const it = its[n];
    if (it.kind === "WORD") {
      flush(it);
      continue;
    }
    if (cur.length && cur[cur.length - 1].punct) flush();
    if (!cur.length) {
      if (it.kind !== "OP") cur.push(it);
      // An operator just after a word that is maths-shaped but not understood
      // ("t_(1/2) = …") also means the run is the tail of a formula.
      else if (!it.spoken && its[n - 1] && (its[n - 1].kind !== "WORD" || its[n - 1].mathy)) lead = true;
      continue;
    }
    const prev = cur[cur.length - 1];
    if (it.kind === "OP") {
      if (prev.kind === "OP") {
        flush(it);
        continue;
      }
      cur.push(it);
      continue;
    }
    // A one-letter word ("A", "I") after maths joins only when an operator
    // follows it: "A^T A = I", never "x^2 I think".
    const weakOk =
      !it.weak || prev.kind === "OP" || (prev.kind === "STRONG" && its[n + 1]?.kind === "OP" && !its[n + 1].spoken);
    if (prev.kind === "OP" || ((juxtaposable(prev, it) || (it.weak && prev.kind === "STRONG")) && weakOk)) {
      cur.push(it);
      continue;
    }
    flush(it);
    cur.push(it);
  }
  flush();
  return spans;
}

// ---- TeX ------------------------------------------------------------------

function tidy(tex: string): string {
  return tex
    .replace(/\{\\left \( (.*?) \\right \)\}/g, "($1)")
    .replace(/\\left \( /g, "(")
    .replace(/ \\right \)/g, ")")
    .replace(/\\left \\lvert /g, "|")
    .replace(/ \\right \\rvert/g, "|")
    .replace(/\\(log|ln|sin|cos|tan|exp)\{([^{}]*)\}/g, "\\$1 $2")
    .replace(/\s+/g, " ")
    .replace(/ '/g, "'")
    .trim();
}

/** Each pause re-reads the whole draft; its formulas are mostly the ones
 *  the last pause converted (about 0.4 ms each through AsciiMath). */
const texMemo = new Map<string, string>();
function texOf(src: string): string {
  let t = texMemo.get(src);
  if (t === undefined) {
    // Item 837: a capital Sigma / Pi with a running index under it
    // (`Sigma_(i=1)^n`) is the summation / product sign, not the letter
    // with limits set beside it. A bare `Sigma`, `Sigma_x`, `Sigma^2` keep
    // the letter he typed, capital for capital.
    const big = src.replace(/\b(Sigma|Pi)_\(([^()]*=[^()]*)\)/g, (_m, g: string, lim: string) => `${g === "Sigma" ? "sum" : "prod"}_(${lim})`);
    t = tidy(am(big.replace(/\b([A-Za-z])_(hat|bar)\b/g, "$2($1)")));
    if (texMemo.size >= 500) texMemo.clear();
    texMemo.set(src, t);
  }
  return t;
}

function texOfRun(run: Item[]): string {
  const parts: string[] = [];
  let buf: string[] = [];
  const take = () => {
    if (buf.length) parts.push(texOf(buf.join(" ")));
    buf = [];
  };
  for (let n = 0; n < run.length; n++) {
    const x = run[n];
    // AsciiMath binds "/" to the nearest simple term, so "P(A) / P(B)" parses
    // as P \frac{A}{P} (B); a call beside a spaced slash is grouped first.
    const bySlash = run[n - 1]?.am === "/" || run[n + 1]?.am === "/";
    if (bySlash && x.am && /^[A-Za-z]+\(.*\)$/.test(x.am)) {
      buf.push(`(${x.am})`);
      continue;
    }
    if (x.tex) {
      take();
      parts.push(x.tex);
    } else if (x.am) buf.push(x.am);
  }
  take();
  return parts.join(" ");
}

/**
 * Item 1167 (his "not sure why only one of these lines got math formatted"):
 * a line that is nothing but algebra — numbers (decimals, negatives), one-letter
 * variables and coefficients (0.5x, -4.5x, 4ac), function and Greek names,
 * operators, parentheses — with a relation (=, <, >, <=, >=, !=, ≤, ≥, ≠) or at
 * least two arithmetic operators, at least one digit and one variable. The token
 * reader alone saw "0.5x", "0.05(10", "-3.95" and "3.95/4.5" as words, so such a
 * line was plain or, where a run survived, half wrapped. Any word (two or more
 * letters that are not a name, a coefficient's letters or a unit) leaves the line
 * to the token reader: "x-ray in 3 - 4 days", "B-52", "5 - 6pm".
 */
function wholeLineMath(line: string): { from: number; to: number; src: string; tex: string } | null {
  // A list marker before the formula ("c. ", "2) ", "- ") stays outside it —
  // item 1249: and his question labels ("3b. ", "R1. ", "P1a. ", "#3. ").
  const lead = (LIST_MARK.exec(line) ?? /^\s*(?:[-*•]\s+)?/.exec(line)!)[0].length;
  let core = line.slice(lead).replace(/\s+$/, "");
  // A sentence's full stop or comma after the formula stays outside it.
  core = core.replace(/[.,;:]$/, "");
  if (!core || !/^[0-9A-Za-z.\s+\-*/^=<>!≤≥≠()]+$/.test(core)) return null;
  if (!/\d/.test(core) || !balanced(core)) return null;
  // Item 1249: "a. (6/10 * 4/9) b. (4/10 …)" — a sentence's or a list's full stop inside.
  if (/[A-Za-z\d]\.\s/.test(core)) return null;
  const relation = /<=|>=|!=|[=<>≤≥≠]/.test(core);
  const arith = (core.replace(/\s+/g, "").match(/[\w)][+\-*/^](?=[\w(.])/g) ?? []).length;
  if (!relation && arith < 2) return null;
  // Code, not algebra: "i++", "x--", "a ** b", "==", "->", "<<".
  if (/!(?!=)/.test(core) || /->|=>|==|<<|>>|\+\+|--|\*\*|\/\//.test(core)) return null;
  // A named call ("T(n)", "f(x)") is the token reader's to judge (item 1152's
  // "T(n) = 2T(n/2) + n" stays plain); a number before a paren is a product.
  for (const m of core.matchAll(/([A-Za-z]+)\s*\(/g)) if (!FUNCS.has(m[1]) && !GREEK.has(m[1]) && m[1] !== "sqrt") return null;
  let variable = false;
  for (const m of core.matchAll(/(\d*\.?\d*)([A-Za-z]+)/g)) {
    const [, num, letters] = m;
    if (FUNCS.has(letters) || GREEK.has(letters) || letters === "sqrt") {
      variable = true;
      continue;
    }
    if (letters.length === 1) {
      if (!WEAK.has(letters) || num) variable = true;
      continue;
    }
    // "4ac": a coefficient's two letters; never a unit ("6pm", "10km").
    if (letters.length === 2 && num && isCoef(num.replace(/^.*\./, "1") + letters)) {
      variable = true;
      continue;
    }
    return null;
  }
  if (!variable) return null;
  // Read as typed; "≤ ≥ ≠" (item 1166 types them) as their AsciiMath pairs.
  const src = core.replace(/≤/g, "<=").replace(/≥/g, ">=").replace(/≠/g, "!=");
  const tex = texOf(src);
  if (!rendersAsTex(tex)) return null;
  return { from: lead, to: lead + core.length, src: core, tex };
}

// ---- item 1249: whole formulas between prose words --------------------------
//
// His "ive asked so many times for the whole formatting situation to be
// significantly better" (2026-12-10), on `1.5 / √n` and `H_a > 4min.`: the token
// reader above knows tokens one at a time, so every formula built from parts it
// did not know (√, μ, x̄, ², 0.3^5, 4T(n/2), np, "4 x n/2") stayed plain or came
// out in pieces, and each past fix (1152, 1167, 1208) added one more part. This
// reader works on the line instead: it lexes it, cuts it at prose words, and
// offers each piece between two prose words that is a whole formula — balanced,
// no operator hanging off an edge, at least one maths signal (a variable or a
// name beside an operator, a power, a root, a subscript, a Greek letter, a bar or
// hat, a call like f(x)), and drawable by KaTeX. Arithmetic on numbers alone
// ("5/36", "6 + 5 + 4") is still not offered. Measured on 212 lines of his own
// typed maths (`typedMath1249.fixture.ts`).

/** A question label at the start of a line: "c. ", "2) ", "3b. ", "R1. ", "P1a. ", "#3: ". */
const LIST_MARK = /^\s*#?(?:[A-Za-z]{1,2}\d{0,2}[a-z]?|\d{1,2}[a-z]?)[.):]\s+/;

/** Two- and three-letter words he types as words, never as a product of variables. */
const STOP = new Set(
  "is it so to at of or if th st nd rd in on by be do go no up we me my he an as us am ok oh hi uh um lo and the for but not you are was can its had has his her our out all any how who why yes yet too now new one two few may got get let did per via vs etc im id ive cuz bro lol idk tho jus wtv rn ngl ur ya yo eh ah na nah huh ima tf wtf fr lmk pls plz thx ty bc rly lowk gon wan see say use set try put run end top low big off own way add sub mul div mov neg".split(
    " ",
  ),
);
/** Letters glued after a number that are its unit, not a variable: 4min, 2GB, 10ns, 6pm. */
const UNITS =
  /^(?:st|nd|rd|th|am|pm|px|pt|em|ms|ns|us|s|sec|secs|min|mins|hr|hrs|h|m|k|kb|mb|gb|tb|b|bit|bits|byte|bytes|km|cm|mm|kg|lb|lbs|hz|khz|mhz|ghz|ox|mil|bil|x)$/i;
/**
 * Item 1249: statistics names he types in lower case (`√a*var^2`, `std/√n`): a name, drawn as text, when an operator
 * is glued to it; spaced ("the std using…") it is a prose word.
 */
const STAT_NAMES = new Set(["var", "std", "sd", "se", "cov", "stdev"]);
const gluedOp = (x: { k: string; s: string; from: number; to: number } | undefined, at: number) =>
  !!x && x.k === "op" && /^[*/^·×÷]$/.test(x.s) && (x.to === at || x.from === at);
/**
 * Item 1249: "or" / "and" between two events inside a probability, `P(S or J)`, `P(A and B | C)`: the events are
 * single capitals, and the bracket round them is P's (or Pr's), glued.
 */
function inProbability(L: { k: string; s: string; from: number; to: number }[], i: number): boolean {
  const side = (d: 1 | -1) => {
    let j = i + d;
    while (L[j]?.k === "ws") j += d;
    return L[j];
  };
  const ev = (y?: { k: string; s: string }) => !!y && y.k === "id" && /^[A-Z]$/.test(y.s);
  if (!ev(side(-1)) || !ev(side(1))) return false;
  let d = 0;
  for (let j = i - 1; j >= 0; j--) {
    if (L[j].k === "close") d++;
    else if (L[j].k === "open" && d-- === 0) return L[j].s === "(" && /^(P|Pr)$/.test(L[j - 1]?.s ?? "") && L[j - 1].to === L[j].from;
  }
  return false;
}
/** Across that operator: maths (a number, root, letter, Greek, bracket, power), not another word. */
const mathAcross = (y: { k: string; s: string } | undefined) =>
  !!y && y.k !== "ws" && y.k !== "other" && !(y.k === "id" && /^[A-Za-z]{2,}$/.test(y.s) && !GREEK.has(y.s));
/** Names read as names, never as a product of letters. */
const NAMES = new Set(["sqrt", "ceil", "floor", "max", "min", "mod", "Var", "Cov", "choose"]);
const GREEK_CHAR: Record<string, string> = {
  α: "alpha", β: "beta", γ: "gamma", δ: "delta", ε: "epsilon", ζ: "zeta", η: "eta", θ: "theta", ι: "iota", κ: "kappa",
  λ: "lambda", μ: "mu", ν: "nu", ξ: "xi", π: "pi", ρ: "rho", σ: "sigma", τ: "tau", υ: "upsilon", φ: "phi", χ: "chi",
  ψ: "psi", ω: "omega", Γ: "Gamma", Δ: "Delta", Θ: "Theta", Λ: "Lambda", Ξ: "Xi", Π: "Pi", Σ: "Sigma", Φ: "Phi",
  Ψ: "Psi", Ω: "Omega",
};
const SUP: Record<string, string> = { "⁰": "0", "¹": "1", "²": "2", "³": "3", "⁴": "4", "⁵": "5", "⁶": "6", "⁷": "7", "⁸": "8", "⁹": "9" };
const OP_AM: Record<string, string> = {
  "→": "->", "≤": "<=", "≥": ">=", "≠": "!=", "±": "+-", "×": "xx", "·": "*", "÷": "-:", "~": '"§sim"', "−": "-",
};

type LexKind = "tex" | "num" | "id" | "greek" | "root" | "sup" | "op" | "open" | "close" | "comma" | "colon" | "dots" | "prime" | "ws" | "code" | "other";
interface Lex {
  k: LexKind;
  s: string;
  from: number;
  to: number;
  /** id: what it is here. */
  role?: "var" | "name" | "call" | "prod" | "word" | "unit" | "text" | "setop";
  /** id: a bar or hat typed as a combining mark: x̄, p̂. */
  deco?: "bar" | "hat";
}

const LEX =
  /(\d+(?:\.\d+)?)|([A-Za-z]+\d*)([̄̅̂]?)|([Α-Ωα-ω])|(√)|([⁰¹²³⁴-⁹]+)|(==|\+\+|--(?!>)|\*\*|<<|>>|&&|\|\||=>|\/\/|[+\-*/]=)|(->|<=|>=|!=|\+-|[→≤≥≠±×·÷~−=<>+\-*/^_|])|([([])|([)\]])|(,)|(:)|(\.\.\.|…)|(\s+)|(.)/gu;

/** A prime, not an apostrophe: y', ab'+c, A_1'; never it's, don't. */
function isPrime(out: Lex[], at: number): boolean {
  const p = out[out.length - 1];
  if (!p || p.to !== at) return false;
  if (p.k === "close" || p.k === "prime" || p.k === "greek") return true;
  if (p.k === "num") return out[out.length - 2]?.k === "op" && out[out.length - 2].s === "_";
  return p.k === "id" && p.s.length <= 2 && !STOP.has(p.s.toLowerCase());
}

function lexLine(line: string): Lex[] {
  const out: Lex[] = [];
  for (const m of line.matchAll(LEX)) {
    const from = m.index;
    const to = from + m[0].length;
    const s = m[0];
    let k: LexKind;
    if (m[1]) k = "num";
    else if (m[2]) k = "id";
    else if (m[4]) k = "greek";
    else if (m[5]) k = "root";
    else if (m[6]) k = "sup";
    else if (m[7]) k = "code";
    else if (m[8]) k = "op";
    else if (m[9]) k = "open";
    else if (m[10]) k = "close";
    else if (m[11]) k = "comma";
    else if (m[12]) k = "colon";
    else if (m[13]) k = "dots";
    else if (m[14]) k = "ws";
    else if (s === "'" && isPrime(out, from) && !/^s(?![A-Za-z0-9_])/.test(line.slice(to))) k = "prime";
    else k = "other";
    const x: Lex = { k, s: m[2] ?? s, from, to };
    if (m[3]) x.deco = m[3] === "̂" ? "hat" : "bar";
    out.push(x);
  }
  // What each word is here.
  const near = (i: number, d: 1 | -1) => {
    let j = i + d;
    while (out[j]?.k === "ws" || out[j]?.k === (d < 0 ? "open" : "close")) j += d;
    return out[j];
  };
  const operandStart = (x?: Lex) => !!x && (x.k === "num" || x.k === "open" || x.k === "greek" || x.k === "root" || (x.k === "id" && (x.s.length === 1 || GREEK.has(x.s))));
  const ctxOp = (x?: Lex) => !!x && ((x.k === "op" && x.s !== "/" && x.s !== "|") || x.k === "root");
  out.forEach((x, i) => {
    if (x.k !== "id") return;
    const s = x.s;
    const prev = out[i - 1];
    const next = out[i + 1];
    const gluedCall = next?.k === "open" && next.s === "(" && next.from === x.to;
    if (prev?.k === "other" && prev.s === "'" && prev.to === x.from) x.role = "word"; // the s of it's
    else if ((s === "or" || s === "and") && inProbability(out, i)) x.role = "setop"; // item 1249: P(S or J)
    else if (prev?.k === "num" && prev.to === x.from) {
      // 4min, 2GB: a unit; 4T, 2n, 4ac, 2ln: a coefficient.
      if (UNITS.test(s) && !(s === "x" && gluedCall)) x.role = "unit";
      else if (/^[A-Za-z]{1,2}$/.test(s) || FUNCS.has(s) || GREEK.has(s)) x.role = FUNCS.has(s) || GREEK.has(s) ? "name" : "var";
      else x.role = "unit";
    } else if (prev?.k === "op" && prev.s === "_" && prev.from === out[i - 2]?.to && /^[A-Za-z]+$/.test(out[i - 2]?.s ?? "") && (s.length <= 2 || /^(hat|bar)$/.test(s)))
      x.role = "var"; // a subscript: H_a, t_pd, x_bar; not P_from, I_type
    else if (GREEK.has(s)) x.role = "name";
    else if (FUNCS.has(s) || NAMES.has(s)) {
      // A function name is one only with its argument: "ln(0.1)", "n log n"
      // — never "take ln of both sides", "max always", "10000001 (exp)".
      const arg =
        gluedCall ||
        (next?.k === "op" && (next.s === "_" || next.s === "^") && next.from === x.to) ||
        operandStart(near(i, 1));
      const infix = s === "mod" || s === "choose";
      x.role = arg && (!infix || isOperandLike(near(i, -1))) ? "name" : "word";
    }
    else if (STAT_NAMES.has(s.toLowerCase()) && ((gluedOp(prev, x.from) && mathAcross(out[i - 2])) || (gluedOp(next, x.to) && mathAcross(out[i + 2]))))
      x.role = "text"; // √a*var^2, std/√n; not "sd/se"
    else if (/^[A-Za-z]$/.test(s)) x.role = "var";
    else if (/^[A-Za-z]\d{1,2}$/.test(s)) x.role = next?.k === "op" && next.s === "_" ? "word" : "var"; // x1, t0; not x86_64
    else if (gluedCall && /^[A-Z][A-Za-z]{1,4}$/.test(s)) x.role = "call"; // SD(X+Y), Binom(5, 0.7)
    else if (gluedCall && /^[a-z][A-Z]$/.test(s)) x.role = "prod"; // item 1249: aT(n/b), as 4T(n/2)
    else if (/^[a-z]{2}$/.test(s) && !STOP.has(s) && (ctxOp(near(i, -1)) || ctxOp(near(i, 1)))) x.role = "prod"; // np < 10, T=pn
    else x.role = "word";
  });
  return out;
}

const isOperandLike = (x?: Lex) => !!x && (x.k === "num" || x.k === "close" || x.k === "id" || x.k === "greek");
const isOperand = (x: Lex) => x.k === "tex" || x.k === "num" || x.k === "greek" || x.k === "dots" || (x.k === "id" && x.role !== "word" && x.role !== "unit");

/** The AsciiMath for lexemes `a..b` (inclusive), or null when it cannot be read. */
function segAm(L: Lex[], a: number, b: number, wrapped = new Set<number>()): { am: string; signal: boolean; operands: Lex[] } | null {
  let am = "";
  let signal = false;
  const operands: Lex[] = [];
  const operandEnd = (i: number): number => {
    // The atom starting at i: a bracket group, or one lexeme (with its call parens).
    if (L[i]?.k === "open") {
      let d = 0;
      for (let j = i; j <= b; j++) {
        if (L[j].k === "open") d++;
        else if (L[j].k === "close" && --d === 0) return j;
      }
      return -1;
    }
    if (L[i] && (isOperand(L[i]) || L[i].k === "root")) {
      if (L[i].k === "root") return operandEnd(i + 1);
      if (L[i].k === "id" && L[i + 1]?.k === "open" && L[i + 1].from === L[i].to) return operandEnd(i + 1);
      return i;
    }
    return -1;
  };
  for (let i = a; i <= b; i++) {
    const x = L[i];
    const prevSolid = (() => {
      let j = i - 1;
      while (j >= a && L[j].k === "ws") j--;
      return j >= a ? L[j] : undefined;
    })();
    switch (x.k) {
      case "ws":
        am += " ";
        break;
      case "num":
        am += x.s;
        operands.push(x);
        break;
      case "tex":
        // An accepted formula the new part joins (item 1249): kept as typed.
        am += ` "§${i}§" `;
        signal = true;
        operands.push(x);
        break;
      case "colon":
        am += " : ";
        break;
      case "dots":
        am += "...";
        break;
      case "greek":
        am += ` ${GREEK_CHAR[x.s]} `;
        signal = true;
        operands.push(x);
        break;
      case "sup":
        am += `^(${[...x.s].map((c) => SUP[c]).join("")})`;
        signal = true;
        break;
      case "prime":
        am += "'";
        break;
      case "root": {
        // √ takes the atom after it, and that atom's power: √a^2 is √(a^2).
        let e = operandEnd(i + 1);
        if (e < 0) return null;
        if (L[e + 1]?.k === "op" && L[e + 1].s === "^" && L[e + 1].from === L[e].to) {
          const pe = operandEnd(e + 2);
          if (pe >= 0) e = pe;
        }
        const inner = segAm(L, i + 1, e);
        if (!inner) return null;
        // √(a + b): its own brackets are the root's — doubled, AsciiMath drew \sqrt( … ).
        const body = inner.am.trim();
        am += L[i + 1]?.k === "open" && e === operandEnd(i + 1) ? `sqrt${body}` : `sqrt(${body})`;
        operands.push(...inner.operands);
        signal = true;
        i = e;
        break;
      }
      case "id": {
        const s = x.s;
        if (x.role === "word" || x.role === "unit") return null;
        // AsciiMath binds "/" to the nearest simple term: "P(S^J) / P(J)" read
        // as P \frac{S^J}{P} (J). A call beside a slash is grouped first.
        if (L[i + 1]?.k === "open" && L[i + 1].from === x.to && !wrapped.has(i)) {
          const e = operandEnd(i);
          const solid = (j: number, d: 1 | -1) => {
            while (L[j]?.k === "ws") j += d;
            return L[j];
          };
          const slash = (y?: Lex) => y?.k === "op" && y.s === "/";
          if (e > i && e <= b && (slash(solid(e + 1, 1)) || (i > a && slash(solid(i - 1, -1))))) {
            wrapped.add(i);
            const inner = segAm(L, i, e, wrapped);
            if (!inner) return null;
            am += `(${inner.am.trim()})`;
            operands.push(...inner.operands);
            signal = true;
            i = e;
            break;
          }
        }
        if (s === "choose") {
          am += " CHOOSE ";
          break;
        }
        if (x.role === "setop") am += ` " ${s} " `;
        else if (x.role === "call" || x.role === "text" || s === "Var" || s === "Cov") am += `"${s}"`;
        else if (x.role === "prod") am += ` ${[...s].join(" ")} `;
        else if (x.role === "var" && /^(hat|bar)$/.test(s) && L[i - 1]?.s === "_") am += s; // x_bar: texOf reads it
        else if (x.role === "var" && s.length > 1 && /^[A-Za-z]{2,}$/.test(s) && L[i - 1]?.s === "_") am += `"${s}"`; // a word subscript: t_"pd"
        else if (x.role === "var" && /^[A-Za-z]{2}$/.test(s)) am += ` ${[...s].join(" ")} `; // 4ac
        else if (x.role === "var" && x.deco) am += `${x.deco}(${s})`;
        else if (s === "x" && x.role === "var" && L[i - 1]?.k === "ws" && L[i + 1]?.k === "ws") {
          // "4 x n/2", "e^-4 x 4": a spaced x beside a number is times.
          let n = i + 1;
          while (L[n]?.k === "ws") n++;
          const numNext = L[n]?.k === "num" || (L[n]?.k === "open" && L[n + 1]?.k === "num");
          am += prevSolid?.k === "num" || numNext ? " xx " : " x ";
        } else am += s;
        if (x.role === "var" && x.deco) signal = true;
        if (x.role === "call" || ((x.role === "var" || x.role === "name") && L[i + 1]?.k === "open" && L[i + 1].from === x.to)) signal = true;
        if (x.role === "name" && s !== "mod" && s !== "choose") signal = true;
        if (x.role !== "name" || GREEK.has(s)) operands.push(x);
        else if (FUNCS.has(s)) signal = true;
        break;
      }
      case "op": {
        if (x.s === "^") {
          signal = true;
          // e^-4, e^-(np): the sign stays with the exponent.
          if (L[i + 1]?.k === "op" && L[i + 1].s === "-") {
            const e = operandEnd(i + 2);
            if (e < 0) return null;
            const inner = segAm(L, i + 2, e);
            if (!inner) return null;
            am += `^(-${inner.am.trim()})`;
            i = e;
            break;
          }
          am += "^";
          break;
        }
        if (x.s === "_") {
          signal = true;
          // A word subscript keeps its letters together: P_to1, t_pd.
          const sub = L[i + 1];
          if (sub?.k === "id" && sub.s.length > 1 && !/^(hat|bar)$/.test(sub.s)) {
            am += `_("${sub.s}")`;
            i++;
            break;
          }
          am += "_";
          break;
        }
        // Item 1249: a star glued to a letter and followed by a product sign is a critical value, t* or z*
        // (`x̄ ± t*·s/√n`), not a second times: it was drawn `t · ·`.
        if (x.s === "*" && L[i - 1]?.to === x.from && (L[i - 1].k === "id" || L[i - 1].k === "greek")) {
          let n = i + 1;
          while (L[n]?.k === "ws") n++;
          if (L[n]?.k === "op" && /^[·×*]$/.test(L[n].s)) {
            am += "^(**)";
            break;
          }
        }
        am += ` ${OP_AM[x.s] ?? x.s} `;
        break;
      }
      case "open":
      case "close":
        am += x.s;
        break;
      case "comma":
        am += ", ";
        break;
      default:
        return null;
    }
  }
  return { am, signal, operands };
}

const RELATION = /^(?:=|<|>|<=|>=|!=|≤|≥|≠|~|->|→)$/;
const BINARY = /^(?:=|<|>|<=|>=|!=|≤|≥|≠|->|→|\*|\/|\^|_|\||×|·|÷)$/;

/** TeX for a segment's AsciiMath; "A choose B" as \binom{A}{B}. */
function segTex(am: string): string {
  return segTexRaw(am).replace(/\\text\{§sim\}/g, "\\sim");
}
function segTexRaw(am: string): string {
  if (!am.includes("CHOOSE")) return texOf(am.replace(/\s+/g, " ").trim());
  const m = /^(.*?)(\S+)\s+CHOOSE\s+(\S+)(.*)$/.exec(am.replace(/\s+/g, " "));
  if (!m) return "";
  const [, pre, a, b, post] = m;
  return [pre.trim() && texOf(pre.trim()), `\\binom{${texOf(a)}}{${texOf(b)}}`, post.trim() && texOf(post.trim())].filter(Boolean).join(" ");
}

/**
 * Item 1249: each whole formula on one line (offsets into the line), read
 * between prose words. `prot` is the line's protected ranges.
 */
function segmentsOf(line: string, prot: [number, number][]): { from: number; to: number; tex: string }[] {
  // An inline formula already accepted (`$H_{a} : \mu_{A}$`) is one operand:
  // what he types after it joins it ("≠ mu_B" → one formula, never two).
  const formulas = prot.filter(([p, q]) => /^\$[^$\n]+\$$/.test(line.slice(p, q)));
  const L: Lex[] = [];
  for (const x of lexLine(line)) {
    const f = formulas.find(([p, q]) => x.from < q && x.to > p);
    if (!f) L.push(x);
    else if (x.from <= f[0]) L.push({ k: "tex", s: line.slice(f[0] + 1, f[1] - 1), from: f[0], to: f[1] });
  }
  const mark = LIST_MARK.exec(line)?.[0].length ?? 0;
  const out: { from: number; to: number; tex: string }[] = [];
  // A number pattern read as a date or version ("1-0.7", "3.95/4.5") is a
  // formula's inside one.
  const hard = prot.filter(([p, q]) => !formulas.some((f) => f[0] === p && f[1] === q) && !/^(?=.*\d)[\d./-]+$/.test(line.slice(p, q)));
  const isProt = (x: Lex) => x.k !== "tex" && hard.some(([p, q]) => x.from < q && x.to > p);
  // Cut into pieces: at prose words, stray punctuation, protected text, and
  // commas / colons outside brackets — but "H_0 : mu = 5", a hypothesis's
  // name, keeps its colon.
  const pieces: [number, number, boolean][] = [];
  let start = -1;
  let depth = 0;
  let tainted = false;
  const cut = (end: number, byWord = false) => {
    if (start >= 0 && !tainted) pieces.push([start, end, byWord]);
    start = -1;
    depth = 0;
    tainted = false;
  };
  const isHypName = (i: number) => {
    // lexemes start..i-1, spaces aside, are X_y
    const xs = L.slice(start, i).filter((x) => x.k !== "ws");
    return xs.length === 3 && xs[0].k === "id" && /^[A-Za-z]$/.test(xs[0].s) && xs[1].k === "op" && xs[1].s === "_" && (xs[2].k === "num" || xs[2].k === "id");
  };
  L.forEach((x, i) => {
    if (x.k === "code") {
      // ==, ++, <<, &&: code, not algebra — the whole piece is dropped.
      if (start < 0) start = i;
      tainted = true;
      return;
    }
    const colonJoins = x.k === "colon" && depth === 0 && start >= 0 && isHypName(i);
    const breaks =
      x.from < mark ||
      isProt(x) ||
      x.k === "other" ||
      (x.k === "id" && (x.role === "word" || x.role === "unit")) ||
      ((x.k === "comma" || x.k === "colon") && depth === 0 && !colonJoins);
    if (breaks) {
      cut(i - 1, x.k === "id" && x.role === "word");
      return;
    }
    if (start < 0) {
      if (x.k === "ws") return;
      start = i;
    }
    if (x.k === "open") depth++;
    else if (x.k === "close") depth = Math.max(0, depth - 1);
  });
  cut(L.length - 1);
  for (let [a, b, byWord] of pieces) {
    // Item 1249: prose inside a bracket the formula opened, "T(n) = aT(n/b) + (n work)": the formula is what comes
    // before that bracket and the + or - joining it; the rest stays text.
    if (byWord) {
      let d = 0;
      let open = -1;
      for (let j = b; j > a && open < 0; j--) {
        if (L[j].k === "close") d++;
        else if (L[j].k === "open" && d-- === 0) open = j;
      }
      if (open > a) {
        let e = open - 1;
        while (e > a && L[e].k === "ws") e--;
        if (L[e].k === "op" && (L[e].s === "+" || L[e].s === "-") && L[e - 1]?.k === "ws") b = e - 1;
      }
    }
    // Trim the edges: spaces, brackets nobody closed, "~ n/2" 's approx sign.
    const trim = () => {
      for (let changed = true; changed && a <= b; ) {
        changed = false;
        if (L[a].k === "ws") (a++, (changed = true));
        else if (L[b].k === "ws") (b--, (changed = true));
        else if (L[a].k === "op" && L[a].s === "~") (a++, (changed = true));
        else {
          let d = 0;
          let minD = 0;
          for (let j = a; j <= b; j++) {
            if (L[j].k === "open") d++;
            else if (L[j].k === "close") d--;
            minD = Math.min(minD, d);
          }
          if (d > 0 && L[a].k === "open") (a++, (changed = true));
          else if ((d < 0 || minD < 0) && L[b].k === "close") (b--, (changed = true));
        }
      }
    };
    trim();
    if (a > b) continue;
    // A pair of brackets round the whole of it is the prose's: "(np < 10)".
    if (L[a].k === "open" && L[b].k === "close" && (a === 0 || L[a - 1].k === "ws")) {
      let d = 0;
      let closesAtEnd = true;
      for (let j = a; j <= b; j++) {
        if (L[j].k === "open") d++;
        else if (L[j].k === "close" && --d === 0 && j < b) closesAtEnd = false;
      }
      if (closesAtEnd) {
        a++;
        b--;
        trim();
        if (a > b) continue;
      }
    }
    // A list, not a formula: "[1, 2, 3]" once its brackets are gone.
    {
      let d = 0;
      let list = false;
      for (let j = a; j <= b; j++) {
        if (L[j].k === "open") d++;
        else if (L[j].k === "close") d--;
        else if (L[j].k === "comma" && d === 0) list = true;
      }
      if (list) continue;
    }
    // "412+9.87=421.87 g": a letter after a number at the end is its unit.
    if (L[b].k === "id" && L[b].role === "var" && /^[A-Za-z]$/.test(L[b].s) && L[b - 1]?.k === "ws" && L[b - 2]?.k === "num") {
      const others = L.slice(a, b - 1).some((x) => (x.k === "id" && x.role !== "name") || x.k === "greek" || x.k === "tex");
      if (!others) {
        b -= 2;
        trim();
        if (a > b) continue;
      }
    }
    // An operator left on an edge: "= 2T(n/2)" after a word, "x^2 *" before one,
    // is half a formula — never offered. A "=" at the end of the line asks for
    // the answer (item 1152): the formula is offered with it; before a word, without it.
    let eqEnd = false;
    let eqTo = -1;
    if (L[b].k === "op" && RELATION.test(L[b].s) && L[b].s !== "~") {
      const rest = line.slice(L[b].to);
      if (L[b].s === "=" && /^[\s.,;:?!]*$/.test(rest)) (eqEnd = true), (eqTo = L[b].to);
      else if (!(L[b].s === "=" && /^\s*[A-Za-z]/.test(rest))) continue;
      b--;
      trim();
      if (a > b) continue;
    }
    if (L[b].k === "op" || L[b].k === "root" || L[b].k === "colon") continue;
    // "std = √16.5": a short name being given a value joins it, as text, when
    // what it is given is maths on its own (a root, a power, a Greek letter).
    let named = false;
    if (L[a].k === "op" && L[a].s === "=") {
      let w = a - 1;
      while (L[w]?.k === "ws") w--;
      const nm = L[w];
      if (w >= 0 && nm?.k === "id" && nm.role === "word" && /^[A-Za-z]{2,8}$/.test(nm.s) && !STOP.has(nm.s.toLowerCase()) && (w === 0 || L[w - 1].k === "ws")) {
        nm.role = "text";
        a = w;
        named = true;
      }
    }
    if (L[a].k === "op" && BINARY.test(L[a].s)) continue;
    if (L[a].k === "colon") continue;
    // Glued to a word: "data[i-1]", "plot(x=", "z-table(1.33)", "y=Life" — code or prose.
    const before = line[L[a].from - 1] ?? " ";
    const after = line[L[b].to] ?? " ";
    const unname = () => named && (L[a].role = "word");
    if (/[A-Za-z0-9_\\$'"`]/.test(before) || (/[A-Za-z_\\$`]/.test(after) && L[b].k !== "num")) {
      unname();
      continue;
    }
    const src = line.slice(L[a].from, eqEnd ? eqTo : L[b].to);
    const span = L.slice(a, b + 1);
    // An index into an array ("a[k]", "data[i]") is code; E[X] is maths.
    if (span.some((x, j) => x.k === "id" && /^[a-z]/.test(x.s) && span[j + 1]?.k === "open" && span[j + 1].s === "[" && span[j + 1].from === x.to)) continue;
    // "I/O", "and/or"; "(...)": a placeholder; " | " between cells: a table.
    if (SLASH_PROSE.test(src) || /\((\.\.\.|…)\)/.test(src)) continue;
    {
      let d = 0;
      if (span.some((x, j) => (x.k === "open" ? (d++, false) : x.k === "close" ? (d--, false) : d === 0 && x.k === "op" && x.s === "|" && span[j - 1]?.k === "ws" && span[j + 1]?.k === "ws"))) continue;
    }
    const seg = segAm(L, a, b);
    if (!seg) {
      unname();
      continue;
    }
    // Balanced, and at least one signal or an operator joining a letter.
    let d = 0;
    let ok = true;
    for (let j = a; j <= b; j++) {
      if (L[j].k === "open") d++;
      else if (L[j].k === "close" && --d < 0) ok = false;
    }
    if (!ok || d !== 0) continue;
    const ops = span.filter((x) => (x.k === "op" && x.s !== "_" && x.s !== "^") || x.k === "colon");
    const letters = seg.operands.filter((x) => x.k !== "num" && x.k !== "dots");
    const weakOnly = letters.length > 0 && letters.every((x) => x.k === "id" && WEAK.has(x.s));
    const joined = ops.length > 0 && letters.length > 0 && seg.operands.length >= 2;
    if (!(seg.signal || joined) || (named && !seg.signal)) {
      unname();
      continue;
    }
    // A lone variable or name ("lambda", "x") is a word; a decorated one (x̄) or
    // a Greek symbol he typed (μ) is not. An accepted formula alone is already one.
    if (seg.operands.length === 1 && ops.length === 0 && !seg.signal) continue;
    if (seg.operands.length === 1 && ops.length === 0 && span.every((x) => x.k === "id" && x.role === "name")) continue;
    if (span.some((x) => x.k === "tex") && ops.length === 0) continue;
    // "a delta", "an epsilon": a Greek name beside a one-letter word is prose.
    if (ops.length === 0 && seg.operands.some((x) => x.k === "id" && GREEK.has(x.s)) && seg.operands.every((x) => (x.k === "id" && (GREEK.has(x.s) || WEAK.has(x.s))) || x.k === "num")) {
      if (seg.operands.some((x) => x.k === "id" && WEAK.has(x.s)) || seg.operands.length < 2) continue;
    }
    // "a/b testing": a split test, not a fraction.
    if (/^[A-Za-z]\/[A-Za-z]$/.test(src) && /^\s*(test|tests|testing|split|variant|variants)\b/i.test(line.slice(L[b].to))) continue;
    if (weakOnly && !seg.signal && !ops.some((x) => RELATION.test(x.s))) continue;
    // "C-18", "A-F", "B-52": a hyphenated label, not a difference.
    if (!seg.signal && ops.every((x) => x.s === "-" && line[x.from - 1] !== " " && line[x.to] !== " ") && letters.some((x) => /^[A-Z]$/.test(x.s))) continue;
    const tex = segTex(seg.am + (eqEnd ? " =" : "")).replace(/\\text\{§(\d+)§\}/g, (_m, k: string) => L[+k].s);
    if (!tex || !rendersAsTex(tex)) continue;
    out.push({ from: L[a].from, to: eqEnd ? eqTo : L[b].to, tex });
  }
  return out;
}

/** Item 1249: the text a span's symbols are checked against — an accepted
 *  formula inside it (`$\mu_{A}$`) stands for the symbols it shows. */
function checkSrc(src: string): string {
  return src.replace(/\$([^$\n]+)\$/g, (_m, t: string) => texSymbols(t));
}
/** Item 1249: true when a suggestion shows every symbol he typed, in order. */
export function faithful(src: string, tex: string): boolean {
  return keepsSymbols(checkSrc(src), tex.replace(/\$/g, ""));
}

const JOIN_TEX: Record<string, string> = {
  "=": "=", "<": "<", ">": ">", "<=": "\\le", ">=": "\\ge", "!=": "\\ne", "≤": "\\le", "≥": "\\ge", "≠": "\\ne", ":": ":",
  "+": "+", "-": "-", "−": "-", "*": "\\cdot", "->": "\\to", "→": "\\to", "~": "\\sim", "±": "\\pm", "+-": "\\pm",
};

/** Every span of typed maths in `text`, in order — and, since item 479,
 *  every run of bare LaTeX (`bareLatex.ts`), which wins where they overlap. */
export function findTypedMath(text: string, opts: { unchecked?: boolean } = {}): TypedMathSpan[] {
  // Item 1249: a suggestion that would drop, add or move a symbol he typed is
  // never offered (better none than a wrong one); `unchecked` is for measuring.
  const ok = (src: string, tex: string) => !!opts.unchecked || faithful(src, tex);
  if (!/[A-Za-z0-9]/.test(text)) return [];
  const prot = protectedRanges(text);
  // Item 490: one line at a time, so a formula never runs across a line
  // break into the next line's list number (`O(1)⏎4` read as `O(1) 4`, and
  // accepting it joined his two lines). Protected regions are found on the
  // whole draft (a fence spans lines) and clipped to each line.
  const typed: TypedMathSpan[] = [];
  let base = 0;
  for (const line of text.split("\n")) {
    const end = base + line.length;
    if (/[A-Za-z0-9]/.test(line)) {
      const lp = prot
        .filter(([p, q]) => p < end && q > base)
        .map(([p, q]): [number, number] => [Math.max(p, base) - base, Math.min(q, end) - base]);
      // Item 1167: a line that is all algebra is one formula, whole — never its
      // tail alone ("0.5x + 5 - 5x <= 1.05" rendered only "5 - 5x <= 1.05").
      // A number over a number ("3.95/4.5") is read as a path or a date and
      // protected; inside a line of algebra it is a fraction.
      const whole = lp.every(([p, q]) => /^[\d./]+$/.test(line.slice(p, q))) ? wholeLineMath(line) : null;
      if (whole && ok(whole.src, whole.tex)) {
        typed.push({ from: base + whole.from, to: base + whole.to, src: whole.src, tex: whole.tex });
        base = end + 1;
        continue;
      }
      const runs = spansOf(items(line, lp))
        .map((run) => ({ from: run[0].from, to: run[run.length - 1].to, tex: texOfRun(run) }))
        .filter((r) => ok(line.slice(r.from, r.to), r.tex));
      // Item 1249: a whole formula read between prose words wins over the
      // token reader's pieces of it; where the two disagree otherwise
      // (each holds part of the other), the token reader's stays.
      const segs = segmentsOf(line, lp).filter((g) => ok(line.slice(g.from, g.to), g.tex));
      const keepSegs = segs.filter((g) => runs.every((r) => r.to <= g.from || r.from >= g.to || (r.from >= g.from && r.to <= g.to)));
      const keepRuns = runs.filter((r) => !keepSegs.some((g) => r.from < g.to && r.to > g.from));
      // One formula is one span: two joined only by an operator ("x^2 ≠ y_1",
      // "H_a : mu_A" then "≠ mu_B") become one.
      const all = [...keepRuns, ...keepSegs].sort((x, y) => x.from - y.from);
      for (let k = 0; k + 1 < all.length; k++) {
        const gap = /^\s*(<=|>=|!=|->|\+-|[=<>≤≥≠:+\-−*→~±])\s*$/.exec(line.slice(all[k].to, all[k + 1].from));
        if (!gap) continue;
        // a colon joins only a hypothesis's name: "H_0 : …", never "s^2: 4^2 …"
        if (gap[1] === ":" && !/^[A-Za-z]_[A-Za-z0-9]{1,2}$/.test(line.slice(all[k].from, all[k].to))) continue;
        const m = { from: all[k].from, to: all[k + 1].to, tex: `${all[k].tex} ${JOIN_TEX[gap[1]]} ${all[k + 1].tex}` };
        if (!rendersAsTex(m.tex) || !ok(line.slice(m.from, m.to), m.tex)) continue;
        all.splice(k, 2, m);
        k--;
      }
      for (const r of all) {
        const from = base + r.from;
        const to = base + r.to;
        typed.push({ from, to, src: text.slice(from, to), tex: r.tex });
      }
    }
    base = end + 1;
  }
  const opened = findUnclosedDollar(text, prot);
  const bare: TypedMathSpan[] = findBareLatex(text, prot).map((b) => ({
    from: b.from,
    to: b.to,
    src: b.src,
    // Item 1208: a function name typed without its backslash before an
    // index or power (`log_{10}(100)`, `sin^{2}(x)`) is the function, set
    // upright — as typed it would wrap to italic l·o·g.
    tex: b.src.replace(/(?<![\\A-Za-z])(log|ln|sin|cos|tan|sec|csc|cot|exp)(?=[_^])/g, "\\$1"),
    bare: true,
    display: b.display,
    split: b.split,
  }));
  const wins = [...opened, ...bare.filter((b) => !opened.some((o) => b.from < o.to && b.to > o.from))];
  if (wins.length === 0) return typed;
  const free = typed.filter((t) => !wins.some((b) => t.from < b.to && t.to > b.from));
  return [...free, ...wins].sort((a, b) => a.from - b.from);
}

/**
 * Item 490: a formula opened with `$` and left open to the end of its line
 * — `dequeue: $O (1)`, the opening half of a wrap whose close went when he
 * put back a line break the old cross-line accept had eaten. Offered with
 * the closing `$` added and nothing else changed. Only the last single `$`
 * of a line with an odd count, outside code and quotes, not a price (`$5`),
 * followed directly by a short tail that is maths, not prose (no word of
 * three or more letters but a LaTeX command or a function name), and that
 * KaTeX renders.
 */
const MIPS_REG = /^\$(zero|at|v[01]|a[0-3]|t\d|s\d|k[01]|gp|sp|fp|ra)(?=[\s,)?;:]|$)/;

function findUnclosedDollar(text: string, prot: [number, number][]): TypedMathSpan[] {
  if (!text.includes("$")) return [];
  const out: TypedMathSpan[] = [];
  let base = 0;
  for (const line of text.split("\n")) {
    const ds = [...line.matchAll(/(?<![\\$])\$(?!\$)/g)].map((m) => m.index);
    if (ds.length % 2 === 1) {
      const p = ds[ds.length - 1];
      const tail = line.slice(p + 1).replace(/[\s.,;:]+$/, "");
      const at = base + p;
      const words = tail.match(/\\?[A-Za-z]{3,}/g) ?? [];
      if (
        tail &&
        tail.length <= 40 &&
        !/^[\s\d]/.test(tail) &&
        // Item 687: `jr $ra` — a MIPS register, not a formula left open.
        !MIPS_REG.test("$" + tail) &&
        words.every((w) => w.startsWith("\\") || FUNCS.has(w)) &&
        !prot.some(([a, b]) => a <= at && at < b && !text.slice(a, b).startsWith("$")) &&
        rendersAsTex(tail)
      )
        out.push({ from: at, to: at + 1 + tail.length, src: "$" + tail, tex: tail, close: true });
    }
    base += line.length + 1;
  }
  return out;
}

function rendersAsTex(tex: string): boolean {
  try {
    katex.renderToString(tex, { throwOnError: true });
    return true;
  } catch {
    return false;
  }
}

/**
 * Item 1249 (no flicker while he types): offers from the last pause that are still in `text` where they were, on a line
 * he is still typing a formula on (it ends in an operator, `H_a > `, `1.5 / √`), and that nothing found now overlaps.
 * A half formula is never offered, so without this the bar showed `H_a`, dropped out at the pause after `H_a > `, and
 * came back at `H_a > 4`. Kept inline (`display` off): the line is no longer the formula alone.
 */
export function keptWhileTyping(text: string, prev: TypedMathSpan[], found: TypedMathSpan[]): TypedMathSpan[] {
  const out: TypedMathSpan[] = [];
  for (const sp of prev) {
    if (text.slice(sp.from, sp.to) !== sp.src) continue;
    if (found.some((f) => f.from < sp.to && sp.from < f.to)) continue;
    const nl = text.indexOf("\n", sp.to);
    const rest = text.slice(sp.to, nl < 0 ? text.length : nl).trimEnd();
    // An operator at the end of the line, and no prose word since the formula.
    if (!/[+\-*/=<>≤≥≠^_±·×÷√:(]$/.test(rest) || /[A-Za-z]{3,}/.test(rest)) continue;
    out.push(sp.display ? { ...sp, display: false, split: false } : sp);
  }
  return out;
}

/**
 * `text` with `spans` wrapped as `$tex$` (spans in order, from `findTypedMath`
 * on this same text), and `caret` carried across the edits: a caret inside a
 * span lands after its formula.
 */
export function applyTypedMath(text: string, spans: TypedMathSpan[], caret = text.length): { text: string; caret: number } {
  let out = "";
  let k = 0;
  let c = caret;
  let shift = 0;
  for (const s of spans) {
    const rep = wrapTypedMath(s);
    out += text.slice(k, s.from) + rep;
    k = s.to;
    if (caret >= s.to) c = caret + shift + rep.length - (s.to - s.from);
    else if (caret > s.from) c = s.from + shift + rep.length;
    shift += rep.length - (s.to - s.from);
  }
  return { text: out + text.slice(k), caret: c };
}

/**
 * Item 687 (his bug, 2026-11-13): the offers carried through one edit of the
 * draft (`prev` → `next`: a key, a paste, a cut). Spans before the edit stay,
 * spans after it move by its length, spans it touched are dropped. Until now
 * every span after a key typed above it was dropped, so typing at the top of
 * a draft with maths further down hid the bar on each key and brought it back
 * after the pause — the column changed height per key, and the new-chat
 * dial and its Horizon zoomed out and in with it. Returns `spans` itself when
 * nothing moved.
 */
export function rebaseTypedMath(prev: string, next: string, spans: TypedMathSpan[]): TypedMathSpan[] {
  if (prev === next || spans.length === 0) return spans;
  const max = Math.min(prev.length, next.length);
  let p = 0;
  while (p < max && prev.charCodeAt(p) === next.charCodeAt(p)) p++;
  let s = 0;
  while (s < max - p && prev.charCodeAt(prev.length - 1 - s) === next.charCodeAt(next.length - 1 - s)) s++;
  const end = prev.length - s;
  const d = next.length - prev.length;
  const out: TypedMathSpan[] = [];
  let same = true;
  for (const sp of spans) {
    let m: TypedMathSpan | null = null;
    if (sp.to <= p) m = sp;
    else if (sp.from >= end) m = d === 0 ? sp : { ...sp, from: sp.from + d, to: sp.to + d };
    if (m && next.slice(m.from, m.to) === m.src) out.push(m);
    else m = null;
    if (m !== sp) same = false;
  }
  return same ? spans : out;
}
