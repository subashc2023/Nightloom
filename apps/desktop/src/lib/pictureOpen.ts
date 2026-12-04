/**
 * Item 1133 (his words, 2026-12-03: "why cant i click on this picture and doo all the zooming n ther functionality
 * that other images have"; widened: "make the same func for all types of images bro"): every picture in Nightloom
 * opens in the one full-size viewer, `PictureViewer` (item 885: click to zoom on a spot, pinch, pan, Esc/outside/
 * Close leaves). Svelte surfaces that already render `<PictureViewer>` keep doing so; this is the same viewer for
 * pictures drawn outside a component — a drawn SVG or Mermaid block (`diagrams.ts`), a web picture in a reply's
 * markdown — and for thumbnails, through `use:viewable`. One viewer at a time: opening another closes the first.
 */
import { mount, unmount } from "svelte";
import PictureViewer from "./PictureViewer.svelte";
import type { PictureFrom } from "./pictureMotion";
import { fromOf } from "./pictureMotion";

export interface OpenPicture {
  src: string;
  alt?: string;
  /** The line under the picture. */
  label?: string;
  /** Drawn on white paper (an SVG whose black lines need it, as the block drew it). */
  svg?: boolean;
  /** Item 1138: the clicked picture's rectangle; the viewer grows out of it. */
  from?: PictureFrom;
}

let shown: { app: Record<string, unknown>; holder: HTMLElement } | null = null;

/** Close the viewer `openPicture` opened, if any. */
export function closePicture(): void {
  const s = shown;
  if (!s) return;
  shown = null;
  // Item 1138: the close motion. Item 1138b: it plays on a stand-in (`pvClose`), so the viewer goes at once; `outro`
  // only waits on in-transitions, which end at once on a close.
  void Promise.resolve(unmount(s.app, { outro: true })).finally(() => s.holder.remove());
}

/** Whether the viewer `openPicture` opened is showing. */
export function pictureOpen(): boolean {
  return shown !== null;
}

/** Show a picture full size in the shared viewer. */
export function openPicture(p: OpenPicture): void {
  if (typeof document === "undefined" || !p.src) return;
  closePicture();
  // PictureViewer moves its layer onto <body> itself; the holder only hosts the mount.
  const holder = document.createElement("div");
  holder.hidden = true;
  document.body.appendChild(holder);
  const app = mount(PictureViewer, {
    target: holder,
    props: { src: p.src, alt: p.alt ?? p.label ?? "Picture", label: p.label, svg: p.svg ?? false, onclose: closePicture, from: p.from },
    intro: true,
  });
  shown = { app, holder };
}

export interface ViewableOptions {
  label?: string;
  svg?: boolean;
  /** Open nothing (the thumbnail's own click means something else). */
  off?: boolean;
}

/**
 * `use:viewable` on an `<img>`: a click opens it full size in the shared viewer (the click goes no further — not to
 * a chip, a row or a menu under it).
 */
export function viewable(img: HTMLImageElement, options: ViewableOptions = {}) {
  let opts = options;
  const paint = () => {
    img.style.cursor = opts.off ? "" : "zoom-in";
  };
  const onclick = (e: MouseEvent) => {
    if (opts.off) return;
    const src = img.currentSrc || img.src;
    if (!src) return;
    e.preventDefault();
    e.stopPropagation();
    openPicture({ src, alt: img.alt, label: opts.label ?? (img.alt || undefined), svg: opts.svg, from: fromOf(img) });
  };
  paint();
  img.addEventListener("click", onclick);
  return {
    update(next: ViewableOptions = {}) {
      opts = next;
      paint();
    },
    destroy() {
      img.removeEventListener("click", onclick);
    },
  };
}
