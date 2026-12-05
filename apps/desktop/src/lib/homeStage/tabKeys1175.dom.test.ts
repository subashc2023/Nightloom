// @vitest-environment happy-dom
/*
 * Item 1175 (desktop Home interaction pass): the stage's tab row from the keyboard. ← and → move along the tabs and
 * show each (a tab list's keys); Delete closes the task tab in focus — the × beside its name, which the Tab key never
 * reaches — and never the Watch or Chat tab.
 */
import { afterEach, describe, expect, it, vi } from "vitest";

const closed: string[] = [];
vi.mock("./tasks.svelte", async (orig) => {
  const real = (await orig()) as Record<string, unknown>;
  return { ...real, refreshTasks: async () => {}, closeTask: async (id: string) => void closed.push(id) };
});
vi.mock("../hudMenu", async (orig) => {
  const real = (await orig()) as Record<string, unknown>;
  return { ...real, hudIn: () => () => ({ duration: 0 }), hudOut: () => ({ duration: 0 }) };
});
import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import "../asides.svelte";
import { app } from "../state.svelte";
import Stage from "./Stage.svelte";
import { stage } from "./stageState.svelte";
import { tasks } from "./tasks.svelte";
import type { HomeTask } from "./host";

let root: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
  tasks.rows = [];
  closed.length = 0;
});

const task = (id: string, name: string): HomeTask => ({ id, view: "todo", name, doing: "Working your to-do list", step: 1, of: 3, state: "live", needs: 0, why: "", data: { items: [] }, started_at: "2026-12-05T08:00:00Z", updated_at: "2026-12-05T08:01:00Z" });

function draw() {
  app.view = "chat";
  app.activeSessionId = "home-chat";
  app.events = [] as never;
  tasks.rows = [task("t1", "Groceries"), task("t2", "Errands")];
  tasks.loaded = true;
  stage.focus = "watch";
  const children = createRawSnippet(() => ({ render: () => "<div></div>" }));
  root = mount(Stage, { target: document.body, props: { blank: false, children } });
  flushSync();
}
const tabs = () => [...document.body.querySelectorAll<HTMLButtonElement>(".h9-tab:not(.h9-folded)")];
const key = (el: Element, k: string) => {
  el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
  flushSync();
};
const on = () => tabs().find((b) => b.getAttribute("aria-selected") === "true")?.textContent?.trim() ?? "";

describe("item 1175: the tab row from the keyboard", () => {
  it("→ and ← move along the tabs and show each, wrapping at the ends", () => {
    draw();
    const names = tabs().map((b) => b.textContent?.trim());
    expect(names.length).toBeGreaterThanOrEqual(3);
    const start = on();
    key(tabs().find((b) => b.getAttribute("aria-selected") === "true")!, "ArrowRight");
    expect(on()).not.toBe(start);
    expect(document.activeElement?.getAttribute("aria-selected")).toBe("true");
    key(document.activeElement!, "ArrowLeft");
    expect(on()).toBe(start);
    key(document.activeElement!, "ArrowLeft");
    expect(on()).toBe(tabs()[tabs().length - 1].textContent?.trim());
  });
  it("Delete closes the task tab in focus, and does nothing on Watch", () => {
    draw();
    const watch = tabs().find((b) => b.getAttribute("aria-selected") === "true")!;
    key(watch, "Delete");
    expect(closed).toEqual([]);
    const groceries = tabs().find((b) => b.textContent?.includes("Groceries"))!;
    groceries.click();
    flushSync();
    key(groceries, "Delete");
    expect(closed).toEqual(["t1"]);
  });
});
