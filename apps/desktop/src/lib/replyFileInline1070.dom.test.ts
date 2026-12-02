// @vitest-environment happy-dom
/*
 * Item 1070 (his words, 2026-12-01: models place images "at points they want … can they do the same for files?"):
 * `![caption](path)` naming a file that is not a picture or video leaves a placeholder where it stands; on the Mac
 * `use:replyFileInline` mounts the file's card (Open, Reveal) there once the backend finds the file; a file not
 * found, and the phone, keep the chip (badge + caption). The cards under the reply leave a placed file out.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync } from "svelte";
import { inlineFileTargets, inlineMediaTargets, renderMarkdown, renderReply } from "./markdown";
import { placedPaths, replyFileInline, type FoundFile } from "./replyFileInline";

const ROOT = "/Users/demo/work";
const text = [
  "The plan is written. Here it is:",
  "",
  "![Library plan](/Users/demo/work/.agents/notes/plan.md)",
  "",
  "And the paper I compared against: ![the paper](papers/paper.pdf) — read section 3.",
  "",
  "A figure stays a picture: ![loss](/tmp/loss.png)",
  "",
  "```",
  "![not this](/tmp/inside-code.md)",
  "```",
  "",
  "A deleted draft: ![old](/tmp/gone.md). And `notes/other.md` is only named.",
].join("\n");

let nodes: HTMLElement[] = [];
afterEach(() => {
  for (const n of nodes) n.remove();
  nodes = [];
});
const settle = async () => {
  for (let i = 0; i < 4; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};

describe("item 1070: a file placed where the reply puts it", () => {
  it("leaves a chip where it stands — badge and caption — in the reply and on the phone", () => {
    const html = renderReply(text);
    const at = html.indexOf('class="md-file"');
    expect(at).toBeGreaterThan(html.indexOf("The plan is written"));
    expect(at).toBeLessThan(html.indexOf("And the paper"));
    expect(html).toContain(`data-file-src="${encodeURIComponent("/Users/demo/work/.agents/notes/plan.md")}"`);
    expect(html).toContain('<span class="md-file-ext">md</span><em class="md-local-img">Library plan</em>');
    expect(html).toContain('<span class="md-file-ext">pdf</span>');
    // A picture is still 875's, and a fence is code.
    expect(html).toContain('class="md-media"');
    expect(html).not.toContain(`data-file-src="${encodeURIComponent("/tmp/inside-code.md")}"`);
    const phone = renderMarkdown(text, { breaks: true, localImagesAsText: true });
    expect(phone.match(/class="md-file"/g)?.length).toBe(3);
  });
  it("lists the placed files in order (no pictures, nothing in code)", () => {
    expect(inlineFileTargets(text)).toEqual(["/Users/demo/work/.agents/notes/plan.md", "papers/paper.pdf", "/tmp/gone.md"]);
    expect(inlineMediaTargets(text)).toEqual(["/tmp/loss.png"]);
    expect([...placedPaths(inlineFileTargets(text), [ROOT])]).toEqual([
      "/Users/demo/work/.agents/notes/plan.md",
      `${ROOT}/papers/paper.pdf`,
      "/tmp/gone.md",
    ]);
  });
  it("the Mac: each file found gets its card in place, with Open and Reveal; one not found stays the chip", async () => {
    const node = document.createElement("div");
    nodes.push(node);
    document.body.appendChild(node);
    node.innerHTML = renderReply(text);
    const asked: string[][] = [];
    const disk: Record<string, FoundFile> = {
      "/Users/demo/work/.agents/notes/plan.md": { path: "/Users/demo/work/.agents/notes/plan.md", size: 2867 },
      [`${ROOT}/papers/paper.pdf`]: { path: `${ROOT}/papers/paper.pdf`, size: 1_200_000 },
    };
    const opened: string[] = [];
    const revealed: string[] = [];
    const act = replyFileInline(node, {
      roots: [ROOT],
      lookup: async (paths) => {
        asked.push(paths);
        return paths.map((p) => disk[p] ?? null);
      },
      label: (p) => p.replace(`${ROOT}/`, ""),
      onopen: (p) => opened.push(p),
      onreveal: (p) => revealed.push(p),
    });
    await settle();
    expect(asked).toEqual([["/Users/demo/work/.agents/notes/plan.md", `${ROOT}/papers/paper.pdf`, "/tmp/gone.md"]]);
    const cards = [...node.querySelectorAll<HTMLElement>("[data-reply-file]")];
    expect(cards.map((c) => c.dataset.replyFile)).toEqual(["/Users/demo/work/.agents/notes/plan.md", `${ROOT}/papers/paper.pdf`]);
    // In place: the plan's card sits between the two paragraphs around it.
    const plan = cards[0];
    const flat = node.innerHTML;
    const at = flat.indexOf("data-reply-file=");
    expect(at).toBeGreaterThan(flat.indexOf("The plan is written"));
    expect(at).toBeLessThan(flat.indexOf("And the paper"));
    expect(plan.textContent).toContain("Library plan");
    expect(plan.textContent).toContain(".agents/notes/plan.md");
    expect(plan.textContent).toContain("2.8 KB");
    const btn = (c: HTMLElement, l: string) => [...c.querySelectorAll("button")].find((b) => b.textContent?.trim() === l)!;
    btn(plan, "Open").click();
    btn(cards[1], "Reveal").click();
    expect(opened).toEqual(["/Users/demo/work/.agents/notes/plan.md"]);
    expect(revealed).toEqual([`${ROOT}/papers/paper.pdf`]);
    // The deleted draft keeps its chip, no card.
    const gone = [...node.querySelectorAll<HTMLElement>(".md-file")].find((e) => e.textContent?.includes("old"))!;
    expect(gone.querySelector("[data-reply-file]")).toBeNull();
    // A redraw of the same HTML asks nothing new.
    node.innerHTML = renderReply(text);
    await settle();
    expect(asked.length).toBe(1);
    expect(node.querySelectorAll("[data-reply-file]").length).toBe(2);
    act.destroy();
    expect(node.querySelectorAll("[data-reply-file]").length).toBe(0);
  });
  it("the backend failing to look leaves every chip", async () => {
    const node = document.createElement("div");
    nodes.push(node);
    node.innerHTML = renderReply("![plan](/tmp/plan.md)");
    const lookup = vi.fn(async () => {
      throw new Error("no backend");
    });
    replyFileInline(node, { roots: [], lookup, label: (p) => p, onopen() {}, onreveal() {} });
    await settle();
    expect(lookup).toHaveBeenCalledTimes(1);
    expect(node.querySelector(".md-file")).toBeTruthy();
    expect(node.querySelector("[data-reply-file]")).toBeNull();
  });
});
