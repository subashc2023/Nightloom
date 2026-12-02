// @vitest-environment happy-dom
/*
 * Item 1087: the rewind confirm, drawn and driven in the DOM. The default answer is "Rewind messages and
 * files"; as on the question cards since item 1081, a click or a number key only picks — Enter or the
 * Rewind button goes. A file changed after the turn starts unticked.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import type { RewindChoice, RewindConfirm } from "./state/rewind.svelte";
import type { RestoreFile } from "./rewindRestore";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null) }));
// asides first, as the app's own entry loads it (its effects read `app`).
await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { default: RewindDialog } = await import("./RewindDialog.svelte");

const files: RestoreFile[] = [
  { path: "notes.md", how: "modified", since: false, named: true },
  { path: "his.md", how: "modified", since: true, named: false },
  { path: "threads/thread.md", how: "modified", since: false, named: false, part: 1, show: ".agents/threads/thread.md" },
];

let roots: ReturnType<typeof mount>[] = [];
afterEach(() => {
  for (const r of roots) unmount(r);
  roots = [];
  document.body.innerHTML = "";
  app.rewindConfirm = null;
});

function open(): { el: HTMLElement; answer: () => RewindChoice | null | undefined } {
  let got: RewindChoice | null | undefined;
  const confirm: RewindConfirm = {
    session: "chat-1",
    restore: { session: "chat-1", chat: "chat-1", root: "/proj", start: "S", end: "E", now: "N", parts: [], files, done: null, undo: null, busy: false },
    unrestorable: ["/tmp/out.txt"],
    commits: ["1 commit (aaaaaaa → bbbbbbb)"],
    resolve: (c) => (got = c),
  };
  app.activeSessionId = "chat-1";
  app.rewindConfirm = confirm;
  const el = document.createElement("div");
  document.body.appendChild(el);
  roots.push(mount(RewindDialog, { target: el }));
  flushSync();
  return { el, answer: () => got };
}
const key = (k: string) => {
  window.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
  flushSync();
};
const rows = (el: HTMLElement) => [...el.querySelectorAll<HTMLButtonElement>(".rw-row")];
const boxes = (el: HTMLElement) => [...el.querySelectorAll<HTMLInputElement>(".rw-file input")];

describe("item 1087: the rewind confirm", () => {
  it("opens with files picked, the changed-since file unticked, and says what is not undone", () => {
    const { el } = open();
    expect(rows(el).map((r) => [r.querySelector(".rw-title")!.textContent, r.getAttribute("aria-checked")])).toEqual([
      ["Rewind messages and files", "true"],
      ["Messages only", "false"],
    ]);
    expect(boxes(el).map((b) => b.checked)).toEqual([true, false, true]);
    expect(el.querySelector(".rw-file.since .rw-how")!.textContent).toContain("tick to overwrite (a copy is kept)");
    expect(el.textContent).toContain(".agents/threads/thread.md");
    expect(el.textContent).toContain("1 commit (aaaaaaa → bbbbbbb)");
    expect(el.textContent).toContain("/tmp/out.txt");
    expect(el.querySelector(".rw-go")!.textContent).toContain("Rewind + restore 2 files");
  });
  it("Enter takes the default: messages and files, the ticked ones", () => {
    const { answer } = open();
    key("Enter");
    const got = answer();
    expect(got && got.files).toBe(true);
    if (got && got.files) expect(got.restore.files.filter(got.ticked).map((f) => f.path)).toEqual(["notes.md", "threads/thread.md"]);
    expect(app.rewindConfirm).toBeNull();
  });
  it("a click or a number key only picks; the button then goes with the pick", () => {
    const { el, answer } = open();
    rows(el)[1].click();
    flushSync();
    expect(answer()).toBeUndefined();
    expect(rows(el)[1].getAttribute("aria-checked")).toBe("true");
    key("1");
    expect(answer()).toBeUndefined();
    expect(rows(el)[0].getAttribute("aria-checked")).toBe("true");
    key("2");
    expect(el.querySelector(".rw-go")!.textContent).toContain("Rewind messages only");
    el.querySelector<HTMLButtonElement>(".rw-go")!.click();
    expect(answer()).toEqual({ files: false, asked: true });
  });
  it("ticking the changed-since file sends it as ticked; Esc cancels and rewinds nothing", () => {
    const first = open();
    const his = boxes(first.el)[1];
    his.checked = true;
    his.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
    expect(first.el.querySelector(".rw-row .rw-sub")!.textContent).toContain("1 later change overwritten, copies kept");
    key("Enter");
    const got = first.answer();
    if (got && got.files) expect(got.restore.files.filter(got.ticked).map((f) => f.path)).toContain("his.md");
    else throw new Error("expected files");
    for (const r of roots) unmount(r);
    roots = [];
    const second = open();
    key("Escape");
    expect(second.answer()).toBeNull();
  });
});

describe("item 1103: no snapshot holds the files", () => {
  it("draws the card with Messages only as its one answer, naming what cannot be put back", () => {
    let got: RewindChoice | null | undefined;
    app.activeSessionId = "chat-1";
    app.rewindConfirm = {
      session: "chat-1",
      restore: { session: "chat-1", chat: "chat-1", root: "/proj", start: "", end: "", now: "", parts: [], files: [], done: null, undo: null, busy: false },
      unrestorable: ["/proj/.vws/notes.txt"],
      commits: [],
      resolve: (c) => (got = c),
    };
    const el = document.createElement("div");
    document.body.appendChild(el);
    roots.push(mount(RewindDialog, { target: el }));
    flushSync();
    expect(rows(el).map((r) => r.querySelector(".rw-title")!.textContent)).toEqual(["Messages only"]);
    expect(el.textContent).toContain("/proj/.vws/notes.txt");
    expect(el.querySelector(".rw-go")!.textContent).toContain("Rewind messages only");
    key("Enter");
    expect(got).toEqual({ files: false, asked: true });
  });
});
