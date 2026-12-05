// @vitest-environment happy-dom
/*
 * Blocker 2479 on the phone: the bell's drop draws a folded run as one row with its count; a tap opens or shuts its
 * fold (the parent keeps it), the open fold shows each row, its check marks the run; and the kept place reads the
 * open folds back.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import NotifyDrop from "./NotifyDrop.svelte";
import { emptyHomeKept, readHomeKept } from "./homeFirst";

window.matchMedia = ((query: string) => ({ matches: query.includes("reduce"), media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof window.matchMedia;

let root: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
});

const kid = (i: number) => ({ key: `k${i}`, unseen: true, label: "Exam 4", sub: "Done · Finished", when: `8:${10 + i} AM`, tone: "ok" as const, opens: true });
function drop(open: boolean) {
  const calls = { toggle: [] as string[], one: [] as string[], open: [] as string[] };
  const kids = Array.from({ length: 15 }, (_, i) => kid(i));
  root = mount(NotifyDrop, {
    target: document.body,
    props: {
      rows: [{ ...kids[0], key: "run:k14", kids, open }, { key: "c", unseen: false, label: "CI green", sub: "Done · 6 jobs", when: "7:02 AM", tone: "ok", opens: true }],
      unseen: 15,
      older: 0,
      never: false,
      pushHosts: null,
      pushFirst: false,
      onmarkone: (k: string) => void calls.one.push(k),
      onmarkall: () => {},
      onclear: () => {},
      onopenrow: (k: string) => void calls.open.push(k),
      ontogglerun: (k: string) => void calls.toggle.push(k),
      onclose: () => {},
    },
  });
  flushSync();
  return calls;
}

describe("the bell's drop folds repeats (blocker 2479)", () => {
  it("draws the run as one row with ×15; a tap toggles its fold instead of opening a chat", () => {
    const calls = drop(false);
    const head = document.querySelector<HTMLElement>(".b5-run")!;
    expect(head.querySelector(".b5-x")?.textContent).toBe("×15");
    expect(document.querySelector("[data-b5-fold]")).toBeNull();
    head.querySelector<HTMLButtonElement>(".p2-r")!.click();
    expect(calls.toggle).toEqual(["run:k14"]);
    expect(calls.open).toEqual([]);
    head.querySelector<HTMLButtonElement>(".h-hseen")!.click();
    expect(calls.one).toEqual(["run:k14"]);
  });
  it("an open fold shows each row, and each opens its chat", () => {
    const calls = drop(true);
    const rows = document.querySelectorAll<HTMLElement>("[data-b5-fold] .b5-hrow .p2-r");
    expect(rows).toHaveLength(15);
    rows[3].click();
    expect(calls.open).toEqual(["k3"]);
  });
  it("the kept place reads open folds back, and starts with none", () => {
    expect(emptyHomeKept().runs).toEqual({});
    expect(readHomeKept({ runs: { "run:a": 1 } }).runs).toEqual({ "run:a": 1 });
    expect(readHomeKept({ runs: ["x"] }).runs).toEqual({});
  });
});
