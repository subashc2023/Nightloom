/**
 * Item 1144 (his "looks cooked", 2026-12-03): a selection across a rendered
 * table was painted cell by cell — the browser highlights each cell's text
 * box, so uneven blue blocks with gaps between columns, a ragged header row
 * and a stray strip past a row's end. A comment or an aside on that
 * selection quotes whole rows (`asideQuote.ts` `structuredHtml`), so here
 * each row the selection touches is highlighted as one even band, cell
 * edge to cell edge (`.tsel-row`, `app.css`), and the text's own highlight
 * inside the table is switched off (`table.tsel`). The selection itself —
 * and what a copy, a comment or an aside takes — is the browser's,
 * unchanged. Purely visual.
 *
 * A selection inside one cell keeps the text's own highlight (a comment
 * then quotes just those words). `rowsIn` is the rule, pure over a range;
 * the listener applies it once per frame. The desktop only, as the maths
 * highlight (`mathCopy.ts`): a phone draws its own selection handles.
 */

function cellOf(n: Node): Element | null {
  const el = n instanceof Element ? n : n.parentElement;
  return el?.closest("td, th") ?? null;
}

/** The selected text inside `row`: a row the range only touches at an
 *  edge (a drag that ends at the start of the next row) has none. */
function rowText(range: Range, row: Element): string {
  const r = document.createRange();
  r.selectNodeContents(row);
  if (row.contains(range.startContainer)) r.setStart(range.startContainer, range.startOffset);
  if (row.contains(range.endContainer)) r.setEnd(range.endContainer, range.endOffset);
  return r.toString().trim();
}

/** The table rows a selection highlights as whole bands. Pure over `range`. */
export function rowsIn(range: Range | null): HTMLTableRowElement[] {
  if (!range || range.collapsed) return [];
  const a = cellOf(range.startContainer);
  if (a && a === cellOf(range.endContainer)) return [];
  const root = range.commonAncestorContainer;
  const scope = root instanceof Element ? root : root.parentElement;
  if (!scope || scope.closest("[contenteditable], textarea, input")) return [];
  const inside = scope.closest("table");
  const tables = inside ? [inside] : Array.from(scope.querySelectorAll("table"));
  const out: HTMLTableRowElement[] = [];
  for (const t of tables) {
    if (!range.intersectsNode(t)) continue;
    for (const row of Array.from(t.rows)) if (range.intersectsNode(row) && rowText(range, row) !== "") out.push(row);
  }
  return out;
}

let installed = false;
export function installTableSelection(): void {
  if (installed || typeof document === "undefined") return;
  installed = true;
  let rows: HTMLTableRowElement[] = [];
  let tables: HTMLTableElement[] = [];
  let queued = false;
  const apply = () => {
    queued = false;
    const sel = document.getSelection();
    const next = sel && sel.rangeCount > 0 ? rowsIn(sel.getRangeAt(0)) : [];
    const keep = new Set(next);
    for (const r of rows) if (!keep.has(r)) r.classList.remove("tsel-row");
    for (const r of next) r.classList.add("tsel-row");
    const nextT = [...new Set(next.map((r) => r.closest("table")).filter((t): t is HTMLTableElement => t !== null))];
    const keepT = new Set(nextT);
    for (const t of tables) if (!keepT.has(t)) t.classList.remove("tsel");
    for (const t of nextT) t.classList.add("tsel");
    rows = next;
    tables = nextT;
  };
  document.addEventListener("selectionchange", () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(apply);
  });
}
