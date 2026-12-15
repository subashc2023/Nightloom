// @vitest-environment happy-dom
/** Item 1278b: the phone's batch line — the chat's runs with Stop while one runs. */
import { describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import BatchRows from "./BatchRows.svelte";
import type { BatchRun } from "../lib/batchRun";

const base: BatchRun = {
  id: "a1",
  chat: "c1",
  aside: null,
  out: "/w/rows.x.jsonl",
  model: "google/x",
  state: "running",
  to_ask: 10,
  asked: 4,
  answered: 4,
  errors: 0,
  spent_usd: 0.02,
  file_spent_usd: 0.02,
  max_usd: 1,
  paid: true,
  started: "2026-12-15T03:50:00-08:00",
  updated: "2026-12-15T03:59:30-08:00",
  notified: false,
  stop_reason: null,
  last_error: null,
  summary: "",
};

describe("the phone's batch line", () => {
  it("shows rows and money, stops a running one, and has no Stop once it ended", async () => {
    const onstop = vi.fn(async () => {});
    const host = document.createElement("div");
    document.body.appendChild(host);
    const c = mount(BatchRows, { target: host, props: { runs: [base, { ...base, id: "a2", state: "done", asked: 10 }], onstop } });
    flushSync();
    const rows = host.querySelectorAll("[data-batch]");
    expect(rows.length).toBe(2);
    expect(rows[0].textContent).toContain("Batch running 4 / 10 rows · $0.02 / $1.00");
    expect(rows[1].textContent).toContain("Batch done");
    expect(rows[1].querySelector("button")).toBeNull();
    rows[0].querySelector<HTMLButtonElement>('[data-act="batch-stop"]')!.click();
    await Promise.resolve();
    expect(onstop).toHaveBeenCalledWith("a1");
    flushSync();
    expect(rows[0].textContent).toContain("Batch stopping");
    unmount(c);
  });
});
