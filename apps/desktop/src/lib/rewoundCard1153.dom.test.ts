// @vitest-environment happy-dom
/*
 * Item 1153: the card after a rewind, drawn in the DOM — his files only, short names with the full path on
 * hover, nothing ticked, and no Move button until something is ticked ("Set aside 0 files" was the bug).
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";

const invoke = vi.fn(async (cmd: string, args: Record<string, unknown>) => {
  if (cmd === "set_aside_files") return { folder: "/cfg/rewound/x", moved: (args.paths as string[]).map((p) => ({ from: p, to: `/cfg/rewound/x${p}` })), skipped: [] };
  return null;
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: (cmd: string, args: Record<string, unknown>) => invoke(cmd, args) }));
await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { default: Card } = await import("./RewoundFilesCard.svelte");

let roots: ReturnType<typeof mount>[] = [];
afterEach(() => {
  for (const r of roots) unmount(r);
  roots = [];
  document.body.innerHTML = "";
  app.rewoundWrites = null;
});

function open(paths: string[]): HTMLElement {
  app.activeSessionId = "chat-1";
  app.rewoundWrites = { session: "chat-1", workspace: "/proj", files: paths.map((path) => ({ path, how: "edited", tool: "Write" })), done: null };
  const el = document.createElement("div");
  document.body.appendChild(el);
  roots.push(mount(Card, { target: el }));
  flushSync();
  return el;
}

describe("item 1153: the rewound-files card", () => {
  it("one sentence, short names, nothing ticked, only Keep to press", () => {
    const el = open(["/proj/docs/plan.md", "/proj/src/deep/folder/main.ts"]);
    expect(el.querySelector("[data-rewound-sentence]")!.textContent).toBe(
      "The undone turn changed 2 files Nightloom can't put back. Keep them as they are, or move them to the trash (kept 30 days)?",
    );
    expect([...el.querySelectorAll(".rf-name")].map((n) => n.textContent)).toEqual(["plan.md", "main.ts"]);
    expect([...el.querySelectorAll(".rf-folder")].map((n) => n.textContent)).toEqual(["docs", "folder"]);
    expect(el.textContent).not.toMatch(/snapshot|a guess|shell|\/proj\//);
    expect([...el.querySelectorAll<HTMLInputElement>("input")].every((i) => !i.checked)).toBe(true);
    expect(el.querySelector("[data-rewound-trash]")).toBeNull();
    expect(el.querySelector("[data-rewound-keep]")!.textContent).toBe("Keep them");
  });
  it("ticking one shows Move 1 file to trash; pressing it moves that file only", async () => {
    const el = open(["/proj/a.md", "/proj/b.md"]);
    const box = el.querySelectorAll<HTMLInputElement>("input")[1];
    box.checked = true;
    box.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
    const btn = el.querySelector<HTMLButtonElement>("[data-rewound-trash]")!;
    expect(btn.textContent).toBe("Move 1 file to trash");
    btn.click();
    for (let i = 0; i < 10; i++) await Promise.resolve();
    flushSync();
    expect(invoke).toHaveBeenCalledWith("set_aside_files", { chat: "chat-1", workspace: "/proj", paths: ["/proj/b.md"] });
    expect(el.textContent).toContain("Moved 1 file to the trash (kept 30 days)");
  });
  it("Keep closes it and touches nothing", () => {
    const el = open(["/proj/a.md"]);
    invoke.mockClear();
    el.querySelector<HTMLButtonElement>("[data-rewound-keep]")!.click();
    flushSync();
    expect(app.rewoundWrites).toBeNull();
    expect(invoke).not.toHaveBeenCalledWith("set_aside_files", expect.anything());
  });
});
