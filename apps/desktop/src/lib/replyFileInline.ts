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
import { FILE_CLASS, localMediaTarget } from "./markdown";
import { resolveMedia } from "./replyMedia";
import "./replyMediaInline.css";

export const FILE_MOUNT_CLASS = "md-file-mount";

export interface FoundFile {
  path: string;
  size: number;
}

export interface ReplyFileInlineOptions {
  /** The chat's folders, the first resolving a relative path. */
  roots: string[];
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
  const written = localMediaTarget(href);
  if (!written || written.endsWith("/")) return null;
  const caption = el.querySelector(".md-local-img")?.textContent?.trim() ?? "";
  return { written, path: resolveMedia(written, roots), caption };
}

/** The resolved paths of the files a reply's text places (for the cards under it to leave out). */
export function placedPaths(written: string[], roots: string[]): Set<string> {
  return new Set(written.map((w) => resolveMedia(w, roots)));
}

export function replyFileInline(node: HTMLElement, options: ReplyFileInlineOptions) {
  let opts = options;
  const made = new Map<Element, { app: Record<string, unknown>; key: string }>();
  // What the backend said of a path: a file, or not one. A path asked once is not asked again while drawn.
  const known = new Map<string, FoundFile | null>();
  const asking = new Set<string>();
  let alive = true;
  const drop = (el: Element) => {
    const m = made.get(el);
    if (!m) return;
    made.delete(el);
    void unmount(m.app);
    el.querySelector(`:scope > .${FILE_MOUNT_CLASS}`)?.remove();
  };
  const dress = () => {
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
      const key = `${f.path}\0${f.caption}\0${found ? found.size : "none"}`;
      const had = made.get(el);
      if (had && had.key === key && el.querySelector(`:scope > .${FILE_MOUNT_CLASS}`)) continue;
      if (had) drop(el);
      el.querySelector(`:scope > .${FILE_MOUNT_CLASS}`)?.remove();
      if (!found) continue;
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
          for (const p of ask) known.set(p, null);
        })
        .finally(() => {
          for (const p of ask) asking.delete(p);
          if (alive) dress();
        });
    }
  };
  dress();
  const obs = new MutationObserver(dress);
  obs.observe(node, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-file-src"] });
  return {
    update(next: ReplyFileInlineOptions) {
      const changed = next.roots.join("\0") !== opts.roots.join("\0");
      opts = next;
      if (changed) {
        known.clear();
        for (const el of Array.from(made.keys())) drop(el);
        dress();
      }
    },
    destroy() {
      alive = false;
      obs.disconnect();
      for (const el of Array.from(made.keys())) drop(el);
    },
  };
}
