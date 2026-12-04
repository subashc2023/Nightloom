// @vitest-environment happy-dom
/*
 * Item 1155 (his report, 2026-12-04): a reply drew
 * `![Sample Exam 4](/Users/…/exam4/Exam 4-example.pdf)` as raw markdown — the space in the path ended
 * CommonMark's link target. Every syntax a reply names a local file with, × file kind, × path shape, renders as the
 * file's placeholder (card / picture) or a link — never as its markdown.
 */
import { describe, expect, it } from "vitest";
import { inlineFileTargets, inlineMediaTargets, renderInline, renderMarkdown, renderReply, streamingTail } from "./markdown";
import { placedFile } from "./replyFileInline";
import { scanLocalTarget } from "./localLink";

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
