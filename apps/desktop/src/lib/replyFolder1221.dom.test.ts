// @vitest-environment happy-dom
/*
 * Item 1221 (his shot, 2026-12-07 7:29 PM: a chip "lab 7 completed — not found" for
 * `…/ICS-46/.agents/files/labs/lab7/completed`, a folder that exists): `named_files` answered null for every
 * folder, so a placed folder said "not found on this Mac". It now answers `{ dir: true }`; the placed folder is its
 * card (badge "folder", no size, Open shows it in the Finder), and the cards under a reply still leave a folder out
 * (backlog 078's rule).
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync } from "svelte";
import { renderReply } from "./markdown";
import { replyFileInline, splitNamed, type FoundFile } from "./replyFileInline";

const FOLDER = "/Users/demo/Nightloom/projects/ICS-46/.agents/files/labs/lab7/completed";
const text = `The finished files are in the notes: ![lab 7 completed](${FOLDER})`;

let nodes: HTMLElement[] = [];
afterEach(() => {
  for (const n of nodes) n.remove();
  nodes = [];
});
const settle = async () => {
  for (let i = 0; i < 4; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};

describe("item 1221: a placed folder that exists", () => {
  it("is its card — folder badge, Open and Reveal, no 'not found'", async () => {
    const node = document.createElement("div");
    nodes.push(node);
    document.body.appendChild(node);
    node.innerHTML = renderReply(text);
    const opened: string[] = [];
    const revealed: string[] = [];
    const disk: Record<string, FoundFile> = { [FOLDER]: { path: FOLDER, size: 0, dir: true } };
    const act = replyFileInline(node, {
      roots: ["/Users/demo/work"],
      lookup: async (paths) => paths.map((p) => disk[p] ?? null),
      label: (p) => p,
      onopen: (p) => opened.push(p),
      onreveal: (p) => revealed.push(p),
    });
    await settle();
    expect(node.querySelector(".md-file-missing")).toBeNull();
    const card = node.querySelector(`[data-reply-file="${FOLDER}"]`);
    expect(card).not.toBeNull();
    expect(card?.querySelector(".rf-ext")?.textContent).toBe("folder");
    expect(card?.querySelector(".rf-size")).toBeNull();
    const [open, reveal] = Array.from(card?.querySelectorAll("button") ?? []);
    open?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    reveal?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    expect(opened).toEqual([FOLDER]);
    expect(revealed).toEqual([FOLDER]);
    act.destroy();
  });

  it("written with a trailing slash, it is still the folder's card", async () => {
    const node = document.createElement("div");
    nodes.push(node);
    document.body.appendChild(node);
    node.innerHTML = renderReply(`The finished files: ![lab 7 completed](${FOLDER}/)`);
    const asked: string[] = [];
    const act = replyFileInline(node, {
      roots: ["/Users/demo/work"],
      lookup: async (paths) => {
        asked.push(...paths);
        return paths.map((p) => (p === FOLDER ? { path: FOLDER, size: 0, dir: true } : null));
      },
      label: (p) => p,
      onopen: () => {},
      onreveal: () => {},
    });
    await settle();
    expect(asked).toEqual([FOLDER]);
    expect(node.querySelector(".md-file-missing")).toBeNull();
    expect(node.querySelector(`[data-reply-file="${FOLDER}"] .rf-ext`)?.textContent).toBe("folder");
    act.destroy();
  });

  it("a folder a sentence names stays out of the cards under the reply (078)", () => {
    const found: (FoundFile | null)[] = [
      { path: FOLDER, size: 0, dir: true },
      { path: "/tmp/plan.md", size: 12 },
    ];
    const { down, under } = splitNamed(
      found,
      [{ path: FOLDER }, { path: "/tmp/plan.md" }],
      [],
      () => false,
      (p) => p,
    );
    expect(under).toEqual([]);
    expect(down.map((c) => c.path)).toEqual(["/tmp/plan.md"]);
  });
});
