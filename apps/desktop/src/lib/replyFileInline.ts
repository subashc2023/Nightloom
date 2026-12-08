/**
 * Item 1070 (his words, 2026-12-01: "could it in theory be placed where the
 * model wanted it to be placed?"): a file the reply places with a markdown
 * image, `![caption](path)`, is its card at that spot — as 875 draws a
 * picture where the reply put it. `markdown.ts` leaves a placeholder
 * (`FILE_CLASS`, a chip: badge and caption); on the Mac this action asks the
 * backend whether the file is there (`named_files`, the same check the cards
 * under a reply make) and mounts `ReplyFileCard` — Open, Reveal — in it. A
 * file not found stays the chip. The phone keeps the chip (it opens nothing
 * on the Mac's disk). A path only named in a sentence stays a card under the
 * reply, as before; `inlineFileTargets` is what those cards leave out.
 */
import { mount, unmount } from "svelte";
import ReplyFileCard from "./ReplyFileCard.svelte";
import { FILE_CLASS, inlineFileTargets, inlineMediaTargets, localMediaTarget } from "./markdown";
import { pathCandidates } from "./cards";
import { resolveMedia } from "./replyMedia";
import { localHrefPath } from "./localLink";
import "./replyMediaInline.css";

export const FILE_MOUNT_CLASS = "md-file-mount";
/** Item 1155: the words a placed file's chip gains when the file is not on disk. */
export const FILE_MISSING_CLASS = "md-file-missing";
export const FILE_MISSING_TEXT = "not found";
/** Block elements a reply draws: anything else directly in it is a paragraph's loose inline text. */
const BLOCK = /^(P|UL|OL|DL|PRE|DIV|TABLE|BLOCKQUOTE|H[1-6]|HR|SECTION|DETAILS|FIGURE|ASIDE|NAV)$/;

/** Item 1070b: the block holding a named file's card under the paragraph that first names it. */
export const FILE_ANCHOR_CLASS = "md-file-anchor";

/** Item 1070b: a file found on disk that a prose paragraph names, its card to stand under that paragraph. */
export interface AnchoredFile {
  path: string;
  /** The path as the reply wrote it, to find the paragraph by. */
  written: string;
  label: string;
  size: number;
}

export interface FoundFile {
  path: string;
  size: number;
  /** Item 1221: a folder — before, `named_files` answered null for one and its chip said "not found". */
  dir?: boolean;
}

export interface ReplyFileInlineOptions {
  /** The chat's folders, the first resolving a relative path. */
  roots: string[];
  /** Item 1070b: files a paragraph names (settled replies only), each drawn under the first paragraph naming it. */
  anchored?: AnchoredFile[];
  /** Which of these paths are files on disk, in order (`api.namedFiles`). */
  lookup: (paths: string[]) => Promise<(FoundFile | null)[]>;
  label: (path: string) => string;
  onopen: (path: string, e: MouseEvent) => void;
  onreveal: (path: string) => void;
}

/** A placeholder's file: as written and resolved, or null if it is not one. */
export function placedFile(el: Element, roots: string[]): { written: string; path: string; caption: string } | null {
  const raw = el.getAttribute("data-file-src");
  if (raw === null) return null;
  let href: string;
  try {
    href = decodeURIComponent(raw);
  } catch {
    return null;
  }
  // Item 1221: a folder written with its trailing slash (`/a/b/`) is the folder — before, it was no chip at all.
  const written = localMediaTarget(href).replace(/(.)\/+$/, "$1");
  if (!written || written === "/") return null;
  const caption = el.querySelector(".md-local-img")?.textContent?.trim() ?? "";
  return { written, path: resolveMedia(written, roots), caption };
}

/**
 * Item 1070b: the files found on disk, split — one a prose paragraph names (`paragraphFileTargets`) stands
 * under that paragraph; the rest keep their card under the reply. `found[i]` answers `candidates[i]`; a file
 * not found (null), a placed one and a memory file the hits already link are neither; nor a folder (item 1221 —
 * backlog 078's rule: a folder a sentence names stays text).
 */
export function splitNamed(
  found: (FoundFile | null)[],
  candidates: { path: string }[],
  para: { written: string; path: string }[],
  skip: (path: string) => boolean,
  label: (path: string) => string,
): { down: { path: string; label: string; size: number }[]; under: AnchoredFile[] } {
  const inPara = new Map(para.map((t) => [t.path, t.written]));
  const down: { path: string; label: string; size: number }[] = [];
  const under: AnchoredFile[] = [];
  found.forEach((f, i) => {
    if (!f || f.dir || skip(f.path)) return;
    const card = { path: f.path, label: label(f.path), size: f.size };
    const written = inPara.get(candidates[i]?.path ?? "");
    if (written !== undefined) under.push({ ...card, written });
    else down.push(card);
  });
  return { down, under };
}

/** The resolved paths of the files a reply's text places (for the cards under it to leave out). */
export function placedPaths(written: string[], roots: string[]): Set<string> {
  return new Set(written.map((w) => resolveMedia(w, roots)));
}

/**
 * The paths a reply's cards under it ask the disk about: every path the text names (`pathCandidates`) but those
 * the reply draws where it stands — a file placed with `![caption](path)` (1070) and, item 1132, a picture or
 * video placed the same way (875 draws it there). Without the second, `![slide](/abs/fig.png)` under a heading
 * was drawn in place and again as a card under the last paragraph.
 */
export function cardCandidates(text: string, roots: string[]): { placed: Set<string>; candidates: { written: string; path: string }[] } {
  const placed = placedPaths([...inlineFileTargets(text), ...inlineMediaTargets(text)], roots);
  return { placed, candidates: pathCandidates(text, roots).filter((c) => !placed.has(c.path)) };
}

export function replyFileInline(node: HTMLElement, options: ReplyFileInlineOptions) {
  let opts = options;
  const made = new Map<Element, { app: Record<string, unknown>; key: string }>();
  // What the backend said of a path: a file, or not one. A path asked once is not asked again while drawn.
  const known = new Map<string, FoundFile | null>();
  const asking = new Set<string>();
  // Item 1155: paths the backend could not look up — not known to be missing, so no "not found".
  const unasked = new Set<string>();
  let alive = true;
  const drop = (el: Element) => {
    const m = made.get(el);
    if (!m) return;
    made.delete(el);
    void unmount(m.app);
    el.querySelector(`:scope > .${FILE_MOUNT_CLASS}`)?.remove();
  };
  // Item 1070b: the cards under paragraphs, by path.
  const under = new Map<string, { app: Record<string, unknown>; wrap: HTMLElement; para: Node | null; key: string }>();
  const unanchor = (path: string) => {
    const u = under.get(path);
    if (!u) return;
    under.delete(path);
    void unmount(u.app);
    u.wrap.remove();
  };
  /**
   * Where the first prose paragraph naming `written` ends: a `<p>` (or a quote's) — not a list, a table, code
   * or any other block — or a run of loose inline text, which is how a reply's first paragraph is drawn.
   */
  const paraOf = (written: string): Node | null => {
    const names = (nodes: Node[]) =>
      nodes.some((n) => {
        if ((n.textContent ?? "").includes(written)) return true;
        if (!(n instanceof Element)) return false;
        // A path given as a link's target, `[the plan](/x/plan.md)`, shows its words, not the path.
        const links = n.matches("a[href]") ? [n] : Array.from(n.querySelectorAll("a[href]"));
        // Item 1155: a target with a space is written into the href %20-encoded.
        return links.some((a) => {
          const h = a.getAttribute("href") ?? "";
          return h.includes(written) || (localHrefPath(h) ?? "").includes(written);
        });
      });
    const walk = (box: Element): Node | null => {
      let run: Node[] = [];
      const flush = () => {
        const hit = run.length > 0 && names(run) ? run[run.length - 1] : null;
        run = [];
        return hit;
      };
      for (const c of Array.from(box.childNodes)) {
        if (c instanceof Element && (BLOCK.test(c.tagName) || c.classList.contains(FILE_ANCHOR_CLASS))) {
          const hit = flush();
          if (hit) return hit;
          if (c.tagName === "P" && names([c])) return c;
          if (c.tagName === "BLOCKQUOTE") {
            const inner = walk(c);
            if (inner) return inner;
          }
          continue;
        }
        run.push(c);
      }
      return flush();
    };
    return walk(node);
  };
  const anchor = () => {
    const want = opts.anchored ?? [];
    const keep = new Set(want.map((a) => a.path));
    for (const path of Array.from(under.keys())) if (!keep.has(path)) unanchor(path);
    for (const a of want) {
      // A paragraph that no longer stands (redrawn), or a file the reply does not name there, is found again;
      // one whose paragraph is gone goes at the reply's end — never lost.
      const para = paraOf(a.written);
      const key = `${a.label}\0${a.size}`;
      const had = under.get(a.path);
      if (had && had.key === key && had.para === para && had.wrap.isConnected && had.wrap.parentNode === (para?.parentNode ?? node)) continue;
      unanchor(a.path);
      const wrap = document.createElement("div");
      wrap.className = FILE_ANCHOR_CLASS;
      if (para) {
        // After the paragraph and any cards already under it, in the order the reply names them.
        let after: Node = para;
        while (after.nextSibling instanceof Element && after.nextSibling.classList.contains(FILE_ANCHOR_CLASS)) after = after.nextSibling;
        after.parentNode?.insertBefore(wrap, after.nextSibling);
      } else node.appendChild(wrap);
      const app = mount(ReplyFileCard, {
        target: wrap,
        props: {
          path: a.path,
          label: a.label,
          caption: "",
          size: a.size,
          onopen: (p: string, e: MouseEvent) => opts.onopen(p, e),
          onreveal: (p: string) => opts.onreveal(p),
        },
      });
      under.set(a.path, { app, wrap, para, key });
    }
  };
  const dress = () => {
    anchor();
    for (const el of Array.from(made.keys())) if (!node.contains(el)) drop(el);
    const ask: string[] = [];
    for (const el of Array.from(node.querySelectorAll(`.${FILE_CLASS}`))) {
      const f = placedFile(el, opts.roots);
      if (!f) {
        drop(el);
        continue;
      }
      if (!known.has(f.path)) {
        if (!asking.has(f.path)) ask.push(f.path);
        continue;
      }
      const found = known.get(f.path) ?? null;
      const key = `${f.path}\0${f.caption}\0${found ? `${found.size}${found.dir ? "/" : ""}` : "none"}`;
      const had = made.get(el);
      if (had && had.key === key && el.querySelector(`:scope > .${FILE_MOUNT_CLASS}`)) continue;
      if (had) drop(el);
      el.querySelector(`:scope > .${FILE_MOUNT_CLASS}`)?.remove();
      // Item 1155: a file not on disk says so plainly, rather than a chip that does nothing.
      const missing = el.querySelector(`:scope > .${FILE_MISSING_CLASS}`);
      if (!found) {
        if (!missing && !unasked.has(f.path)) {
          const note = document.createElement("span");
          note.className = FILE_MISSING_CLASS;
          note.textContent = FILE_MISSING_TEXT;
          el.appendChild(note);
          el.setAttribute("title", `${f.path} — not found on this Mac`);
        }
        continue;
      }
      missing?.remove();
      el.removeAttribute("title");
      const target = document.createElement("span");
      target.className = FILE_MOUNT_CLASS;
      el.appendChild(target);
      const app = mount(ReplyFileCard, {
        target,
        props: {
          path: found.path,
          label: opts.label(found.path),
          caption: f.caption,
          size: found.size,
          dir: found.dir ?? false,
          onopen: (p: string, e: MouseEvent) => opts.onopen(p, e),
          onreveal: (p: string) => opts.onreveal(p),
        },
      });
      made.set(el, { app, key });
    }
    if (ask.length > 0) {
      for (const p of ask) asking.add(p);
      void opts
        .lookup(ask)
        .then((res) => {
          ask.forEach((p, i) => known.set(p, res[i] ?? null));
        })
        .catch(() => {
          // The backend could not look: each stays its chip.
          for (const p of ask) {
            known.set(p, null);
            unasked.add(p);
          }
        })
        .finally(() => {
          for (const p of ask) asking.delete(p);
          if (alive) dress();
        });
    }
  };
  // Item 1155: a link to a local file (`[the exam](/x/Exam 4.pdf)`, `<file:///x/a.pdf>`) opens it as the cards do;
  // before, nothing caught the click and the webview navigated to the path.
  const onclick = (e: MouseEvent) => {
    const a = e.target instanceof Element ? e.target.closest("a[href]") : null;
    if (!a || !node.contains(a) || a.classList.contains("mem-ref")) return;
    const p = localHrefPath(a.getAttribute("href"));
    if (!p) return;
    e.preventDefault();
    // Opened here: App's fallback (any other surface's link) must not open it a second time.
    e.stopPropagation();
    opts.onopen(resolveMedia(p, opts.roots), e);
  };
  node.addEventListener("click", onclick);
  dress();
  const obs = new MutationObserver(dress);
  obs.observe(node, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-file-src"] });
  return {
    update(next: ReplyFileInlineOptions) {
      const changed = next.roots.join("\0") !== opts.roots.join("\0");
      opts = next;
      anchor();
      if (changed) {
        known.clear();
        unasked.clear();
        for (const el of Array.from(made.keys())) drop(el);
        dress();
      }
    },
    destroy() {
      alive = false;
      obs.disconnect();
      node.removeEventListener("click", onclick);
      for (const el of Array.from(made.keys())) drop(el);
      for (const path of Array.from(under.keys())) unanchor(path);
    },
  };
}
