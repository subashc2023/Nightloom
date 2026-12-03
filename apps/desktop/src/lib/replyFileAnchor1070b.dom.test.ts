// @vitest-environment happy-dom
/*
 * Item 1070b (his words, 2026-12-03: "show notes n shit in the middle of responses instead of just at the bottom"):
 * a file a prose paragraph names by absolute path, found on disk, gets its card right under the paragraph that first
 * names it; one named only in a list or code keeps its card under the reply. Usage pass: several files in one
 * paragraph, one named twice, a path in code, a missing file, a marker and a bare mention of one file, pictures.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync } from "svelte";
import { inlineFileTargets, paragraphFileTargets, renderReply } from "./markdown";
import { pathCandidates } from "./cards";
import { placedPaths, replyFileInline, splitNamed, type AnchoredFile, type FoundFile } from "./replyFileInline";

const text = [
  "I wrote the plan to /tmp/w/plan.md and the notes to `/tmp/w/notes.md`; the plan is the one to read.",
  "",
  "Then the run went fine. The plan (/tmp/w/plan.md) is named again here.",
  "",
  "- the log: /tmp/w/run.log",
  "",
  "```",
  "cat /tmp/w/inside.md",
  "```",
  "",
  "A draft I removed: /tmp/w/gone.md. The figure is ![loss](/tmp/w/loss.png) and the figure file /tmp/w/fig.png.",
  "",
  "Placed: ![report](/tmp/w/report.md), also named bare as /tmp/w/report.md.",
].join("\n");

const disk: Record<string, FoundFile> = {
  "/tmp/w/plan.md": { path: "/tmp/w/plan.md", size: 2048 },
  "/tmp/w/notes.md": { path: "/tmp/w/notes.md", size: 512 },
  "/tmp/w/run.log": { path: "/tmp/w/run.log", size: 100 },
  "/tmp/w/inside.md": { path: "/tmp/w/inside.md", size: 1 },
  "/tmp/w/report.md": { path: "/tmp/w/report.md", size: 300 },
};

let nodes: HTMLElement[] = [];
afterEach(() => {
  for (const n of nodes) n.remove();
  nodes = [];
});
const settle = async () => {
  for (let i = 0; i < 4; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};

function split() {
  const placed = placedPaths(inlineFileTargets(text), []);
  const candidates = pathCandidates(text, []).filter((c) => !placed.has(c.path));
  const found = candidates.map((c) => disk[c.path] ?? null);
  return splitNamed(found, candidates, paragraphFileTargets(text), (p) => placed.has(p), (p) => p);
}

describe("item 1070b: a named file's card under the paragraph that names it", () => {
  it("lists paragraph-named files once, in order — not lists, not code, not pictures", () => {
    expect(paragraphFileTargets(text).map((t) => t.path)).toEqual([
      "/tmp/w/plan.md",
      "/tmp/w/notes.md",
      "/tmp/w/gone.md",
      "/tmp/w/report.md",
    ]);
  });
  it("splits found files: paragraph ones under, list ones down; missing, placed and code ones neither", () => {
    const { down, under } = split();
    expect(under.map((u) => u.path)).toEqual(["/tmp/w/plan.md", "/tmp/w/notes.md"]);
    expect(down.map((d) => d.path)).toEqual(["/tmp/w/run.log"]);
  });
  it("mounts each card under the first paragraph naming it, in order; a redraw puts them back; destroy removes them", async () => {
    const node = document.createElement("div");
    nodes.push(node);
    document.body.appendChild(node);
    node.innerHTML = renderReply(text);
    const anchored: AnchoredFile[] = split().under;
    const act = replyFileInline(node, {
      roots: [],
      anchored,
      lookup: async (paths) => paths.map((p) => disk[p] ?? null),
      label: (p) => p,
      onopen() {},
      onreveal() {},
    });
    await settle();
    const check = () => {
      // The reply's first paragraph is drawn as loose text: the cards stand before the next block.
      const a = node.querySelector(".md-file-anchor") as HTMLElement;
      expect(a.previousElementSibling?.tagName).toBe("CODE");
      expect(a.nextElementSibling?.nextElementSibling?.tagName).toBe("P");
      const b = a.nextElementSibling as HTMLElement;
      expect(a.className).toBe("md-file-anchor");
      expect(a.querySelector<HTMLElement>("[data-reply-file]")!.dataset.replyFile).toBe("/tmp/w/plan.md");
      expect(b.querySelector<HTMLElement>("[data-reply-file]")!.dataset.replyFile).toBe("/tmp/w/notes.md");
      // Once each, and the list's file is not here (it stays under the reply).
      expect(node.querySelectorAll(".md-file-anchor").length).toBe(2);
      // The marker's file is its own placed card, not a second one.
      expect(node.querySelectorAll('[data-reply-file="/tmp/w/report.md"]').length).toBe(1);
      expect(node.querySelector(".md-file-anchor [data-reply-file='/tmp/w/report.md']")).toBeNull();
    };
    check();
    node.innerHTML = renderReply(text);
    await settle();
    check();
    act.destroy();
    expect(node.querySelectorAll(".md-file-anchor").length).toBe(0);
  });
  it("a file whose paragraph is not found goes at the reply's end, never lost", async () => {
    const node = document.createElement("div");
    nodes.push(node);
    node.innerHTML = renderReply("Nothing names it here.");
    replyFileInline(node, {
      roots: [],
      anchored: [{ path: "/tmp/w/plan.md", written: "/tmp/w/plan.md", label: "plan.md", size: 10 }],
      lookup: async () => [],
      label: (p) => p,
      onopen() {},
      onreveal() {},
    });
    await settle();
    expect(node.lastElementChild?.className).toBe("md-file-anchor");
  });
});
