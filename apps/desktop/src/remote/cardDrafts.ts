/*
 * Item 1354 (the class of his "it jus deleted my comment"): what he types on the phone's ask and approval cards — the
 * card's note, an option's comment (item 712), a question's Other answer — and the options he picked, kept in
 * localStorage as he types, like the composer's drafts (`saveDraft`), so a reload, a relaunch or a tab the phone
 * evicted gives them back. Keyed by the request's id; an answer sent drops its entry; one untouched for two weeks
 * (a request long gone) is pruned at load.
 */

export const CARD_DRAFTS_KEY = "nightloom.phone.cardDrafts";
const KEEP_MS = 14 * 24 * 3600 * 1000;

export interface CardDrafts {
  notes: Record<string, string>;
  others: Record<string, Record<number, string>>;
  optNotes: Record<string, Record<number, Record<string, string>>>;
  picks: Record<string, Record<number, string[]>>;
}

type Entry = { at: number; note?: string; others?: Record<number, string>; optNotes?: Record<number, Record<string, string>>; picks?: Record<number, string[]> };

const obj = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

/** Whether a card holds anything worth keeping. Pure. */
function hasWords(e: Omit<Entry, "at">): boolean {
  if (e.note?.trim()) return true;
  if (e.others && Object.values(e.others).some((s) => typeof s === "string" && s.trim() !== "")) return true;
  if (e.optNotes && Object.values(e.optNotes).some((m) => obj(m) && Object.values(m).some((s) => typeof s === "string" && s.trim() !== ""))) return true;
  return !!e.picks && Object.values(e.picks).some((l) => Array.isArray(l) && l.length > 0);
}

/** What the page starts with: every kept card, pruned of old ones; malformed parts cost only themselves. */
export function loadCardDrafts(storage: Pick<Storage, "getItem"> | null = typeof localStorage === "undefined" ? null : localStorage, now = Date.now()): CardDrafts {
  const out: CardDrafts = { notes: {}, others: {}, optNotes: {}, picks: {} };
  let raw: unknown;
  try {
    raw = JSON.parse(storage?.getItem(CARD_DRAFTS_KEY) ?? "{}");
  } catch {
    return out;
  }
  if (!obj(raw)) return out;
  for (const [id, e] of Object.entries(raw)) {
    if (!obj(e) || typeof e.at !== "number" || now - e.at > KEEP_MS) continue;
    if (typeof e.note === "string") out.notes[id] = e.note;
    if (obj(e.others)) out.others[id] = e.others as Record<number, string>;
    if (obj(e.optNotes)) out.optNotes[id] = e.optNotes as Record<number, Record<string, string>>;
    if (obj(e.picks)) out.picks[id] = e.picks as Record<number, string[]>;
  }
  return out;
}

/** Written as he types. A card's `at` is kept while its contents are unchanged, so pruning counts from his last edit. */
export function saveCardDrafts(d: CardDrafts, storage: Pick<Storage, "getItem" | "setItem" | "removeItem"> | null = typeof localStorage === "undefined" ? null : localStorage, now = Date.now()): void {
  if (!storage) return;
  let old: Record<string, Entry> = {};
  try {
    const v: unknown = JSON.parse(storage.getItem(CARD_DRAFTS_KEY) ?? "{}");
    if (obj(v)) old = v as Record<string, Entry>;
  } catch {
    // a broken store is replaced
  }
  const ids = new Set([...Object.keys(d.notes), ...Object.keys(d.others), ...Object.keys(d.optNotes), ...Object.keys(d.picks)]);
  const out: Record<string, Entry> = {};
  for (const id of ids) {
    const e: Omit<Entry, "at"> = {
      ...(d.notes[id] ? { note: d.notes[id] } : {}),
      ...(d.others[id] ? { others: d.others[id] } : {}),
      ...(d.optNotes[id] ? { optNotes: d.optNotes[id] } : {}),
      ...(d.picks[id] ? { picks: d.picks[id] } : {}),
    };
    if (!hasWords(e)) continue;
    const was = old[id];
    let at = now;
    if (obj(was) && typeof was.at === "number") {
      const { at: kept, ...rest } = was;
      if (JSON.stringify(rest) === JSON.stringify(e)) at = kept;
    }
    out[id] = { at, ...e };
  }
  try {
    if (Object.keys(out).length === 0) storage.removeItem(CARD_DRAFTS_KEY);
    else storage.setItem(CARD_DRAFTS_KEY, JSON.stringify(out));
  } catch {
    // Storage off: the card lives in the page's state only.
  }
}
