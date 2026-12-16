<script lang="ts" module>
  import { readSheet, type SheetData } from "./sheetRead";
  // One read per sent file per run: the card remounts as the transcript re-renders, the file never changes (a sent
  // copy is never rewritten). A failed read is forgotten, so the next mount tries again.
  const reads = new Map<string, Promise<SheetData>>();
  export function readOnce(id: string, name: string, load: () => Promise<ArrayBuffer>): Promise<SheetData> {
    let p = reads.get(id);
    if (!p) {
      p = load().then((b) => readSheet(name, b));
      p.catch(() => reads.delete(id));
      reads.set(id, p);
    }
    return p;
  }
</script>

<script lang="ts">
  /**
   * Item 1263, his pick S2 "Instrument" (blocker 2708, 2026-12-15): a spreadsheet a reply sent (`send_file`, a
   * .csv / .tsv / .xlsx) drawn in the reply as an interactive card in place of the attachment chip — the window's
   * chat and asides (`AssistantMessage`), and the phone page (`Remote.svelte`'s sent files).
   *
   * Built from the email card's pieces (`draftEmailCard.css`, item 1259): its lit-edge ground, head row and fold, its
   * stations, gliding lit tile and packet, its Glow buttons. The columns are stations on the data line; number cells
   * carry a bar scaled to their column; an amber strip reads the sorted column's sum, average, least and most.
   *
   * His one change (2026-12-15): the stations read as tabs; they must read as sort controls, as Ledger's headers do.
   * So each station is its column's header — it sits over its column, aligned as the column is (numbers right), in
   * a sticky header row — with a sort arrow on the sorted one (it turns over when the direction flips), an idle sort
   * glyph on the others while hovered, and `aria-sort`. A click sorts by that column; a click on the sorted one flips
   * the direction.
   *
   * Five rows, then Show all (the grid scrolls inside). Open / Reveal / Save / Copy, and the file's path (drag it out,
   * on the Mac). The fold, the sort, the sheet tab and Show all are kept per file across reloads (practices §7).
   *
   * Item 1308: a Google Sheet the reply wrote or read (`googleSheet.ts`) draws the same card from `google` — its cells
   * from the connector's calls, no file read — with "Open in Google Sheets" in amber in place of Open / Reveal / Save
   * (the design round's rule), Copy kept, and the sheet's link where a file's path would be.
   */
  import { onMount, tick } from "svelte";
  import { fly, slide } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { tip } from "./tip";
  import type { SentFile } from "./sentFiles";
  import type { GoogleSheet } from "./googleSheet";
  import { MAX_ROWS } from "./sheetRead";
  import { barPct, colLetter, extents, nextSort, numCols, sortOrder, stats as statsOf, statCol, tsv, type SheetActs, type Sort } from "./sheetCard";
  import "./draftEmailCard.css";


  let {
    file,
    load = () => Promise.reject(new Error("nothing to read")),
    acts,
    google = null,
  }: { file: SentFile; load?: () => Promise<ArrayBuffer>; acts: SheetActs; google?: GoogleSheet | null } = $props();

  const FEW = 5;
  type Kept = { open: boolean; all: boolean; tab: number; sorts: Record<number, Sort> };
  const KEY = $derived(`nightloom.sheetCard.${file.id}`);
  let kept = $state<Kept>({ open: true, all: false, tab: 0, sorts: {} });
  let loaded = $state<SheetData | null>(null);
  // A Google Sheet's cells come with the card (and grow as the reply's calls land); a file's are read once.
  const data = $derived<SheetData | null>(google ? google.data : loaded);
  let err = $state<string | null>(null);
  onMount(() => {
    try {
      const v = localStorage.getItem(KEY);
      if (v) kept = { ...kept, ...JSON.parse(v) };
    } catch {
      /* no storage: defaults */
    }
    if (google) return;
    readOnce(file.id, file.name, load).then(
      (d) => (loaded = d),
      (e) => (err = String(e instanceof Error ? e.message : e)),
    );
  });
  const keep = () => {
    try {
      localStorage.setItem(KEY, JSON.stringify(kept));
    } catch {
      /* kept for this run */
    }
  };

  const tabIx = $derived(data ? Math.min(kept.tab, data.tabs.length - 1) : 0);
  const sheet = $derived(data?.tabs[tabIx] ?? null);
  const head = $derived(sheet?.rows[0] ?? []);
  const body = $derived(sheet?.rows.slice(1) ?? []);
  const sort = $derived<Sort>(kept.sorts[tabIx] && kept.sorts[tabIx]!.col < head.length ? kept.sorts[tabIx] : null);
  const isNum = $derived(numCols(head, body));
  const order = $derived(sortOrder(body, sort));
  const shown = $derived(kept.all ? order : order.slice(0, FEW));
  const ext = $derived(extents(head, body, isNum));
  const sc = $derived(statCol(sort, isNum, ext));
  const figures = $derived(statsOf(body, sc));
  const rowsWord = (n: number) => `${n.toLocaleString("en-US")} row${n === 1 ? "" : "s"}`;
  const kindLabel = $derived(google ? "Google Sheet" : data?.kind === "xlsx" ? "XLSX" : /\.tsv$/i.test(file.name) ? "TSV" : "CSV");
  const total = $derived(body.length + (sheet?.cut ?? 0));

  // The lit tile and packet live in the sorted station; when the sort moves to another column they glide there from
  // where they were (measured before the move), the email card's version motion.
  let bus = $state<HTMLElement | null>(null);
  const reduced = () => typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  async function glide(from: DOMRect | null) {
    await tick();
    const on = bus?.querySelector<HTMLElement>(".sc-stn.on");
    if (!from || !on || reduced() || typeof on.animate !== "function") return;
    const to = on.getBoundingClientRect();
    const dx = from.left - to.left;
    if (Math.abs(dx) < 1) return;
    const frames = [
      { transform: `translateX(${dx}px)`, width: `${from.width}px` },
      { transform: "translateX(0)", width: `${to.width}px` },
    ];
    for (const el of on.querySelectorAll<HTMLElement>(".sc-glide, .sc-packet")) el.animate(frames, { duration: 300, easing: "cubic-bezier(0.2, 0.9, 0.25, 1.15)" });
  }
  function sortBy(c: number) {
    const from = bus?.querySelector<HTMLElement>(".sc-stn.on")?.getBoundingClientRect() ?? null;
    kept.sorts = { ...kept.sorts, [tabIx]: nextSort(sort, c) };
    keep();
    if (!sort || sort.col !== c) void glide(from);
  }
  // The sorted column in view: a wide sheet scrolls sideways in its box (the phone shows two or three columns), and a
  // sort kept from before, or a click on a half-hidden station, must not leave its column out of sight.
  let wrap = $state<HTMLElement | null>(null);
  $effect(() => {
    void sort;
    void data;
    void tick().then(() => {
      const on = bus?.querySelector<HTMLElement>(".sc-stn.on");
      if (!wrap || !on) return;
      const w = wrap.getBoundingClientRect();
      const r = on.getBoundingClientRect();
      const pad = 24;
      if (r.right > w.right - pad) wrap.scrollLeft += r.right - w.right + pad;
      else if (r.left < w.left + pad + 30) wrap.scrollLeft -= w.left + pad + 30 - r.left;
    });
  });
  const sortTip = (c: number) =>
    sort?.col === c ? (sort.dir === 1 ? "Sorted low to high · click for high to low" : "Sorted high to low · click for low to high") : `Sort by ${head[c] || colLetter(c)}`;
  const ariaSort = (c: number) => (sort?.col === c ? (sort.dir === 1 ? "ascending" : "descending") : "none");

  const toggle = () => {
    kept.open = !kept.open;
    keep();
  };
  const showAll = () => {
    kept.all = !kept.all;
    keep();
  };
  const pickTab = (i: number) => {
    kept.tab = i;
    keep();
  };
  let copied = $state(false);
  const copy = () => {
    acts.copy(tsv(head, body, order));
    copied = true;
    setTimeout(() => (copied = false), 1600);
  };
  const home = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");
</script>

<div class="de-card dcr sc" class:folded={!kept.open} role="group" aria-label="Sheet: {file.name}" data-sheet={file.id}>
  <button type="button" class="dcr-head" onclick={toggle} aria-expanded={kept.open} use:tip={kept.open ? "Fold the sheet smaller" : "Open the sheet"}>
    <span class="dcr-mark"><Icon name="sheet" size={11} /></span>
    <span class="dcr-title">{file.name}</span>
    <span class="dcr-sum">{#if !kept.open && sheet}{rowsWord(total)} · {head.slice(0, 3).join(", ")}{head.length > 3 ? "…" : ""}{/if}</span>
    <span class="dcr-st">{#if sheet}{kindLabel} · {rowsWord(total)} × {head.length} cols{:else if err}{kindLabel}{:else}reading…{/if}</span>
    <span class="dcr-chev" class:open={kept.open}><Icon name="chevr" size={11} /></span>
  </button>
  {#if kept.open}
    <div class="dcr-in" transition:slide={{ duration: 240 }}>
      <i class="dcr-sweep" aria-hidden="true"></i>
      {#if file.caption}<div class="sc-cap">{file.caption}</div>{/if}
      {#if google}<div class="sc-cap">The cells this reply wrote or read · Open in Google Sheets shows the whole sheet.</div>{/if}
      {#if err}
        <div class="sc-note err" role="alert">Could not read the sheet: {err}. Open shows it.</div>
      {:else if !data}
        <div class="sc-note" role="status">Reading the sheet…</div>
      {:else}
        {#if data.tabs.length > 1}
          <!-- An xlsx's sheets: real tabs (one shows at a time). -->
          <div class="pk-bus sc-tabs" role="tablist" aria-label="Sheets">
            <i class="pk-line" aria-hidden="true"></i>
            {#each data.tabs as t, i (i)}
              <button type="button" role="tab" class="pk-stn" class:on={tabIx === i} aria-selected={tabIx === i} onclick={() => pickTab(i)}
                ><span class="pk-lab"><b>{i + 1}</b>{t.name}</span><i class="pk-node" aria-hidden="true"></i></button
              >
            {/each}
          </div>
        {/if}
        {#if !head.length}
          <div class="sc-note">This sheet is empty.</div>
        {:else}
          <div class="sc-grid-wrap" class:all={kept.all} bind:this={wrap}>
            <table class="sc-grid">
              <thead>
                <tr class="sc-bus" bind:this={bus}>
                  <th class="sc-rn" aria-label="Row"></th>
                  {#each head as h, c (c)}
                    {@const on = sort?.col === c}
                    <th class:num={isNum[c]} class:on aria-sort={ariaSort(c)} scope="col">
                      <button type="button" class="pk-stn sc-stn" class:on onclick={() => sortBy(c)} use:tip={sortTip(c)}>
                        {#if on}
                          <i class="sc-glide" aria-hidden="true"></i>
                          <i class="sc-packet" aria-hidden="true"></i>
                        {/if}
                        <span class="pk-lab">
                          {#if isNum[c]}<span class="sc-sg" class:on class:down={on && sort?.dir === -1} aria-hidden="true"><Icon name={on ? "send" : "updown"} size={10} /></span>{/if}
                          <b>{colLetter(c)}</b><span class="sc-h">{h}</span>
                          {#if !isNum[c]}<span class="sc-sg" class:on class:down={on && sort?.dir === -1} aria-hidden="true"><Icon name={on ? "send" : "updown"} size={10} /></span>{/if}
                        </span>
                        <i class="pk-node" aria-hidden="true"></i>
                      </button>
                    </th>
                  {/each}
                </tr>
              </thead>
              <tbody>
                {#each shown as r, i (r)}
                  <tr in:fly={{ y: -4, duration: kept.all && i >= FEW ? 200 : 0, delay: kept.all && i >= FEW ? Math.min(i - FEW, 20) * 18 : 0 }}>
                    <td class="sc-rn">{r + 1}</td>
                    {#each head as _, c (c)}
                      {@const v = body[r]?.[c] ?? ""}
                      <td class:num={isNum[c]} class:sorted={sort?.col === c}>
                        {#if isNum[c] && v !== ""}
                          <span class="sc-bar" style:width="{barPct(v, ext[c])}%" aria-hidden="true"></span><span class="sc-v">{v}</span>
                        {:else}
                          {v}
                        {/if}
                      </td>
                    {/each}
                  </tr>
                {/each}
                {#if !body.length}
                  <tr><td class="sc-rn"></td><td colspan={head.length} class="sc-empty">No rows under the header.</td></tr>
                {/if}
              </tbody>
            </table>
          </div>
          {#if body.length > FEW}
            <button type="button" class="sc-more" onclick={showAll} aria-expanded={kept.all}>
              <span class="dcr-chev" class:open={kept.all}><Icon name="chevr" size={10} /></span>
              {kept.all ? `Show ${FEW} rows` : `Show all ${rowsWord(body.length)}`}
              {#if !kept.all}<span class="sc-hint">· {(body.length - FEW).toLocaleString("en-US")} more</span>{/if}
            </button>
          {/if}
          {#if sheet && sheet.cut > 0}
            <div class="sc-note">The first {MAX_ROWS.toLocaleString("en-US")} rows of {rowsWord(total)} — Open shows the rest.</div>
          {/if}
          {#if figures}
            <div class="sc-stats" aria-label="Figures of {head[sc]}">
              <span class="sc-sk">{head[sc] || colLetter(sc)}</span>
              <span><b>sum</b> {figures.sum}</span><span><b>avg</b> {figures.avg}</span><span><b>min</b> {figures.min}</span><span><b>max</b> {figures.max}</span>
            </div>
          {/if}
        {/if}
      {/if}

      <div class="de-row sc-acts">
        {#if google}
          <button type="button" class="ns-btn accent small" onclick={() => acts.open()} use:tip={"The sheet itself, in your browser"}><Icon name="ext" size={12} />Open in Google Sheets</button>
        {:else}
        <button type="button" class="ns-btn small" onclick={() => acts.open()} use:tip={acts.reveal ? (data?.kind === "xlsx" ? "Open in Numbers or Excel" : "Open with its application") : "Open the file"}><Icon name="ext" size={12} />Open</button>
        {/if}
        {#if acts.reveal}<button type="button" class="ns-btn small" onclick={() => acts.reveal?.()} use:tip={"Show in the Finder"}><Icon name="folder" size={12} />Reveal</button>{/if}
        {#if acts.save}<button type="button" class="ns-btn ghost small" onclick={() => acts.save?.()} use:tip={"Save a copy where you choose"}><Icon name="download" size={12} />Save</button>{/if}
        {#if data && head.length}<button type="button" class="ns-btn ghost small" onclick={copy} use:tip={"Copy as a table, in this order (pastes into Sheets, Numbers, Excel)"}><Icon name="copy" size={12} />{copied ? "Copied" : "Copy"}</button>{/if}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <span class="sc-path" class:drag={!!acts.dragDown} use:tip={acts.dragDown ? `${file.path}\nDrag it into the Finder or another app` : file.path} onpointerdown={(e) => acts.dragDown?.(e)} onpointermove={(e) => acts.dragMove?.(e)}>{google ? file.path.replace(/^https:\/\//, "").replace(/\/edit$/, "") : home(file.path)}</span>
      </div>
    </div>
  {/if}
</div>

<style>
  .sc {
    max-width: 720px;
    width: 100%;
    margin: 4px 0;
  }
  .sc .dcr-title {
    font: 500 13px var(--mono);
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* A narrow card (the phone, a thin aside): the shape line gives way before the name does. */
  .sc .dcr-st {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sc-cap {
    font-size: 12.5px;
    color: var(--dim);
  }
  .sc-note {
    font-size: 12.5px;
    color: var(--dim);
  }
  .sc-note.err {
    color: var(--danger, var(--accent-ink));
  }
  .sc-grid-wrap {
    --sc-ground: color-mix(in srgb, var(--bg, var(--paper)) 55%, var(--raised));
    position: relative;
    max-height: 252px;
    overflow: auto;
    overscroll-behavior: contain;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--sc-ground);
    transition: max-height 300ms cubic-bezier(0.2, 0.9, 0.25, 1);
  }
  .sc-grid-wrap.all {
    max-height: 380px;
  }
  .sc-grid {
    border-collapse: separate;
    border-spacing: 0;
    width: 100%;
    font: 12px var(--mono);
    font-variant-numeric: tabular-nums;
  }

  /* The header row is the bus: each station over its own column, sticky while the rows scroll. */
  .sc-bus th {
    position: sticky;
    top: 0;
    z-index: 2;
    padding: 4px 0 12px;
    text-align: left;
    vertical-align: bottom;
    white-space: nowrap;
    font-weight: normal;
    background:
      repeating-linear-gradient(90deg, color-mix(in srgb, var(--signal) 35%, transparent) 0 6px, transparent 6px 12px) left bottom 4px / 100% 1px no-repeat,
      var(--sc-ground);
    border-bottom: 1px solid var(--line2);
  }
  /* The sorted station's tile and packet glide over its neighbours on the way, so its cell paints above theirs. */
  .sc-bus th.on {
    z-index: 3;
  }
  .sc-bus th.num {
    text-align: right;
  }
  .sc-bus th.sc-rn {
    padding: 0;
  }
  .sc .sc-stn {
    margin: 0 2px;
    padding: 5px 8px 4px;
    font-size: 11px;
    vertical-align: bottom;
  }
  .sc .sc-stn:focus-visible {
    outline: 1.5px solid color-mix(in srgb, var(--signal) 70%, transparent);
    outline-offset: 1px;
  }
  .sc .sc-stn .pk-lab {
    position: relative;
    z-index: 1;
    gap: 6px;
  }
  .sc-h {
    max-width: 22ch;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sc-glide {
    position: absolute;
    inset: 0;
    border-radius: 6px;
    background: linear-gradient(180deg, color-mix(in srgb, var(--signal) 16%, var(--signal-soft, transparent)), color-mix(in srgb, var(--signal-soft, var(--signal)) 30%, transparent));
    border: 1px solid color-mix(in srgb, var(--signal) 40%, transparent);
    box-sizing: border-box;
    pointer-events: none;
  }
  .sc-packet {
    position: absolute;
    left: 0;
    width: 100%;
    bottom: -9px;
    height: 3px;
    border-radius: 2px;
    background: linear-gradient(90deg, transparent, color-mix(in srgb, var(--signal) 50%, transparent) 40%, var(--signal-ink, var(--signal)) 100%);
    box-shadow: 0 0 8px color-mix(in srgb, var(--signal) 60%, transparent);
    pointer-events: none;
  }
  /* The sort glyph: an idle up-down on a column you hover, the sorted one's arrow (it turns over on a flip). Its
     room is always kept, so nothing shifts as it shows. */
  .sc-sg {
    display: inline-grid;
    place-items: center;
    width: 10px;
    opacity: 0;
    color: var(--dim);
    transition:
      opacity 140ms,
      transform 240ms cubic-bezier(0.2, 0.9, 0.25, 1.35),
      color 140ms;
  }
  .sc-stn:hover .sc-sg,
  .sc-stn:focus-visible .sc-sg {
    opacity: 0.75;
  }
  .sc-sg.on,
  .sc-stn:hover .sc-sg.on {
    opacity: 1;
    color: var(--signal);
  }
  .sc-sg.down {
    transform: rotate(180deg);
  }

  .sc-grid td {
    padding: 6px 10px;
    color: var(--ink2, var(--ink));
    border-bottom: 1px solid color-mix(in srgb, var(--line) 70%, transparent);
    white-space: nowrap;
    position: relative;
    transition: background-color 120ms;
  }
  .sc-grid td.num {
    text-align: right;
  }
  .sc-grid tbody tr:last-child td {
    border-bottom: 0;
  }
  .sc-grid tbody tr:hover td {
    background: color-mix(in srgb, var(--signal) 6%, transparent);
  }
  .sc-rn {
    width: 1%;
    color: var(--dim) !important;
    font-size: 10.5px;
    text-align: right;
    padding-right: 4px !important;
    opacity: 0.7;
  }
  td.sorted {
    color: var(--signal-ink, var(--signal));
  }
  .sc-empty {
    color: var(--dim) !important;
    font-family: var(--sans);
  }
  .sc-bar {
    position: absolute;
    right: 6px;
    bottom: 3px;
    height: 3px;
    max-width: calc(100% - 12px);
    border-radius: 2px;
    background: linear-gradient(90deg, color-mix(in srgb, var(--signal) 15%, transparent), color-mix(in srgb, var(--signal) 70%, transparent));
    transition: width 300ms cubic-bezier(0.2, 0.9, 0.25, 1.1);
  }
  td.sorted .sc-bar {
    background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 15%, transparent), var(--accent));
    box-shadow: 0 0 6px color-mix(in srgb, var(--accent) 50%, transparent);
  }
  .sc-v {
    position: relative;
  }
  .sc-stats {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 14px;
    align-items: baseline;
    font: 12px var(--mono);
    color: var(--ink2, var(--ink));
    padding: 6px 10px;
    border-left: 2px solid var(--accent);
    background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 8%, transparent), transparent 60%);
    border-radius: 0 6px 6px 0;
  }
  .sc-stats b {
    font-weight: 400;
    color: var(--dim);
    margin-right: 3px;
  }
  .sc-sk {
    font: 600 10.5px var(--mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--accent);
  }
  .sc-more {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 8px;
    margin-top: -4px;
    background: none;
    border: 0;
    border-radius: 5px;
    color: var(--signal);
    font: 12px var(--sans);
    cursor: pointer;
    transition:
      background-color 160ms,
      color 160ms,
      transform 120ms;
  }
  .sc-more:hover {
    background: color-mix(in srgb, var(--signal) 10%, transparent);
    color: var(--signal-ink, var(--signal));
  }
  .sc-more:active {
    transform: scale(0.98);
  }
  .sc-hint {
    color: var(--dim);
  }
  .sc-acts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .sc-path {
    flex: 1;
    min-width: 0;
    font: 11px var(--mono);
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    text-align: right;
  }
  .sc-path.drag {
    cursor: grab;
  }
  .sc-tabs .pk-stn {
    font-size: 11px;
  }
  @media (prefers-reduced-motion: reduce) {
    .sc-sg,
    .sc-bar,
    .sc-grid-wrap {
      transition: none;
    }
  }
</style>
