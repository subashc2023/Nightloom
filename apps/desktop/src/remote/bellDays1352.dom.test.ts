// @vitest-environment happy-dom
/*
 * Item 1352 issue 5 (audit pass 1, 34-bell.png): the bell's drop put rows from today and yesterday under one
 * "Tonight" head, and cut titles at ~16 characters (time, ×N, chevron and ✓ beside them). Heads by day now, and
 * the time sits under the title.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import NotifyDrop from "./NotifyDrop.svelte";
import { dayLabel } from "./notifyDays";

window.matchMedia = ((query: string) => ({ matches: query.includes("reduce"), media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof window.matchMedia;

let root: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
});

const iso = (daysAgo: number, h: number) => {
  const d = new Date();
  d.setDate(d.getDate() - daysAgo);
  d.setHours(h, 0, 0, 0);
  return d.toISOString();
};
const row = (key: string, at: string) => ({ key, unseen: true, label: "SPAR Page Audit 1 (Read criteria, compare projects)", sub: "Done · Finished", when: "1:30 PM", at, tone: "ok" as const, opens: true });

describe("1352 (5): the bell groups rows by their day", () => {
  it("Today and Yesterday heads with their counts; the time under the title", () => {
    (window as unknown as { happyDOM?: { setViewport(v: { width: number; height: number }): void } }).happyDOM?.setViewport({ width: 390, height: 844 });
    root = mount(NotifyDrop, {
      target: document.body,
      props: {
        rows: [row("a", iso(0, 0)), row("b", iso(0, 0)), row("c", iso(1, 0)), row("d", iso(1, 0)), row("e", iso(1, 0))],
        unseen: 5,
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
    const heads = [...document.querySelectorAll("[data-b5-day]")].map((h) => h.textContent?.replace(/\s+/g, " ").trim());
    expect(heads).toEqual(["Today 2", "Yesterday 3"]);
    expect(document.body.textContent).not.toContain("Tonight");
    const first = document.querySelector(".b5-hrow .p2-rb small");
    // ~~"1:30 PM", the row's own words~~ (issue 14, 2026-12-17): the clock time of its `at`.
    expect(first?.querySelector(".b5-when")?.textContent).toBe("12:00 AM");
  });

  it("an older day reads as its weekday and date; an unknown time as Earlier", () => {
    const now = Date.parse("2026-12-17T14:20:00");
    expect(dayLabel("2026-12-17T08:03:00", now)).toBe("Today");
    expect(dayLabel("2026-12-16T23:00:00", now)).toBe("Yesterday");
    expect(dayLabel("2026-12-14T10:00:00", now)).not.toMatch(/Today|Yesterday|Earlier/);
    expect(dayLabel(null, now)).toBe("Earlier");
  });
});
