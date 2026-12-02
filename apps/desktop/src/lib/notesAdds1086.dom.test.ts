// @vitest-environment happy-dom
/*
 * Item 1086 (his words, 2026-12-01: "a different icon for each of those … listed side by side"): the Notes panel's
 * + menu is three icon buttons — Upload files, New folder, New note — on each section's head and each folder's row.
 * The REAL NotesPanel mounted: each button does its action; the vault has no Upload (it keeps no files); Sort
 * inbox, which lived in the + menu, is the Inbox folder's right-click item.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
  Object.defineProperty(navigator, "platform", { value: "MacIntel", configurable: true });
  if (!("ResizeObserver" in globalThis)) {
    (globalThis as { ResizeObserver?: unknown }).ResizeObserver = class {
      observe() {}
      unobserve() {}
      disconnect() {}
    };
  }
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async () => {
    throw new Error("no backend");
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
// happy-dom cancels Web Animations on unmount; the menus' open and close are not what is tested here.
vi.mock("./hudMenu", async (orig) => {
  const real = (await orig()) as Record<string, unknown>;
  return { ...real, hudIn: () => ({ duration: 0 }), hudOut: () => ({ duration: 0 }) };
});
const sorted: string[] = [];
vi.mock("./inboxSort.svelte", async (orig) => ({
  ...((await orig()) as object),
  openInboxSort: async (scope: string) => {
    sorted.push(scope);
  },
}));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { INBOX } = await import("./inboxSort");
const NotesPanel = (await import("./NotesPanel.svelte")).default;

const swallow = (e: PromiseRejectionEvent) => e.preventDefault?.();
let mounted: Record<string, unknown>[] = [];
const note = (name: string) => ({ name, modified: 0, size: 10 });
beforeEach(() => {
  sorted.length = 0;
  document.body.innerHTML = "";
  app.project = { id: "stats", name: "STATS 67", root: "/w", exists: true } as never;
  app.notes = [note("lectures/week-01.md"), note(`${INBOX}/idea.md`), note("plan.md")] as never;
  app.noteFolders = { project: ["lectures", INBOX], knowledge: ["people"] };
  app.knowledge = { dir: "/kb", alias: "@kb", notes: 1, is_default: true } as never;
  app.vault = [note("people/ada.md")] as never;
  window.addEventListener("unhandledrejection", swallow as never);
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  window.removeEventListener("unhandledrejection", swallow as never);
});
async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
}
async function open() {
  mounted.push(mount(NotesPanel, { target: document.body }));
  await settle();
}
const group = (label: string) => document.querySelector<HTMLElement>(`.adds[aria-label="${label}"]`);
const labels = (g: HTMLElement | null) => [...(g?.querySelectorAll("button") ?? [])].map((b) => b.getAttribute("aria-label"));

describe("item 1086: the Notes panel's add buttons", () => {
  it("three icons on the project head, two on the vault's, three on a folder row — and no + menu", async () => {
    await open();
    expect(labels(group("Add to the project's notes"))).toEqual(["Upload files into files/", "New folder at the top", "New note at the top"]);
    expect(labels(group("Add to the knowledge notes"))).toEqual(["New folder at the top", "New note at the top"]);
    expect(labels(group("Add to lectures"))).toEqual(["Upload files into lectures/", "New folder in lectures/", "New note in lectures/"]);
    for (const b of document.querySelectorAll(".adds button")) expect(b.querySelector("svg.ns-ico"), "an icon").toBeTruthy();
    expect(document.querySelector(".plus")).toBeNull();
    expect(document.querySelector(".add-menu")).toBeNull();
  });
  it("New note and New folder open the name box where they were pressed", async () => {
    await open();
    group("Add to the project's notes")!.querySelector<HTMLElement>('[aria-label="New note at the top"]')!.click();
    await settle();
    expect(document.querySelector<HTMLInputElement>('input[placeholder="note name"]')).toBeTruthy();
    group("Add to lectures")!.querySelector<HTMLElement>('[aria-label="New folder in lectures/"]')!.click();
    await settle();
    expect(document.querySelector<HTMLInputElement>('input[placeholder="folder name"]')).toBeTruthy();
    expect(document.querySelector<HTMLInputElement>('input[placeholder="note name"]')).toBeNull();
  });
  it("Upload opens the file picker", async () => {
    await open();
    const picker = document.querySelector<HTMLInputElement>("input.picker")!;
    const clicked = vi.spyOn(picker, "click").mockImplementation(() => {});
    group("Add to lectures")!.querySelector<HTMLElement>('[aria-label="Upload files into lectures/"]')!.click();
    expect(clicked).toHaveBeenCalledTimes(1);
  });
  it("a press on a folder row's button does not also fold the folder", async () => {
    await open();
    const row = document.querySelector<HTMLElement>('[data-folder="project:lectures"]')!;
    const before = row.getAttribute("aria-expanded");
    row.querySelector<HTMLElement>('[aria-label="New note in lectures/"]')!.click();
    await settle();
    const now = document.querySelector<HTMLElement>('[data-folder="project:lectures"]')!;
    expect(now.getAttribute("aria-expanded")).toBe(before === "false" ? "true" : before);
  });
  it("Sort inbox is the Inbox folder's right-click item, and only its", async () => {
    await open();
    const menuOn = async (folder: string) => {
      const b = document.querySelector<HTMLElement>(`[data-folder="project:${folder}"] button.row`)!;
      b.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 30, clientY: 40 }));
      await settle();
      return [...document.querySelectorAll<HTMLElement>(".note-menu [role=menuitem]")];
    };
    expect((await menuOn("lectures")).some((b) => b.textContent?.includes("Sort inbox"))).toBe(false);
    document.querySelector<HTMLElement>(".scrim")?.click();
    await settle();
    const items = await menuOn(INBOX);
    const sort = items.find((b) => b.textContent?.includes("Sort inbox"));
    expect(sort).toBeTruthy();
    sort!.click();
    await settle();
    expect(sorted).toEqual(["project"]);
  });
});
