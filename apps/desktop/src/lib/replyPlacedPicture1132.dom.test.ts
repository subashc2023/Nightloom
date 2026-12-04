// @vitest-environment happy-dom
/*
 * Item 1132 (his report, 2026-12-03: "make sure the model actually put the note at the bottom and didnt put it
 * higher up"): his ICS 51 reply placed `![…](/abs/…/arch-155.png)` right under "## Chunk 1 (updated)", yet a card
 * for arch-155.png stood under the reply's last paragraph. 1070 left out of the cards under a reply only the
 * non-picture files placed with `![…](…)`; a picture placed that way (875 draws it where it stands) was still
 * named by its path, found on disk, and carded at the bottom. The fixture is that reply's exact text.
 */
import { describe, expect, it } from "vitest";
import reply from "./__fixtures__/reply1132.md?raw";
import { MEDIA_CLASS, paragraphFileTargets, renderReply } from "./markdown";
import { cardCandidates, splitNamed, type FoundFile } from "./replyFileInline";

const PIC = "/Users/swaraagsistla/Documents/ComputerScience/PersonalProjects/Nightloom/projects/ICS-51/.agents/notes/exam4/img/arch-155.png";

/** What the cards under the reply would hold; `disk` the files `namedFiles` finds (all, by default — as it found the slide). */
function cards(text: string, roots: string[] = [], disk?: Set<string>) {
  const { placed, candidates } = cardCandidates(text, roots);
  const found: (FoundFile | null)[] = candidates.map((c) => (!disk || disk.has(c.path) ? { path: c.path, size: 113417 } : null));
  return splitNamed(found, candidates, paragraphFileTargets(text), (p) => placed.has(p), (p) => p);
}

describe("item 1132: a picture placed mid-reply is not carded under the reply", () => {
  it("his reply: the slide is drawn right after the Chunk 1 heading, and no card for it anywhere else", () => {
    expect(reply.length).toBe(3219);
    const { down, under } = cards(reply);
    expect(down.map((f) => f.path)).not.toContain(PIC);
    expect(under.map((f) => f.path)).not.toContain(PIC);

    const box = document.createElement("div");
    box.innerHTML = renderReply(reply);
    const heading = Array.from(box.querySelectorAll("h2")).find((h) => h.textContent?.startsWith("Chunk 1 (updated)"));
    expect(heading).toBeTruthy();
    const next = heading!.nextElementSibling!;
    const media = next.querySelector(`.${MEDIA_CLASS}`);
    expect(media).toBeTruthy();
    expect(decodeURIComponent(media!.getAttribute("data-media-src") ?? "")).toBe(PIC);
    expect(box.querySelectorAll(`.${MEDIA_CLASS}`).length).toBe(1);
  });

  it("each way a reply names a file still places as 1070 intended", () => {
    const text = [
      "Intro.",
      "",
      "![slide](/tmp/w/fig.png)",
      "",
      "A bare picture path /tmp/w/bare.png in prose.",
      "",
      "The plan is at /tmp/w/plan.md for reading.",
      "",
      "See [the notes](/tmp/w/notes.md) too.",
      "",
      "![report](/tmp/w/report.md)",
      "",
      "![rel](img/rel.png) and ![spaced](</tmp/w/my fig.png>)",
      "",
      "- in a list: /tmp/w/run.log",
    ].join("\n");
    const { placed, candidates } = cardCandidates(text, ["/root"]);
    // Placed with ![…](…): a picture (875), a relative picture, one with spaces, and a file (1070) — none carded.
    for (const p of ["/tmp/w/fig.png", "/root/img/rel.png", "/tmp/w/my fig.png", "/tmp/w/report.md"]) expect(placed.has(p)).toBe(true);
    const paths = candidates.map((c) => c.path);
    expect(paths).not.toContain("/tmp/w/fig.png");
    expect(paths).not.toContain("/tmp/w/report.md");
    // On disk: every whole path (a fragment like "/tmp/w/my" of the spaced one is not a file).
    const disk = new Set(["/tmp/w/fig.png", "/tmp/w/bare.png", "/tmp/w/plan.md", "/tmp/w/notes.md", "/tmp/w/report.md", "/tmp/w/my fig.png", "/tmp/w/run.log"]);
    const { down, under } = cards(text, ["/root"], disk);
    // A bare picture path keeps its card under the reply (as before 1132); prose files stand under their paragraph;
    // a list's file stays under the reply.
    expect(down.map((f) => f.path)).toEqual(expect.arrayContaining(["/tmp/w/bare.png", "/tmp/w/run.log"]));
    expect(under.map((f) => f.path)).toEqual(["/tmp/w/plan.md", "/tmp/w/notes.md"]);
  });
});
