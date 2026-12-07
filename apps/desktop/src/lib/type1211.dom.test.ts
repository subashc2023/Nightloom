// @vitest-environment happy-dom
/*
 * Item 1211 (his words, 2026-12-06: "the thing where like if i type it automatically starts typing in the textbox
 * isnt working both on mian. chats n asides"). Cause: the type-to-compose rule's blockers named the find-in-page bar
 * by its class, `.find-bar` — and the Notes sidebar's search row (NotesPanel, item 415) carries the same class. It
 * is drawn whenever the sidebar is on Notes (opening any note puts it there), and while it was, every key typed in a
 * chat or an aside stayed where it was. The REAL NotesPanel is mounted beside a chat pane and an aside card; a key
 * typed with the focus on each one's transcript lands in that one's box. The find-in-page bar still blocks.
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
vi.mock("./hudMenu", async (orig) => {
  const real = (await orig()) as Record<string, unknown>;
  return { ...real, hudIn: () => ({ duration: 0 }), hudOut: () => ({ duration: 0 }) };
});

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const NotesPanel = (await import("./NotesPanel.svelte")).default;
const { typeToComposeKeydown, noteCardPress } = await import("./typeToCompose");

const swallow = (e: PromiseRejectionEvent) => e.preventDefault?.();
let mounted: Record<string, unknown>[] = [];
beforeEach(() => {
  document.body.innerHTML = "";
  app.project = { id: "p", name: "P", root: "/w", exists: true } as never;
  app.notes = [{ name: "plan.md", modified: 0, size: 10 }] as never;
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

/** The app's shape as the rule reads it: the sidebar (the real Notes panel), the chat's pane with its transcript
 *  and box, and an aside card over it with its own transcript and box. */
async function layout() {
  const side = document.createElement("aside");
  document.body.append(side);
  mounted.push(mount(NotesPanel, { target: side }));
  const pane = document.createElement("section");
  pane.className = "pane focused";
  pane.innerHTML = `
    <div class="transcript main-t" tabindex="-1"><p>MAINTEXT</p></div>
    <div class="aside-card"><div class="transcript aside-t" tabindex="-1"><p>ASIDETEXT</p></div>
      <div class="composer"><div class="ta-wrap"><textarea class="aside-box"></textarea></div></div></div>
    <div class="composer"><div class="ta-wrap"><textarea class="main-box"></textarea></div></div>`;
  document.body.append(pane);
  await settle();
  const q = <T extends HTMLElement>(s: string) => document.querySelector<T>(s)!;
  return { mainT: q(".main-t"), asideT: q(".aside-t"), mainBox: q<HTMLTextAreaElement>(".main-box"), asideBox: q<HTMLTextAreaElement>(".aside-box") };
}

function press(el: HTMLElement): void {
  const e = new Event("pointerdown", { bubbles: true });
  Object.defineProperty(e, "target", { value: el });
  noteCardPress(e);
  el.focus();
}

function typeKey(key: string): void {
  typeToComposeKeydown(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
}

describe("item 1211: typing anywhere goes to the box with the Notes sidebar open", () => {
  it("the Notes panel's search row is drawn (the state that broke it)", async () => {
    await layout();
    expect(document.querySelector("aside .find-bar input")).not.toBeNull();
  });

  it("main chat: a key with the focus on the transcript moves the focus to the chat's box", async () => {
    const l = await layout();
    press(l.mainT);
    expect(document.activeElement).toBe(l.mainT);
    typeKey("h");
    expect(document.activeElement).toBe(l.mainBox);
  });

  it("aside: a key with the focus on the aside's transcript moves the focus to the aside's box", async () => {
    const l = await layout();
    press(l.asideT);
    expect(document.activeElement).toBe(l.asideT);
    typeKey("h");
    expect(document.activeElement).toBe(l.asideBox);
  });

  it("the find-in-page bar open still keeps the keys where they are", async () => {
    const l = await layout();
    const bar = document.createElement("div");
    bar.className = "find-bar";
    bar.setAttribute("data-find-in-page", "");
    document.body.append(bar);
    press(l.mainT);
    typeKey("h");
    expect(document.activeElement).toBe(l.mainT);
  });
});
