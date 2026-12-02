// @vitest-environment happy-dom
/*
 * Item 1085 (his words, 2026-12-01: right-click an item, "click open or open any tab … those buttons [don't]
 * actually do anything"): every right-click Open must open. The REAL components mounted in a DOM:
 * - the Notes panel's row menu — Open and Open in a new tab read `{@const m = menu}` after `menu = null`, so the
 *   derived was null and the click threw before `showNote` ran;
 * - the chat row menu's asides (AsideMenuItems) — `session` is a prop getter over `T.rowMenu.s.id`, gone after
 *   `onpick()` closes the menu;
 * - the phone's Home detail sheet: `src/remote/home1085.dom.test.ts`.
 * The sidebar's chat and thread menus, the asides list's menu and the tab strip's menu already take their row
 * before closing (`rowOpen`, `threadPick`, `pick`, `menuAct`); `menuOpen1085.test.ts` pins their logic modules.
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
// happy-dom cancels Web Animations on unmount; the menus' open and close are not what is tested here.
vi.mock("./hudMenu", async (orig) => {
  const real = (await orig()) as Record<string, unknown>;
  return { ...real, hudIn: () => ({ duration: 0 }), hudOut: () => ({ duration: 0 }) };
});
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

const shown: { scope: string; name: string; next: unknown }[] = [];
vi.mock("./state.svelte", async (orig) => {
  const real = (await orig()) as Record<string, unknown> & { app: { openNext: unknown } };
  return {
    ...real,
    showNote: (scope: string, name: string) => {
      shown.push({ scope, name, next: real.app.openNext });
      real.app.openNext = null as never;
    },
    openSession: vi.fn(async () => {}),
  };
});
const tabbed: { session: string; id: number }[] = [];
vi.mock("./asideSidebar.svelte", async (orig) => ({
  ...((await orig()) as object),
  asidesListedOf: () => [{ id: 7, quote: null, draft: false, anchor: null, name: "Colour pick", turns: [] }],
  openAsideTab: async (session: string, id: number) => {
    tabbed.push({ session, id });
  },
}));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const NotesPanel = (await import("./NotesPanel.svelte")).default;
const AsideMenuItems = (await import("./AsideMenuItems.svelte")).default;

const swallow = (e: PromiseRejectionEvent) => e.preventDefault?.();
let mounted: Record<string, unknown>[] = [];
const errors: unknown[] = [];
const onError = (e: ErrorEvent) => {
  errors.push(e.error ?? e.message);
  e.preventDefault();
};
beforeEach(() => {
  shown.length = 0;
  tabbed.length = 0;
  errors.length = 0;
  document.body.innerHTML = "";
  app.project = { id: "stats", name: "STATS 67", root: "/w", exists: true } as never;
  app.notes = [{ name: "plan.md", modified: 0, size: 10 }] as never;
  window.addEventListener("unhandledrejection", swallow as never);
  window.addEventListener("error", onError);
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  window.removeEventListener("unhandledrejection", swallow as never);
  window.removeEventListener("error", onError);
});
async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
}
function item(label: string): HTMLButtonElement {
  const b = [...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find((x) =>
    (x.textContent ?? "").trim().startsWith(label),
  );
  if (!b) throw new Error(`no menu item "${label}"`);
  return b;
}
/** A click the way the webview delivers it: an error in the handler must not escape silently. */
function click(b: HTMLElement) {
  try {
    b.click();
  } catch (e) {
    errors.push(e);
  }
}

describe("right-click Open opens (item 1085)", () => {
  async function rightClickNote() {
    mounted.push(mount(NotesPanel, { target: document.body }));
    await settle();
    const row = document.querySelector<HTMLElement>('[data-note="project:plan.md"] button.row');
    expect(row, "the note's row").toBeTruthy();
    row!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 40, clientY: 60 }));
    await settle();
  }
  it("Notes panel: Open shows the note in the active tab", async () => {
    await rightClickNote();
    click(item("Open"));
    await settle();
    expect(errors).toEqual([]);
    expect(shown).toHaveLength(1);
    expect(shown[0]).toMatchObject({ scope: "project", name: "plan.md" });
    expect(shown[0].next).not.toBe("new");
    expect(document.querySelector(".note-menu")).toBeNull();
  });
  it("Notes panel: Open in a new tab shows it in a new tab", async () => {
    await rightClickNote();
    click(item("Open in a new tab"));
    await settle();
    expect(errors).toEqual([]);
    expect(shown).toEqual([{ scope: "project", name: "plan.md", next: "new" }]);
  });
  it("chat row menu: an open aside opens in a tab after the menu closes", async () => {
    let menu: { s: { id: string } } | null = { s: { id: "chat-A" } };
    mounted.push(
      mount(AsideMenuItems, {
        target: document.body,
        props: {
          get session() {
            return menu!.s.id;
          },
          onpick: () => {
            menu = null;
          },
        },
      }),
    );
    await settle();
    click(item("Colour pick"));
    await settle();
    expect(errors).toEqual([]);
    expect(tabbed).toEqual([{ session: "chat-A", id: 7 }]);
  });
});
