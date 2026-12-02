/**
 * A rename shows at once (item 1067, his report 2026-12-01: "once i clicked
 * enter it stayed w the previous name for like 2-3 seconds"). The row took its
 * name from the listing re-read after the write, which on his 1,800-chat list
 * takes seconds; now the name he typed is laid over every listing until one
 * carries it — so a re-read that started before the write cannot put the old
 * name back for a moment either. A failed write takes it off again.
 *
 * Every place a chat's name shows (the sidebar row, its tab, the title bar,
 * the rail's thread groups) reads `app.sessions`, so laying it over the rows
 * covers them all.
 */

const pending = new Map<string, string>();

/** Show `title` on chat `id` until a listing carries it. */
export function holdRename(id: string, title: string): void {
  // The backend keeps the name trimmed; held untrimmed, a listing would never match it.
  pending.set(id, title.trim());
}

/** Stop holding a name: its write failed, or the listing re-read after it is in. */
export function dropRename(id: string): void {
  pending.delete(id);
}

/** Whether a name is held for `id` (for the tests). */
export function heldRename(id: string): string | undefined {
  return pending.get(id);
}

/**
 * The rows with every held name laid over them. A row that already carries
 * its held name lets it go: the write has reached the listing. Returns the
 * same array when nothing is held, so an unchanged list stays unchanged.
 */
export function withRenames<T extends { id: string; title?: string | null }>(rows: T[]): T[] {
  if (pending.size === 0) return rows;
  return rows.map((r) => {
    const t = pending.get(r.id);
    if (t === undefined) return r;
    if (r.title === t) {
      pending.delete(r.id);
      return r;
    }
    return { ...r, title: t };
  });
}
