/**
 * Item 1249: scores `findTypedMath` against the hand-labelled fixture
 * (`typedMath1249.fixture.ts`). Recall = formulas found whole / formulas that
 * should be; a false positive is a span lying wholly on prose (touching no
 * wanted formula and no optional text). A span that overlaps a wanted formula
 * without equalling it is "partial": a miss, not a false positive.
 */
import { findTypedMath, type TypedMathSpan } from "./typedMath";
import { LINES_1249, type Line, type Want } from "./typedMath1249.fixture";

export interface LineScore {
  line: Line;
  spans: TypedMathSpan[];
  /** Wanted formulas not found whole, with what was found over them. */
  missed: { want: Want; got: string[]; texBad?: string }[];
  /** Spans on prose. */
  fp: TypedMathSpan[];
  found: number;
  wanted: number;
}

const norm = (s: string) => s.replace(/\s+/g, "");

/** Every place `src` occurs in `t`. */
function places(t: string, src: string): [number, number][] {
  const out: [number, number][] = [];
  for (let i = t.indexOf(src); i >= 0; i = t.indexOf(src, i + 1)) out.push([i, i + src.length]);
  return out;
}

export function scoreLine(line: Line, find = findTypedMath): LineScore {
  const spans = find(line.t);
  const used = new Set<number>();
  const missed: LineScore["missed"] = [];
  let found = 0;
  const alts = (w: Want): [string, string | undefined][] =>
    (typeof w === "string" ? [w] : w).map((a) => (typeof a === "string" ? [a, undefined] : [a[0], a[1]]));
  const regions: [number, number][] = [];
  for (const w of line.want) for (const [src] of alts(w)) regions.push(...places(line.t, src));
  for (const o of line.opt ?? []) regions.push(...places(line.t, o));
  for (const w of line.want) {
    let hit = -1;
    let texBad: string | undefined;
    for (const [src, frag] of alts(w)) {
      const k = spans.findIndex((s, i) => !used.has(i) && s.src === src);
      if (k >= 0) {
        if (frag && !norm(spans[k].tex).includes(norm(frag))) {
          texBad = `${spans[k].tex} lacks ${frag}`;
          continue;
        }
        hit = k;
        break;
      }
    }
    if (hit >= 0) {
      used.add(hit);
      found++;
    } else {
      const zones = alts(w).flatMap(([src]) => places(line.t, src));
      const got = spans.filter((s) => zones.some(([a, b]) => s.from < b && s.to > a)).map((s) => s.src);
      missed.push({ want: w, got, texBad });
    }
  }
  const fp = spans.filter((s, i) => !used.has(i) && !regions.some(([a, b]) => s.from < b && s.to > a));
  return { line, spans, missed, fp, found, wanted: line.want.length };
}

export function scoreAll(find = findTypedMath) {
  const lines = LINES_1249.map((l) => scoreLine(l, find));
  const found = lines.reduce((n, l) => n + l.found, 0);
  const wanted = lines.reduce((n, l) => n + l.wanted, 0);
  const fp = lines.reduce((n, l) => n + l.fp.length, 0);
  return { lines, found, wanted, recall: found / wanted, fp };
}
