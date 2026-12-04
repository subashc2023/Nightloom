// @vitest-environment happy-dom
/*
 * Item 1155 (his report, 2026-12-04): a reply drew
 * `![Sample Exam 4](/Users/…/exam4/Exam 4-example.pdf)` as raw markdown — the space in the path ended
 * CommonMark's link target. Every syntax a reply names a local file with, × file kind, × path shape, renders as the
 * file's placeholder (card / picture) or a link — never as its markdown.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync } from "svelte";
import { inlineFileTargets, inlineMediaTargets, paragraphFileTargets, renderInline, renderMarkdown, renderReply, streamingTail } from "./markdown";
import { cardCandidates, placedFile, replyFileInline, type FoundFile } from "./replyFileInline";
import { localHrefPath, scanLocalTarget } from "./localLink";
import { pathCandidates } from "./cards";

const HIS =
  "![Sample Exam 4](/Users/swaraagsistla/Documents/ComputerScience/PersonalProjects/Nightloom/projects/ICS-51/.agents/files/exam4/Exam 4-example.pdf)";
const HIS_PATH = "/Users/swaraagsistla/Documents/ComputerScience/PersonalProjects/Nightloom/projects/ICS-51/.agents/files/exam4/Exam 4-example.pdf";

const dom = (html: string) => {
  const box = document.createElement("div");
  box.innerHTML = html;
  return box;
};

describe("item 1155: his exact line", () => {
  it("is a file placeholder, not raw markdown, on the Mac", () => {
    const box = dom(renderReply(`Here is the exam:\n\n${HIS}\n\nGood luck.`));
    expect(box.textContent).not.toContain("](");
    expect(box.textContent).not.toContain("![");
    const el = box.querySelector(".md-file")!;
    expect(el).not.toBeNull();
    expect(el.querySelector(".md-file-ext")!.textContent).toBe("pdf");
    expect(placedFile(el, [])).toEqual({ written: HIS_PATH, path: HIS_PATH, caption: "Sample Exam 4" });
  });
  it("is the chip on the phone", () => {
    const box = dom(renderMarkdown(HIS, { breaks: true, localImagesAsText: true }));
    expect(box.textContent).not.toContain("](");
    expect(box.querySelector(".md-file")).not.toBeNull();
  });
  it("is a placed file (the cards under the reply leave it out)", () => {
    expect(inlineFileTargets(HIS)).toEqual([HIS_PATH]);
  });
  it("hides while it streams in, then lands as the chip", () => {
    const half = HIS.slice(0, HIS.indexOf("Exam 4-") + 6);
    expect(streamingTail(half)).toBe("Sample Exam 4");
  });
});

const KINDS = [
  { name: "pdf", file: "Exam 4.pdf", media: false },
  { name: "markdown", file: "my notes.md", media: false },
  { name: "no extension", file: "Read Me", media: false },
  { name: "picture", file: "loss curve.png", media: true },
  { name: "video", file: "demo clip.mp4", media: true },
];
const SHAPES = [
  { name: "absolute with spaces", dir: "/Users/demo/My Files/" },
  { name: "home", dir: "~/Desktop/Class Notes/" },
  { name: "parentheses", dir: "/Users/demo/Exams (2026)/" },
  { name: "unicode", dir: "/Users/demo/Ünïcode – é/" },
  { name: "dot-relative", dir: "./out dir/" },
];

describe("item 1155: ![]() for every kind × path shape", () => {
  for (const k of KINDS)
    for (const s of SHAPES) {
      const path = s.dir + k.file;
      if (k.name === "no extension" && s.name === "dot-relative") continue;
      it(`${k.name}, ${s.name}`, () => {
        const box = dom(renderReply(`See ![cap](${path}) here.`));
        expect(box.textContent).not.toContain("](");
        if (k.media) {
          expect(box.querySelector(".md-media")).not.toBeNull();
          expect(inlineMediaTargets(`![cap](${path})`)).toEqual([path]);
        } else {
          const el = box.querySelector(".md-file")!;
          expect(el).not.toBeNull();
          expect(placedFile(el, ["/root"])!.written).toBe(path);
        }
      });
    }
  it("a %20-encoded path decodes to the file", () => {
    const box = dom(renderReply("![x](/Users/demo/Exam%204.pdf)"));
    expect(placedFile(box.querySelector(".md-file")!, [])!.path).toBe("/Users/demo/Exam 4.pdf");
  });
  it("a file:// URL with spaces", () => {
    const box = dom(renderReply("![x](file:///Users/demo/Exam 4.pdf)"));
    expect(placedFile(box.querySelector(".md-file")!, [])!.path).toBe("/Users/demo/Exam 4.pdf");
  });
  it("an <angle-bracketed> target (CommonMark's own way) still works", () => {
    const box = dom(renderReply("![x](</Users/demo/Exam 4.pdf>)"));
    expect(placedFile(box.querySelector(".md-file")!, [])!.path).toBe("/Users/demo/Exam 4.pdf");
  });
  it("a title is dropped from the path", () => {
    const box = dom(renderReply('![x](/Users/demo/Exam 4.pdf "the exam")'));
    expect(placedFile(box.querySelector(".md-file")!, [])!.path).toBe("/Users/demo/Exam 4.pdf");
  });
  it("a relative name with spaces resolves against the chat's folder", () => {
    const box = dom(renderReply("![x](exam4/Exam 4.pdf)"));
    expect(placedFile(box.querySelector(".md-file")!, ["/root"])!.path).toBe("/root/exam4/Exam 4.pdf");
  });
});

describe("item 1155: [text]() links with spaces", () => {
  it("is a link, its target the whole path", () => {
    const box = dom(renderReply("Open [the exam](/Users/demo/My Files/Exam 4.pdf) tonight."));
    const a = box.querySelector("a")!;
    expect(a).not.toBeNull();
    expect(a.textContent).toBe("the exam");
    expect(decodeURI(a.getAttribute("href")!)).toBe("/Users/demo/My Files/Exam 4.pdf");
    expect(box.textContent).not.toContain("](");
  });
  it("in a note or a one-line row too", () => {
    expect(dom(renderMarkdown("[a](/x/a b.md)")).querySelector("a")).not.toBeNull();
    expect(dom(renderInline("[a](/x/a b.md)")).querySelector("a")).not.toBeNull();
  });
});

describe("item 1155: what is never claimed", () => {
  it("inside code", () => {
    const box = dom(renderReply("`![x](/a b/c.pdf)`\n\n```\n![y](/a b/c.pdf)\n```"));
    expect(box.querySelector(".md-file")).toBeNull();
    expect(box.textContent).toContain("![x](/a b/c.pdf)");
  });
  it("a web URL or a prose bracket", () => {
    expect(scanLocalTarget("(https://x.y/a b)", 1)).toBeNull();
    expect(scanLocalTarget("(two words)", 1)).toBeNull();
    expect(dom(renderReply("[note](two words) here")).querySelector("a")).toBeNull();
  });
  it("a target over two lines", () => {
    expect(scanLocalTarget("(/a b\nc.pdf)", 1)).toBeNull();
  });
  it("a path with no space is marked's own (unchanged)", () => {
    expect(scanLocalTarget("(/a/report(1).pdf)", 1)).toBeNull();
    const box = dom(renderReply("![x](/a/report(1).pdf)"));
    expect(placedFile(box.querySelector(".md-file")!, [])!.path).toBe("/a/report(1).pdf");
  });
});

describe("item 1155: the cards under a reply find a spaced path where the reply marks its ends", () => {
  it("a link's target and a whole code span; bare prose stays a miss", () => {
    const t = "Read [the exam](/Users/demo/My Files/Exam 4.pdf) and `~/Desktop/Class Notes/week 3.md`; not /Users/demo/a b.pdf here.";
    const paths = pathCandidates(t, []).map((c) => c.path);
    expect(paths).toContain("/Users/demo/My Files/Exam 4.pdf");
    expect(paths).toContain("~/Desktop/Class Notes/week 3.md");
    expect(paths).not.toContain("/Users/demo/a b.pdf");
  });
  it("a linked file is a paragraph's (its card under it), a placed one is not a card down there", () => {
    const t = `Open [the exam](/Users/demo/My Files/Exam 4.pdf).\n\n${HIS}`;
    expect(paragraphFileTargets(t).map((p) => p.path)).toContain("/Users/demo/My Files/Exam 4.pdf");
    const { placed, candidates } = cardCandidates(t, []);
    expect(placed.has(HIS_PATH)).toBe(true);
    expect(candidates.map((c) => c.path)).not.toContain(HIS_PATH);
  });
});

describe("item 1155: localHrefPath", () => {
  it("names a file on this Mac, decoded; nothing else", () => {
    expect(localHrefPath("/Users/demo/Exam%204.pdf")).toBe("/Users/demo/Exam 4.pdf");
    expect(localHrefPath("file:///Users/demo/a.pdf")).toBe("/Users/demo/a.pdf");
    expect(localHrefPath("~/a%20b.md")).toBe("~/a b.md");
    expect(localHrefPath("./x.md")).toBe("./x.md");
    expect(localHrefPath("notes/a%20b.md")).toBe("notes/a b.md");
    for (const h of ["https://x.y/a", "//cdn.x/a", "#top", "mailto:a@b.c", "", null]) expect(localHrefPath(h)).toBeNull();
  });
});

let nodes: HTMLElement[] = [];
afterEach(() => {
  for (const n of nodes) n.remove();
  nodes = [];
});
const settle = async () => {
  for (let i = 0; i < 4; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};
const mountReply = (text: string, disk: Record<string, FoundFile>, fail = false) => {
  const node = document.createElement("div");
  nodes.push(node);
  document.body.appendChild(node);
  node.innerHTML = renderReply(text);
  const opened: string[] = [];
  const act = replyFileInline(node, {
    roots: ["/root"],
    lookup: async (paths) => {
      if (fail) throw new Error("no backend");
      return paths.map((p) => disk[p] ?? null);
    },
    label: (p) => p,
    onopen: (p) => opened.push(p),
    onreveal: () => {},
  });
  return { node, opened, act };
};

describe("item 1155: on the Mac", () => {
  it("his line becomes the exam's card, Open opens it", async () => {
    const { node, opened, act } = mountReply(`Here:\n\n${HIS}`, { [HIS_PATH]: { path: HIS_PATH, size: 250_000 } });
    await settle();
    const card = node.querySelector<HTMLElement>("[data-reply-file]")!;
    expect(card.dataset.replyFile).toBe(HIS_PATH);
    expect(card.textContent).toContain("Sample Exam 4");
    [...card.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Open")!.click();
    expect(opened).toEqual([HIS_PATH]);
    expect(node.textContent).not.toContain("](");
    act.destroy();
  });
  it("a missing file says so plainly; a backend that could not look does not claim it", async () => {
    const gone = mountReply("![old draft](/tmp/My Drafts/gone 1.md)", {});
    await settle();
    expect(gone.node.querySelector(".md-file-missing")?.textContent).toBe("not found");
    expect(gone.node.querySelector("[data-reply-file]")).toBeNull();
    gone.act.destroy();
    const blind = mountReply("![old draft](/tmp/My Drafts/gone 1.md)", {}, true);
    await settle();
    expect(blind.node.querySelector(".md-file-missing")).toBeNull();
    blind.act.destroy();
  });
  it("a click on a local link opens the file (relative resolved), never navigates", async () => {
    const { node, opened, act } = mountReply("See [the exam](/Users/demo/My Files/Exam 4.pdf), [notes](notes/a b.md) and [web](https://example.com).", {});
    await settle();
    const links = [...node.querySelectorAll("a")];
    const evs = links.map((a) => {
      const ev = new MouseEvent("click", { bubbles: true, cancelable: true });
      a.dispatchEvent(ev);
      return ev.defaultPrevented;
    });
    expect(opened).toEqual(["/Users/demo/My Files/Exam 4.pdf", "/root/notes/a b.md"]);
    expect(evs).toEqual([true, true, false]);
    act.destroy();
  });
  it("a linked file found on disk stands under its paragraph", async () => {
    const P = "/Users/demo/My Files/Exam 4.pdf";
    const node = document.createElement("div");
    nodes.push(node);
    document.body.appendChild(node);
    node.innerHTML = renderReply(`First, open [the exam](${P}).\n\nThen the rest.`);
    const act = replyFileInline(node, {
      roots: [],
      anchored: [{ path: P, written: P, label: "Exam 4.pdf", size: 10 }],
      lookup: async (ps) => ps.map(() => null),
      label: (p) => p,
      onopen: () => {},
      onreveal: () => {},
    });
    await settle();
    expect(node.querySelector(".md-file-anchor [data-reply-file]")).not.toBeNull();
    const flat = node.innerHTML;
    expect(flat.indexOf("md-file-anchor")).toBeGreaterThan(flat.indexOf("the exam"));
    expect(flat.indexOf("md-file-anchor")).toBeLessThan(flat.indexOf("Then the rest"));
    act.destroy();
  });
});
