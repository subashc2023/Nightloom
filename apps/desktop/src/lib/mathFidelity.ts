/**
 * Item 1249 (his "i cant accept this cuz it doesnt have the : bro", on
 * `H_0 : mu_A - mu_B = 0` offered as `H_0\mu_A - \mu_B = 0`): a typed-maths
 * suggestion must show every symbol he typed, in his order, and nothing else.
 *
 * Both sides are read down to one string of the symbols they show:
 * - the TeX: `\mu` → μ, `\sqrt{n}` → √n, `_{a}` → _a, `\text{min}` → min,
 *   `\frac{a}{b}` → a/b, `\cdot` / `\times` → *, `\to` → →, spacing → nothing;
 * - what he typed, with the same words read as their symbols: mu → μ,
 *   sqrt → √, <= → ≤, x̄ / x_bar → x¯, ² → ^2, and the spoken forms the
 *   detector reads (squared → ^2, "square root of" → √, plus → +, …).
 * Spaces and round/curly brackets are not compared — a fraction shows its
 * grouping by its bar ("(theta+3)/2" draws no brackets). Any other symbol
 * missing, added or moved is a mismatch, and the suggestion is not offered.
 */

const GREEK: Record<string, string> = {
  alpha: "α", beta: "β", gamma: "γ", delta: "δ", epsilon: "ε", varepsilon: "ε", zeta: "ζ", eta: "η", theta: "θ",
  vartheta: "θ", iota: "ι", kappa: "κ", lambda: "λ", mu: "μ", nu: "ν", xi: "ξ", pi: "π", rho: "ρ", sigma: "σ",
  tau: "τ", upsilon: "υ", phi: "φ", varphi: "φ", chi: "χ", psi: "ψ", omega: "ω", Gamma: "Γ", Delta: "Δ",
  Theta: "Θ", Lambda: "Λ", Xi: "Ξ", Pi: "Π", Sigma: "Σ", Phi: "Φ", Psi: "Ψ", Omega: "Ω",
};
const GREEK_RE = new RegExp(`(?<![A-Za-z])(${Object.keys(GREEK).join("|")})(?![A-Za-z])`, "g");

/** TeX commands and what they show. */
const CMD: Record<string, string> = {
  ...GREEK,
  cdot: "*", times: "*", ast: "*", div: "÷", to: "→", rightarrow: "→", Rightarrow: "⇒", gets: "←", leftarrow: "←",
  le: "≤", leq: "≤", ge: "≥", geq: "≥", ne: "≠", neq: "≠", pm: "±", mp: "∓", sim: "∼", approx: "≈",
  ldots: "…", dots: "…", cdots: "…", infty: "∞", sum: "Σ", prod: "Π", int: "∫", partial: "∂",
  lvert: "|", rvert: "|", vert: "|", mid: "|", lceil: "ceil", rceil: "", lfloor: "floor", rfloor: "",
  prime: "'", circ: "∘", in: "∈", cap: "∩", cup: "∪", neg: "¬", land: "∧", lor: "∨", lt: "<", gt: ">",
  // shown as their names
  log: "log", ln: "ln", lg: "lg", exp: "exp", sin: "sin", cos: "cos", tan: "tan", sec: "sec", csc: "csc",
  cot: "cot", lim: "lim", det: "det", min: "min", max: "max", mod: "mod", bmod: "mod", gcd: "gcd",
  // nothing shown
  left: "", right: "", big: "", Big: "", bigg: "", Bigg: "", displaystyle: "", quad: "", qquad: "",
};

/** The symbols TeX shows, spaces and grouping brackets dropped. */
export function texSymbols(tex: string): string {
  let s = tex;
  // Commands with arguments, innermost first.
  for (let k = 0; k < 12; k++) {
    const before = s;
    s = s
      .replace(/\\(?:text|textrm|mathrm|operatorname\*?|mathit|mathbf|mbox)\{([^{}]*)\}/g, "$1")
      .replace(/\\frac\{([^{}]*)\}\{([^{}]*)\}/g, "($1)/($2)")
      .replace(/\\binom\{([^{}]*)\}\{([^{}]*)\}/g, "($1)choose($2)")
      .replace(/\\sqrt\[3\]\{([^{}]*)\}/g, "∛($1)")
      .replace(/\\sqrt\{([^{}]*)\}/g, "√($1)")
      .replace(/\\(?:overline|bar)\{([^{}]*)\}/g, "($1)¯")
      .replace(/\\(?:hat|widehat)\{([^{}]*)\}/g, "($1)ˆ")
      .replace(/\\(?:tilde|widetilde)\{([^{}]*)\}/g, "($1)˜")
      .replace(/\\vec\{([^{}]*)\}/g, "($1)⃗")
      // a script group, once its inside is plain: ^{n - T} → ^(n-T)
      .replace(/([_^])\{([^{}]*)\}/g, "$1($2)")
      // a bare group: {=}
      .replace(/(^|[^A-Za-z\]}])\{([^{}]*)\}/g, "$1$2");
    if (s === before) break;
  }
  s = s
    .replace(/\^\(\\ast\)|\^\\ast\b/g, "*") // item 1249: a critical value t^{\ast} is the t* he typed
    .replace(/\\[,;:! ]/g, "") // \, \; \: \! \␣
    .replace(/\\([{}|$%&#_])/g, "$1")
    .replace(/\\([A-Za-z]+)/g, (_m, c: string) => (c in CMD ? CMD[c] : `\\${c}`))
    .replace(/~/g, ""); // a TeX tie is a space
  return s.replace(/[\s(){}]/g, "");
}

const ORD: Record<string, string> = { second: "2", third: "3", fourth: "4", fifth: "5", nth: "n", kth: "k", mth: "m" };
const SUP: Record<string, string> = { "⁰": "0", "¹": "1", "²": "2", "³": "3", "⁴": "4", "⁵": "5", "⁶": "6", "⁷": "7", "⁸": "8", "⁹": "9" };

/** The symbols a typed formula means, spaces and grouping brackets dropped. */
export function typedSymbols(src: string): string {
  let s = ` ${src} `;
  // Spoken forms (item 455).
  s = s
    .replace(/\b(sum|integral)\s+from\s+(\S+)\s+to\s+(\S+)(\s+of)?/gi, (_m, w: string, lo: string, hi: string) => `${/^s/i.test(w) ? "Σ" : "∫"}_${lo}^${hi}`)
    .replace(/\bsquare\s+root\s+of\b/gi, "√")
    .replace(/\bcube\s+root\s+of\b/gi, "∛")
    .replace(/\s+squared\b/gi, "^2")
    .replace(/\s+cubed\b/gi, "^3")
    .replace(/\s+to\s+the\s+power\s+of\s+/gi, "^")
    .replace(/\s+to\s+the\s+(second|third|fourth|fifth|nth|kth|mth|\d+(?:st|nd|rd|th))(\s+power)?\b/gi, (_m, o: string) => `^${ORD[o.toLowerCase()] ?? /^\d+/.exec(o)![0]}`)
    .replace(/\s+(sub|subscript)\s+/gi, "_")
    .replace(/\bgreater\s+than\s+or\s+equal\s+to\b/gi, "≥")
    .replace(/\bless\s+than\s+or\s+equal\s+to\b/gi, "≤")
    .replace(/\bnot\s+equal\s+to\b/gi, "≠")
    .replace(/\bgreater\s+than\b/gi, ">")
    .replace(/\bless\s+than\b/gi, "<")
    .replace(/\bplus\b/gi, "+")
    .replace(/\bminus\b/gi, "-")
    .replace(/\btimes\b/gi, "*")
    .replace(/\bequals\b/gi, "=")
    .replace(/\bover\b/gi, "/")
    .replace(/\binfinity\b/gi, "∞");
  s = s
    // x̄, p̂, x_bar, x_hat
    .replace(/([A-Za-z])[̄̅]/g, "$1¯")
    .replace(/([A-Za-z])̂/g, "$1ˆ")
    .replace(/([A-Za-z]+)_bar\b/g, "$1¯")
    .replace(/([A-Za-z]+)_hat\b/g, "$1ˆ")
    .replace(/\b(Sigma|Pi)_(?=\()/g, (_m, g: string) => (g === "Sigma" ? "Σ_" : "Π_"))
    .replace(GREEK_RE, (g) => GREEK[g])
    .replace(/(?<![A-Za-z])sum(?![A-Za-z])/g, "Σ")
    .replace(/(?<![A-Za-z])prod(?![A-Za-z])/g, "Π")
    .replace(/(?<![A-Za-z])int(?![A-Za-z])/g, "∫")
    .replace(/(?<![A-Za-z])sqrt(?![A-Za-z])/g, "√")
    .replace(/(?<![A-Za-z])oo(?![A-Za-z])/g, "∞")
    .replace(/[⁰¹²³⁴-⁹]+/g, (m) => `^${[...m].map((c) => SUP[c]).join("")}`)
    // a spaced x beside a number is times: "4 x n/2", "e^-4 x 4"
    .replace(/(?<=[\d)])\s+x\s+/g, " * ")
    .replace(/\s+x\s+(?=\(?\d)/g, " * ")
    .replace(/<=|≤/g, "≤")
    .replace(/>=|≥/g, "≥")
    .replace(/!=|≠/g, "≠")
    .replace(/->|→/g, "→")
    .replace(/\+-|±/g, "±")
    .replace(/\.\.\.|…/g, "…")
    .replace(/[×·]/g, "*")
    .replace(/[~∼]/g, "∼")
    .replace(/−/g, "-")
    .replace(/÷|-:/g, "÷");
  return s.replace(/[\s(){}"]/g, "");
}

/** True when `tex` shows exactly the symbols of `src`, in order. */
export function keepsSymbols(src: string, tex: string): boolean {
  return typedSymbols(src) === texSymbols(tex);
}
