// @vitest-environment happy-dom
/*
 * Item 1133 (his words, 2026-12-03: "why cant i click on this picture and doo all the zooming n ther functionality
 * that other images have"; "make the same func for all types of images bro"): a drawn SVG block, a web picture in
 * a reply and a thumbnail all open in the one full-size viewer (PictureViewer, item 885); Source and Copy do not.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync } from "svelte";
import { renderReply } from "./markdown";
import { dress } from "./diagrams";
import { DIAGRAM_CLASS } from "./diagramBlock";
import { closePicture, openPicture, pictureOpen, viewable } from "./pictureOpen";
import { replyMediaInline } from "./replyMediaInline";

// happy-dom's DOMPurify drops an SVG's elements (WebKit keeps them — the harness shows the block drawn); the SVG
// sanitiser's text pass alone stands in here, as it does wherever DOMPurify is not supported.
vi.mock("dompurify", async (orig) => {
  const m = (await orig()) as { default: object };
  return { default: new Proxy(m.default, { get: (t, k) => (k === "isSupported" ? false : Reflect.get(t, k)) }) };
});

// Item 1162: since 1161 the viewer has an in-transition only, so a viewer closed while it opens has its open motion
// cancelled (Svelte calls `animation.cancel()`). The Web Animations spec marks the rejected `finished` promise as
// handled on cancel (WebKit and Chrome do, so the app raises nothing); happy-dom rejects it unhandled, which vitest
// counts as 10 errors. Mark it handled here, as a browser would — only the cancel's AbortError, nothing else.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...args: Parameters<Element["animate"]>) {
  const a = animate.apply(this, args);
  a.finished.catch((e: unknown) => {
    if (!(e instanceof Error && e.name === "AbortError")) throw e;
  });
  return a;
};

// Item 1138: a closed viewer plays its close (140 ms) marked `data-closing`; the open one is the other.
const viewer = () => document.querySelector<HTMLElement>(".pv-over:not([data-closing])");
const click = (el: Element) => {
  el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
  flushSync();
};

let nodes: HTMLElement[] = [];
afterEach(() => {
  closePicture();
  flushSync();
  for (const n of nodes) n.remove();
  nodes = [];
});
const put = (html: string) => {
  const box = document.createElement("div");
  box.className = "markdown";
  box.innerHTML = html;
  document.body.appendChild(box);
  nodes.push(box);
  return box;
};

const SVG_SRC =
  '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><line x1="0" y1="0" x2="200" y2="100" stroke="black"/><text x="10" y="50">ALU</text></svg>';
/** The placeholder an ```svg block leaves (diagramBlock's renderer), as the reply's HTML holds it. */
const SVG_BLOCK = `<div class="${DIAGRAM_CLASS}" data-diagram="svg" data-diagram-src="${encodeURIComponent(SVG_SRC)}"><pre><code class="language-svg"></code></pre></div>`;

describe("item 1133: every picture opens in the one viewer", () => {
  it("openPicture shows the viewer on <body>; Close, Esc and a second picture each leave one or none", () => {
    openPicture({ src: "data:image/png;base64,AAAA", label: "one" });
    flushSync();
    expect(viewer()).toBeTruthy();
    expect(viewer()!.parentElement).toBe(document.body);
    openPicture({ src: "data:image/png;base64,BBBB", label: "two" });
    flushSync();
    expect(document.querySelectorAll(".pv-over:not([data-closing])").length).toBe(1);
    expect(viewer()!.querySelector("img")!.getAttribute("src")).toBe("data:image/png;base64,BBBB");
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    expect(viewer()).toBeNull();
    expect(pictureOpen()).toBe(false);
  });

  it("item 1162: Escape, a click outside and Close each unmount the viewer at once, mid-open", () => {
    const opened = () => {
      openPicture({ src: "data:image/png;base64,DDDD", label: "mid" });
      flushSync(); // the open motion has just started (200 ms): closing now cancels it
      expect(viewer()).toBeTruthy();
    };
    const gone = () => {
      expect(document.querySelector(".pv-over")).toBeNull();
      expect(pictureOpen()).toBe(false);
    };
    opened();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    gone();
    opened();
    click(viewer()!); // the dark layer around the picture
    gone();
    opened();
    const close = Array.from(viewer()!.querySelectorAll("button")).find((b) => b.textContent === "Close")!;
    click(close);
    gone();
  });

  it("a drawn SVG block: a click on the drawing opens it full size, on paper as drawn; Source and Copy do not", () => {
    const box = put(SVG_BLOCK);
    const el = box.querySelector(`.${DIAGRAM_CLASS}`)!;
    expect(el).toBeTruthy();
    dress(el, { copy: () => {} });
    expect(el.querySelector(".md-diagram-status")?.textContent ?? "no mount").toBe("");
    const img = el.querySelector<HTMLImageElement>(".md-diagram-img");
    expect(img).toBeTruthy();
    const buttons = Array.from(el.querySelectorAll<HTMLButtonElement>(".md-diagram-btn"));
    expect(buttons.map((b) => b.textContent)).toEqual(["Source", "Copy"]);
    for (const b of buttons) click(b);
    expect(viewer()).toBeNull();
    click(buttons[0]); // back to the drawing
    click(img!);
    expect(viewer()).toBeTruthy();
    const big = viewer()!.querySelector("img")!;
    expect(big.getAttribute("src")).toBe(img!.src);
    expect(big.classList.contains("svg")).toBe(img!.dataset.backing === "paper");
    expect(viewer()!.textContent).toContain("SVG");
  });

  it("a web picture in a reply opens full size; one inside a link stays the link's", () => {
    const box = put(renderReply("A chart: ![loss curve](https://example.com/loss.png)\n\n[![badge](https://example.com/b.png)](https://example.com)"));
    const act = replyMediaInline(box, { chat: null, roots: [] });
    const [pic, linked] = Array.from(box.querySelectorAll("img"));
    click(linked);
    expect(viewer()).toBeNull();
    click(pic);
    expect(viewer()).toBeTruthy();
    expect(viewer()!.querySelector("img")!.getAttribute("src")).toBe("https://example.com/loss.png");
    act.destroy();
  });

  it("use:viewable: a thumbnail's click opens it and goes no further", () => {
    const row = document.createElement("div");
    let rowClicks = 0;
    row.addEventListener("click", () => rowClicks++);
    const img = document.createElement("img");
    img.src = "data:image/png;base64,CCCC";
    img.alt = "shot.png";
    row.appendChild(img);
    document.body.appendChild(row);
    nodes.push(row);
    const act = viewable(img, { label: "shot.png" });
    expect(img.style.cursor).toBe("zoom-in");
    click(img);
    expect(viewer()).toBeTruthy();
    expect(rowClicks).toBe(0);
    act.destroy();
  });
});
