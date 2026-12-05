// @vitest-environment happy-dom
/*
 * Item 1175 (desktop Home interaction pass): a Home row that opens on a click opens from the keyboard too. The real
 * Handled menu is mounted on seeded feed rows: its button opens it, a row joins the Tab order as a button, Enter and
 * Space open and fold its detail, a key typed in a control inside the row is left alone, Escape closes the menu and
 * gives the focus back to its button, and what was open is kept for when he comes back.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import "../asides.svelte";
import { home } from "../home.svelte";
import { press } from "./press";
import { stage } from "./stageState.svelte";
import HandledMenu from "./HandledMenu.svelte";

// happy-dom rejects a cancelled animation's `finished` (the menu's hudIn, cut short by unmount); nobody reads it.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const roots: ReturnType<typeof mount>[] = [];
afterEach(() => {
  while (roots.length) unmount(roots.pop()!);
  document.body.innerHTML = "";
  home.rows = [];
  delete stage.ui.handled;
});

const key = (el: Element, k: string) => el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));

describe("press (item 1175)", () => {
  it("makes a row a focusable button that Enter and Space click, and leaves keys typed inside it alone", () => {
    const row = document.createElement("div");
    const input = document.createElement("input");
    row.appendChild(input);
    document.body.appendChild(row);
    let clicks = 0;
    row.addEventListener("click", () => clicks++);
    const act = press(row);
    expect(row.tabIndex).toBe(0);
    expect(row.getAttribute("role")).toBe("button");
    key(row, "Enter");
    key(row, " ");
    expect(clicks).toBe(2);
    key(input, "Enter");
    key(input, " ");
    key(row, "a");
    expect(clicks).toBe(2);
    act.destroy();
    key(row, "Enter");
    expect(clicks).toBe(2);
  });
  it("keeps a role or tab index the row already set", () => {
    const row = document.createElement("div");
    row.setAttribute("role", "listitem");
    row.tabIndex = -1;
    press(row);
    expect(row.getAttribute("role")).toBe("listitem");
    expect(row.tabIndex).toBe(-1);
  });
});

describe("the Handled menu from the keyboard (item 1175)", () => {
  function open() {
    home.rows = [
      { at: "2026-12-04T16:00:00Z", kind: "scan", label: "Morning scan", chat: null, project: null, line: "7 waiting" },
      { at: "2026-12-04T17:00:00Z", kind: "done", label: "Exam 4", chat: null, project: null, line: "Finished" },
    ] as typeof home.rows;
    const host = document.createElement("div");
    host.setAttribute("data-home-stage", "");
    document.body.appendChild(host);
    roots.push(mount(HandledMenu, { target: host }));
    flushSync();
    const btn = host.querySelector<HTMLButtonElement>(".hm-btn")!;
    if (btn.getAttribute("aria-expanded") !== "true") btn.click(); // kept open from before, it is not closed
    flushSync();
    return { host, btn };
  }
  it("opens a row's detail with Enter, folds it with Space, and Escape closes the menu to its button", () => {
    const { host, btn } = open();
    const rows = host.querySelectorAll<HTMLElement>(".hm-row");
    expect(rows).toHaveLength(2);
    expect(rows[0].tabIndex).toBe(0);
    expect(rows[0].getAttribute("role")).toBe("button");
    key(rows[0], "Enter");
    flushSync();
    expect(host.querySelector(".h9-detail")).not.toBeNull();
    key(host.querySelector(".hm-row")!, " ");
    flushSync();
    expect(host.querySelector(".h9-detail")).toBeNull();
    key(document.body, "Escape");
    flushSync();
    expect(btn.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(btn);
  });
  it("keeps the open row for when he comes back", () => {
    const { host } = open();
    key(host.querySelector(".hm-row")!, "Enter");
    flushSync();
    const kept = (stage.ui.handled as { row: string | null }).row;
    expect(kept).toBeTruthy();
    while (roots.length) unmount(roots.pop()!);
    document.body.innerHTML = "";
    const again = open();
    // Home was left with the menu open and came back: the menu and the row he had open are still open.
    expect(again.host.querySelector(".h9-detail")).not.toBeNull();
  });
});
