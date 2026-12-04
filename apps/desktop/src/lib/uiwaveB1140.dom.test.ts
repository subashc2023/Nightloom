// @vitest-environment happy-dom
/*
 * Item 1140 (his words: "this doesnt feel jarvis enough. thats a small thing tho do it whenever"): Home's count in
 * the sidebar is a Jarvis read-out — dot, lit number, spaced word, lock-on brackets — with the same words and
 * aria-label as the pill it replaces; Classic keeps the pill. Mounts the real row (behaviour, not source: item 980).
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: async () => {
    throw new Error("no backend");
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { home } = await import("./home.svelte");
const { HOME_SOURCE } = await import("./home");
const HomeRow = (await import("./HomeRow.svelte")).default;

let cleanup: (() => void)[] = [];
afterEach(() => {
  for (const c of cleanup) c();
  cleanup = [];
});
function row(n: number, classic: boolean): HTMLElement {
  app.projects = [{ id: "home", name: "Home", path: "/tmp/home", source: HOME_SOURCE }] as unknown as typeof app.projects;
  home.cards = Array.from({ length: n }, (_, i) => ({ id: `c${i}` })) as unknown as typeof home.cards;
  const target = document.createElement("div");
  document.body.appendChild(target);
  const c = mount(HomeRow, { target, props: { classic } });
  flushSync();
  cleanup.push(() => (unmount(c), target.remove()));
  return target;
}

describe("item 1140: Home's needs-you count", () => {
  it("Jarvis: the read-out says 'N need you' (aria-label too), its marks are aria-hidden and empty", () => {
    const t = row(16, false);
    const need = t.querySelector(".home-row .need")!;
    expect(need.classList.contains("j-read")).toBe(true);
    expect(need.getAttribute("aria-label")).toBe("16 need you");
    expect(need.textContent).toBe("16 need you");
    expect(need.querySelector(".jr-n")!.textContent).toBe("16");
    const marks = Array.from(need.querySelectorAll("i"));
    expect(marks.map((m) => m.className)).toEqual(["jr-dot", "jr-bk l", "jr-bk r"]);
    for (const m of marks) expect([m.getAttribute("aria-hidden"), m.textContent]).toEqual(["true", ""]);
    expect(t.querySelector(".home-row")!.textContent!.replace(/\s+/g, " ").trim()).toBe("Home 16 need you");
  });

  it("one waiting reads 'needs you'; none shows no count", () => {
    expect(row(1, false).querySelector(".need")!.textContent).toBe("1 needs you");
    cleanup.forEach((c) => c());
    cleanup = [];
    expect(row(0, false).querySelector(".need")).toBeNull();
  });

  it("Classic keeps its pill: one span, the words as its text, no read-out marks", () => {
    const need = row(16, true).querySelector(".need")!;
    expect(need.classList.contains("j-read")).toBe(false);
    expect(need.textContent).toBe("16 need you");
    expect(need.children.length).toBe(0);
  });
});
