// @vitest-environment happy-dom
/*
 * Item 1352 issue 7 (audit pass 1, 42-notes.png): from Home with no project open, ☰ → Notes opened on the "No project"
 * tab with the server's words in error red ("no project is open, so there is no shared notes folder"). It opens on
 * the Vault now, and the project tab says it in a plain grey line.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import NotesSheet from "./NotesSheet.svelte";
import type { Client } from "./client";

let root: ReturnType<typeof mount> | null = null;
let asked: string[] = [];
beforeEach(() => {
  asked = [];
  localStorage.clear();
  (window as unknown as { happyDOM?: { setViewport(v: { width: number; height: number }): void } }).happyDOM?.setViewport({ width: 390, height: 844 });
});
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
});
const settle = async () => {
  for (let i = 0; i < 10; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};

const client = {
  notes: async (scope: string) => {
    asked.push(scope);
    if (scope === "project") throw new Error("no project is open, so there is no shared notes folder");
    return [{ name: "jam.md", modified: "2026-12-17T10:00:00Z", summary: "" }];
  },
} as unknown as Client;

describe("1352 (7): Notes with no project open", () => {
  it("opens on the Vault, with no red line", async () => {
    root = mount(NotesSheet, { target: document.body, props: { client, available: true, onnote: () => {}, project: "unfiled", projectLabel: "No project" } });
    await settle();
    expect(asked).toEqual(["knowledge"]);
    expect(document.querySelector('[role="tab"][aria-selected="true"]')?.textContent).toBe("Vault");
    expect(document.querySelector(".ns-problem")).toBeNull();
  });

  it("the No project tab says so in a grey line, not the server's error", async () => {
    root = mount(NotesSheet, { target: document.body, props: { client, available: true, onnote: () => {}, project: "unfiled", projectLabel: "No project" } });
    await settle();
    document.querySelector<HTMLButtonElement>('[role="tab"]')!.click();
    await settle();
    expect(document.querySelector(".ns-problem")).toBeNull();
    expect(document.querySelector("[data-no-folder]")).not.toBeNull();
  });
});
