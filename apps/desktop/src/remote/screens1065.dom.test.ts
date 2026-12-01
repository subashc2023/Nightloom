// @vitest-environment happy-dom
/*
 * Item 1065 (his round-2 picks): the New chat card and the bell's drop, mounted.
 *  - New chat 1: a row opens in place; a pick asks the Mac for that change and closes the row; a project pick goes to
 *    the page's own project switch (which carries the draft); with no project list the row opens the project sheet.
 *  - Notifications 2: rows, the unseen count, ✓ marks one, Mark all seen, a row with a chat opens it, older rows are
 *    counted, the empty drop says so, and push sits in the same drop as its last card.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import NewChatCard from "./NewChatCard.svelte";
import NotifyDrop from "./NotifyDrop.svelte";
import type { Rail } from "./client";

// Reduced motion (as the harness's stills): transitions land at once, so an unmount cancels no running animation.
window.matchMedia = ((query: string) => ({ matches: query.includes("reduce"), media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof window.matchMedia;

let root: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
});
const settle = async () => {
  for (let i = 0; i < 6; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};
const q = <T extends Element = HTMLElement>(s: string) => document.querySelector(s) as T | null;
const text = () => document.body.textContent ?? "";

function card(over: Record<string, unknown> = {}) {
  const calls = { patch: [] as unknown[], project: [] as string[], sheet: 0 };
  root = mount(NewChatCard, {
    target: document.body,
    props: {
      projects: [
        { id: "p1", name: "Nightloom" },
        { id: "p2", name: "Hopecraft" },
      ],
      here: "p1",
      hereName: "Nightloom",
      dot: () => "k-dim",
      rail: { model: "opus", effort: "high", plan: false, ask: false } as Rail,
      modelWord: "Opus",
      readout: "Claude Code · the Mac · 5h 55% · week 64%",
      tone: "ok",
      runsOn: "the Mac · Claude Code",
      note: "Your first message starts the chat on the Mac.",
      open: null,
      onproject: (p: string) => void calls.project.push(p),
      onprojectsheet: () => void calls.sheet++,
      onpatch: async (p: unknown) => {
        calls.patch.push(p);
        return true;
      },
      ...over,
    },
  });
  flushSync();
  return calls;
}

describe("New chat 1 — the lock-on card", () => {
  it("keeps every reading of the page: the readout, Runs on and the first-message line", () => {
    card();
    expect(text()).toContain("Claude Code · the Mac · 5h 55% · week 64%");
    expect(text()).toContain("the Mac · Claude Code");
    expect(text()).toContain("Your first message starts the chat on the Mac.");
    expect([...document.querySelectorAll("[data-nc-row]")].map((r) => r.getAttribute("data-nc-row"))).toEqual(["project", "model", "effort", "mode"]);
  });
  it("opens a row in place and a pick asks the Mac for it, then closes the row", async () => {
    const calls = card();
    q('[data-nc-row="effort"] .nc5-rh')!.click();
    await settle();
    const opts = [...document.querySelectorAll('[data-nc-row="effort"] .nc5-opt')].map((o) => o.textContent?.replace("now", "").trim());
    expect(opts).toEqual(["default", "low", "medium", "high", "xhigh", "max"]);
    (document.querySelectorAll('[data-nc-row="effort"] .nc5-opt')[5] as HTMLElement).click();
    await settle();
    expect(calls.patch).toEqual([{ effort: "max" }]);
    expect(q('[data-nc-row="effort"] .nc5-opt')).toBeNull();
  });
  it("hands a project pick to the page's own switch, and Plan to the settings' Plan", async () => {
    const calls = card();
    q('[data-nc-row="project"] .nc5-rh')!.click();
    await settle();
    (document.querySelectorAll('[data-nc-row="project"] .nc5-opt')[1] as HTMLElement).click();
    await settle();
    expect(calls.project).toEqual(["p2"]);
    q('[data-nc-row="mode"] .nc5-rh')!.click();
    await settle();
    (document.querySelectorAll('[data-nc-row="mode"] .nc5-opt')[1] as HTMLElement).click();
    await settle();
    expect(calls.patch).toEqual([{ ask: true, plan: true }]);
  });
  it("with no project list, the Project row opens the project sheet (only the open project is known)", async () => {
    const calls = card({ projects: [] });
    q('[data-nc-row="project"] .nc5-rh')!.click();
    await settle();
    expect(calls.sheet).toBe(1);
    expect(text()).toContain("Nightloom");
  });
});

function drop(over: Record<string, unknown> = {}) {
  const calls = { one: [] as string[], all: 0, open: [] as string[], close: 0 };
  root = mount(NotifyDrop, {
    target: document.body,
    props: {
      rows: [
        { key: "k1", unseen: true, label: "Fix away-server retry", sub: "Needs you · approval", when: "1:21 PM", tone: "need", opens: true },
        { key: "k2", unseen: false, label: "CI green", sub: "Done · 6 jobs", when: "1:02 PM", tone: "ok", opens: false },
      ],
      unseen: 1,
      older: 2,
      never: false,
      pushHosts: [],
      pushFirst: false,
      onmarkone: (k: string) => void calls.one.push(k),
      onmarkall: () => void calls.all++,
      onclear: () => {},
      onopenrow: (k: string) => void calls.open.push(k),
      onclose: () => void calls.close++,
      ...over,
    },
  });
  flushSync();
  return calls;
}

describe("Notifications 2 — the drop from the bell", () => {
  it("lists the rows with the unseen count, Mark all seen, older-not-shown and push as its last card", () => {
    drop();
    expect(text()).toContain("1 new");
    expect(text()).toContain("Fix away-server retry");
    expect(text()).toContain("2 older, seen — not shown.");
    expect(q("[data-push-card]")).not.toBeNull();
    expect(text()).toContain("Push to this iPhone");
  });
  it("✓ marks one, Mark all seen marks all, a row with a chat opens it, X closes", () => {
    const calls = drop();
    q<HTMLButtonElement>(".h-hseen")!.click();
    [...document.querySelectorAll<HTMLButtonElement>(".p2-bt")].find((b) => b.textContent === "Mark all seen")!.click();
    q<HTMLButtonElement>(".b5-hrow .p2-r")!.click();
    q<HTMLButtonElement>('[aria-label="Close"]')!.click();
    expect(calls).toEqual({ one: ["k1"], all: 1, open: ["k1"], close: 1 });
    // A row without a chat is inert (B4).
    expect(document.querySelectorAll<HTMLButtonElement>(".b5-hrow .p2-r")[1].disabled).toBe(true);
  });
  it("says All caught up with no rows, and Nothing handled yet with no feed at all", () => {
    drop({ rows: [], unseen: 0, older: 3 });
    expect(text()).toContain("All caught up");
    if (root) unmount(root);
    document.body.innerHTML = "";
    drop({ rows: [], unseen: 0, older: 0, never: true, pushHosts: null });
    expect(text()).toContain("Nothing handled yet.");
    expect(q("[data-push-card]")).toBeNull();
  });
  it("opened from another door, the push card starts unfolded", async () => {
    drop({ pushFirst: true });
    await settle();
    expect(q("[data-push-card]")?.classList.contains("open")).toBe(true);
  });
});

