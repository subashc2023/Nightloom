// @vitest-environment happy-dom
/*
 * Item 1335: the strip's "Don't share these" drops the changes listed now, once — it never flips the chat-wide
 * switch (that stays in the right-click menu); with the switch off the strip says so, with a one-click turn-on.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import { addSharedChange, hearsOthers, pendingForChat, setHearsOthers, shared } from "./asideNotes.svelte";
import PendingChanges from "./PendingChanges.svelte";
import { keptSet } from "./keptFolds.svelte";

const POC = "chat-poc";
const md = { path: "plan.md", added: 2, removed: 0, how: "edited" as const };
const xl = { path: "budget.xlsx", added: null, removed: null, how: "shell" as const };
let roots: ReturnType<typeof mount>[] = [];

beforeEach(() => {
  localStorage.clear();
  shared.notes = [];
  shared.prefs = { off: [], since: {} };
  keptSet(`${POC}|pendingchanges`, true, false);
});
afterEach(() => {
  for (const r of roots) unmount(r);
  roots = [];
  document.body.innerHTML = "";
});

function strip(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  roots.push(mount(PendingChanges as never, { target: el, props: { chat: POC, project: "p1" } } as never));
  flushSync();
  return el;
}

describe("1335: Don't share these is for this message only", () => {
  it("drops every listed change, leaves the switch on, and later changes still arrive", () => {
    addSharedChange("p1", "chat-blue", "BlueDot", false, [md, xl]);
    const el = strip();
    expect(el.textContent).not.toContain("Don't share other chats' changes");
    (el.querySelector("[data-pending-drop-all]") as HTMLButtonElement).click();
    flushSync();
    expect(pendingForChat(POC, "p1").others).toHaveLength(0);
    expect(hearsOthers(POC)).toBe(true);
    addSharedChange("p1", "chat-blue", "BlueDot", false, [md]);
    expect(pendingForChat(POC, "p1").others).toHaveLength(1);
  });

  it("with the switch off the strip says so and one click turns it back on", () => {
    setHearsOthers(POC, false);
    const el = strip();
    expect(el.querySelector("[data-pending-off]")?.textContent).toContain("Other chats' changes are off for this chat");
    (el.querySelector(".pc-on") as HTMLButtonElement).click();
    flushSync();
    expect(hearsOthers(POC)).toBe(true);
    expect(el.querySelector("[data-pending-off]")).toBeNull();
  });
});

describe("1343: the button leaves the switch alone", () => {
  it("Don't share these keeps the switch exactly as it was", () => {
    addSharedChange("p1", "chat-blue", "BlueDot", false, [md]);
    const el = strip();
    const before = JSON.stringify(shared.prefs);
    (el.querySelector("[data-pending-drop-all]") as HTMLButtonElement).click();
    flushSync();
    expect(JSON.stringify(shared.prefs)).toBe(before);
    expect(hearsOthers(POC)).toBe(true);
  });
});
