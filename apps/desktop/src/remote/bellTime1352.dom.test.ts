// @vitest-environment happy-dom
/*
 * Item 1352 issue 14 (audit pass 2, p2-05-bell.png): under the bell's YESTERDAY head every row read
 * "Yesterday · Done · Finished" — the head says the day, and the row lost its time. A row shows its clock time.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import NotifyDrop from "./NotifyDrop.svelte";
import { rowTime } from "./notifyDays";

window.matchMedia = ((query: string) => ({ matches: query.includes("reduce"), media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof window.matchMedia;

let root: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
});

const at = (daysAgo: number, h: number, m: number) => {
  const d = new Date();
  d.setDate(d.getDate() - daysAgo);
  d.setHours(h, m, 0, 0);
  return d.toISOString();
};

describe("1352 (14): a bell row under a day head shows its time", () => {
  it("yesterday's rows read 7:04 PM, not Yesterday", () => {
    root = mount(NotifyDrop, {
      target: document.body,
      props: {
        rows: [
          { key: "a", unseen: true, label: "Today's", sub: "Done · Finished", when: "1:30 PM", at: at(0, 13, 30), tone: "ok" as const, opens: true },
          { key: "b", unseen: true, label: "Yesterday's", sub: "Done · Finished", when: "Yesterday", at: at(1, 19, 4), tone: "ok" as const, opens: true },
        ],
        unseen: 2,
        older: 0,
        never: false,
        pushHosts: null,
        pushFirst: false,
        onmarkone: () => {},
        onmarkall: () => {},
        onclear: () => {},
        onopenrow: () => {},
        onclose: () => {},
      },
    });
    flushSync();
    const whens = [...document.querySelectorAll(".b5-when")].map((w) => w.textContent);
    expect(whens).toEqual(["1:30 PM", "7:04 PM"]);
    expect(document.querySelector(".b5-list")?.textContent).not.toContain("Yesterday ·");
  });

  it("a row with no known time keeps its words", () => {
    expect(rowTime(null, "Yesterday")).toBe("Yesterday");
    expect(rowTime("not a time", "Mon")).toBe("Mon");
  });
});
