/**
 * Item 1135 (his words: "if i do sum like this it should suggest the answer", typed `30 + 20 + 200 + 600 + 150 + 35 =`):
 * an arithmetic expression ending in `=` at the caret gets its answer as ghost text — Tab or → at the end takes it,
 * any other key leaves it. Never inserted by itself.
 *
 * A tiny parser, never `eval`: numbers (decimals, `1,000`-style thousands commas), + − × ÷ * / and parentheses,
 * unary minus. Anything else — letters, a lone operator, `1,2`, a division by zero — is no suggestion.
 */

type Tok = { k: "num"; v: number; commas: boolean } | { k: "op"; v: string } | { k: "(" } | { k: ")" };
// Item 1249 (his `SE = √((25/20) + 36/16) =` answered 3.5, the √ ignored): a root and a power are read too —
// √ takes the factor after it (√(…), √2, √-x is no number), ^ binds tighter than × ÷ and from the right.

const OPS: Record<string, string> = { "+": "+", "-": "-", "−": "-", "–": "-", "*": "*", "×": "*", "·": "*", "/": "/", "÷": "/", "^": "^", "√": "√" };

function lex(src: string): Tok[] | null {
  const out: Tok[] = [];
  let i = 0;
  while (i < src.length) {
    const c = src[i]!;
    if (c === " " || c === "\t") {
      i++;
      continue;
    }
    if (c === "(" || c === ")") {
      out.push({ k: c });
      i++;
      continue;
    }
    if (c in OPS) {
      out.push({ k: "op", v: OPS[c]! });
      i++;
      continue;
    }
    const m = /^(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?|^\.\d+/.exec(src.slice(i));
    if (m) {
      // A comma not in thousands groups ("1,2") is no number.
      if (src[i + m[0].length] === ",") return null;
      const v = Number(m[0].replace(/,/g, ""));
      // An operand past the safe range is already rounded: its sum could be wrong, so no answer.
      if (Math.abs(v) > Number.MAX_SAFE_INTEGER) return null;
      out.push({ k: "num", v, commas: m[0].includes(",") });
      i += m[0].length;
      continue;
    }
    return null;
  }
  return out;
}

/** The value of `src`, or null when it is not a sum (or divides by zero). Pure; exported for the suite. */
export function evalSum(src: string): number | null {
  const lexed = lex(src);
  if (!lexed || lexed.length === 0) return null;
  const toks: Tok[] = lexed;
  let p = 0;
  let bad = false;
  const peek = () => toks[p];
  /** A sign or a root, then a power: -2^2 is -4, √9^2 … reads √(9^2). */
  function factor(): number {
    const t = toks[p];
    if (t?.k === "op" && (t.v === "-" || t.v === "+")) {
      p++;
      const v = factor();
      return t.v === "-" ? -v : v;
    }
    if (t?.k === "op" && t.v === "√") {
      p++;
      const v = factor();
      if (v < 0) bad = true;
      return Math.sqrt(v);
    }
    return power();
  }
  function power(): number {
    const b = primary();
    const t = peek();
    if (!bad && t?.k === "op" && t.v === "^") {
      p++;
      const e = factor();
      const v = b ** e;
      if (!Number.isFinite(v)) bad = true;
      return v;
    }
    return b;
  }
  function primary(): number {
    const t = toks[p];
    if (!t) return ((bad = true), NaN);
    if (t.k === "num") {
      p++;
      return t.v;
    }
    if (t.k === "(") {
      p++;
      const v = expr();
      if (toks[p]?.k !== ")") return ((bad = true), NaN);
      p++;
      return v;
    }
    bad = true;
    return NaN;
  }
  /** Item 1255 (his `ME = 1.71(0.24)=` got nothing): a factor right after a number or `)` that opens with `(`
   *  or `√`, or a number right after `)`, multiplies — `2(3)`, `(2)(3)`, `(2)3`, `2√3`. Two bare numbers do not. */
  function implied(t: Tok | undefined): boolean {
    const prev = toks[p - 1];
    if (!t || !prev || (prev.k !== "num" && prev.k !== ")")) return false;
    return t.k === "(" || (t.k === "op" && t.v === "√") || (t.k === "num" && prev.k === ")");
  }
  function term(): number {
    let v = factor();
    for (let t = peek(); !bad && t && ((t.k === "op" && (t.v === "*" || t.v === "/")) || implied(t)); t = peek()) {
      if (implied(t) || t.k !== "op") {
        v *= factor();
        continue;
      }
      p++;
      const r = factor();
      if (t.v === "/" && r === 0) bad = true;
      v = t.v === "*" ? v * r : v / r;
    }
    return v;
  }
  function expr(): number {
    let v = term();
    for (let t = peek(); !bad && t && t.k === "op" && (t.v === "+" || t.v === "-"); t = peek()) {
      p++;
      const r = term();
      v = t.v === "+" ? v + r : v - r;
    }
    return v;
  }
  const v = expr();
  if (bad || p !== toks.length || !Number.isFinite(v)) return null;
  return v;
}

/**
 * The answer as he would write it: no float noise (0.1 + 0.2 → 0.3), thousands commas when he used them. A whole
 * number within the safe range prints exactly (1234567890123 + 1 → 1234567890124); anything else is rounded to 15
 * significant digits (review 2, finding 2: 12 digits showed 1234567890120). Beyond the safe range: null (no answer,
 * since the digits could be wrong).
 */
export function formatSum(v: number, commas = false): string | null {
  if (!Number.isFinite(v) || Math.abs(v) > Number.MAX_SAFE_INTEGER) return null;
  const clean = Number.isInteger(v) ? v : Number(v.toPrecision(15));
  const s = Object.is(clean, -0) ? "0" : String(clean);
  if (!commas || /e/i.test(s)) return s;
  const [int, frac] = s.split(".");
  const sign = int!.startsWith("-") ? "-" : "";
  const digits = sign ? int!.slice(1) : int!;
  return sign + digits.replace(/\B(?=(\d{3})+(?!\d))/g, ",") + (frac ? `.${frac}` : "");
}

/** The characters a sum may hold — the expression is the longest run of these before the `=`. */
const SUM_CHARS = /[0-9.,+\-−–*×·÷/^√() \t]+$/;

/**
 * The ghost answer for `text` with the caret at `caret`: the text before the caret on its line ends in `=` (one
 * space after it allowed), nothing follows the caret on the line, and what stands before the `=` ends in a sum with
 * at least one operator. Returns what Tab would insert (a space first when the `=` has none), or null.
 * `1 + 1 =` → " 2"; `total: 30 + 20 = ` → "50"; `x = 3 =`, `= `, `5 =` → null.
 */
export function sumGhost(text: string, caret: number = text.length): string | null {
  if (caret < 0 || caret > text.length) return null;
  const lineEnd = text.indexOf("\n", caret);
  if (text.slice(caret, lineEnd < 0 ? text.length : lineEnd).trim() !== "") return null;
  const lineStart = text.lastIndexOf("\n", caret - 1) + 1;
  const line = text.slice(lineStart, caret);
  const m = /=( ?)$/.exec(line);
  if (!m) return null;
  // A leading list mark ("- ", "+ ", "* ", "• ") is not part of the sum: "- 3 + 4 =" is 7, not 1 (review 2,
  // finding 3). A minus glued to its number ("-3 + 4 =") stays unary.
  const mark = /^\s*[-+*•] /.exec(line)?.[0] ?? "";
  const before = line.slice(mark.length, m.index);
  // `==`, `<=`, `>=`, `!=`: code, not a sum.
  if (/[=<>!]$/.test(before)) return null;
  // A period not followed by a digit is never part of a number, so it ends a sentence, not the sum: in
  // "SE → 6. 6 * 1.645=" the sum is "6 * 1.645" (his report 2026-12-10). The run starts after the last one.
  const whole = SUM_CHARS.exec(before)?.[0] ?? "";
  const stops = [...whole.matchAll(/\.(?!\d)/g)];
  const run = stops.length ? whole.slice(stops[stops.length - 1]!.index! + 1) : whole;
  // Separators before the sum ("values, 1 + 2 =") are not part of it.
  const lead = /^(?:[\s,]|\.(?!\d))*/.exec(run)![0];
  // A sum glued to a word is not one: "a1 + 2 =" is not a sum of 1 and 2.
  const at = before.length - run.length;
  if (!lead && at > 0 && /[\p{L}\p{N}_]/u.test(before[at - 1]!)) return null;
  // Item 1249: nor one glued to what it does not read — "x^2 + 3 =", "3! + 2 =", "a_1 + 2 =", "∛8 + 1 =": no
  // answer beats a wrong one.
  if (/[\^!_∛∜]/.test(before.slice(0, at).trimEnd().slice(-1))) return null;
  const expr = run.slice(lead.length).trim();
  // At least one operator between two operands: "5 =" or "-5 =" is no sum.
  // Item 1255: implied multiplication counts too — "1.71(0.24) =", "(2)(3) =", "(2)3 =", "2√9 =".
  const implied = /[0-9.)]\s*[(√]|\)\s*[0-9.]/.test(expr);
  if (!/[0-9)]\s*[+\-−–*×·÷/^]\s*[-−–(√]?\s*[0-9.(√]/.test(expr) && !/^√/.test(expr) && !implied) return null;
  const v = evalSum(expr);
  if (v === null) return null;
  const answer = formatSum(v, /\d,\d{3}/.test(expr));
  if (answer === null) return null;
  // His spacing (item 1148): a space after the `=` only when he put one before it — "16*4=" → "64", "16 * 4 =" → " 64".
  return (m[1] || !/\s$/.test(before) ? "" : " ") + answer;
}
