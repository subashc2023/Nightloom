// @vitest-environment happy-dom
// Item 1325 review: (1) Escape with a dialog open over Settings (the sign-in's "End the sign-in?" confirm) is the
// dialog's alone — Settings stays open and the running sign-in is not handed to a dock tab. (3) Keys typed in
// Settings' inline sign-in terminal are the terminal's: Escape, ⌘F and ⌘digit never drive Settings.
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string) => (cmd === "search_backends" || cmd.startsWith("list_") ? [] : null),
  transformCallback: () => 0,
  Channel: class {},
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("../asides.svelte");
const { app } = await import("../state.svelte");
const { term, keepLive } = await import("../terminal.svelte");
const { openLayer } = await import("../escapeLayers");
const SettingsModal = (await import("../SettingsModal.svelte")).default;

let comp: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (comp) unmount(comp);
  comp = null;
  term.loose.splice(0);
  document.body.innerHTML = "";
  localStorage.clear();
});
async function settle() {
  for (let i = 0; i < 6; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
}
async function open() {
  app.showSettings = true;
  comp = mount(SettingsModal, { target: document.body });
  await settle();
}
const key = (target: EventTarget, init: KeyboardEventInit) =>
  target.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));

describe("item 1325 review: Settings' keys", () => {
  it("Escape with a dialog over Settings leaves Settings open; with none, it closes", async () => {
    await open();
    const dialog = openLayer("confirm");
    key(window, { key: "Escape", code: "Escape" });
    expect(app.showSettings).toBe(true);
    dialog.release();
    key(window, { key: "Escape", code: "Escape" });
    expect(app.showSettings).toBe(false);
  });

  it("Escape, ⌘F and ⌘2 typed in the sign-in terminal are the terminal's", async () => {
    await open();
    const host = document.createElement("div");
    const ta = document.createElement("textarea");
    host.appendChild(ta);
    document.body.appendChild(host);
    term.loose.push({ id: 9001, shell: "zsh", title: "zsh", cwd: "/", pid: 1, exit: null });
    keepLive(9001, { host, xterm: null, fit: null, exitWritten: false, size: () => ({ cols: 80, rows: 12 }), announce: () => {}, dispose: () => {} } as never);
    ta.focus();
    const search = document.activeElement;
    key(ta, { key: "f", code: "KeyF", metaKey: true, ctrlKey: true });
    expect(document.activeElement).toBe(search);
    const pane = document.querySelector(".pane-title")?.textContent;
    key(ta, { key: "2", code: "Digit2", metaKey: true, ctrlKey: true });
    await settle();
    expect(document.querySelector(".pane-title")?.textContent).toBe(pane);
    key(ta, { key: "Escape", code: "Escape" });
    expect(app.showSettings).toBe(true);
  });
});
