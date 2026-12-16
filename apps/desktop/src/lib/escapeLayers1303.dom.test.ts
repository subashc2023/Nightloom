// @vitest-environment happy-dom
/*
 * Item 1303's follow-up, full review 2026-12-16 (mac-ui #4): Escape closes the topmost thing by open order — not by
 * which listener was added first — and an input method's Escape closes nothing. The REAL FindBar and ConfirmDialog.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const FindBar = (await import("./FindBar.svelte")).default;
const ConfirmDialog = (await import("./ConfirmDialog.svelte")).default;
const { resetLayers } = await import("./escapeLayers");

let mounted: Record<string, unknown>[] = [];
type Bar = { show: () => Promise<void>; isOpen: () => boolean };

async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
  }
}
function escape(init: KeyboardEventInit = {}): void {
  // Pressed with nothing focused: the window's listeners decide.
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true, ...init }));
  flushSync();
}
async function bar(): Promise<Bar> {
  const host = document.createElement("div");
  document.body.append(host);
  const b = mount(FindBar, { target: host, props: {} }) as unknown as Bar;
  mounted.push(b as never);
  await b.show();
  await settle();
  return b;
}
function dialog(onclose: () => void): void {
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(ConfirmDialog, { target: host, props: { title: "Delete?", confirmLabel: "Delete", onconfirm: () => {}, onclose } }));
  flushSync();
}

beforeEach(() => {
  resetLayers();
  document.body.innerHTML = "";
  app.showContext = false;
});
afterEach(() => {
  for (const c of mounted.reverse()) unmount(c);
  mounted = [];
});

describe("1303 follow-up: Escape by open order", () => {
  it("a dialog opened after the find bar takes Escape; the bar stays open", async () => {
    const b = await bar();
    expect(b.isOpen()).toBe(true);
    const onclose = vi.fn();
    dialog(onclose);
    escape();
    expect(onclose).toHaveBeenCalledOnce();
    expect(b.isOpen()).toBe(true);
  });

  it("a find bar opened over a dialog takes Escape; the dialog stays", async () => {
    const onclose = vi.fn();
    dialog(onclose);
    const b = await bar();
    escape();
    expect(b.isOpen()).toBe(false);
    expect(onclose).not.toHaveBeenCalled();
  });

  it("an input method's Escape closes neither", async () => {
    const onclose = vi.fn();
    dialog(onclose);
    const b = await bar();
    escape({ isComposing: true });
    expect(b.isOpen()).toBe(true);
    expect(onclose).not.toHaveBeenCalled();
  });
});
