// @vitest-environment happy-dom
/**
 * Item 1278b: a batch a chat started is one live line in that chat (or that
 * aside) — rows done / total, money spent / ceiling, Stop while it runs —
 * and its end is told once: the Mac's banner and the phone's push.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import type { BatchRun } from "./batchRun";

const calls = vi.hoisted(() => [] as Array<[string, Record<string, unknown> | undefined]>);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args?: Record<string, unknown>) => {
    calls.push([cmd, args]);
    return cmd === "batch_runs" ? [] : null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const BatchRunLine = (await import("./BatchRunLine.svelte")).default;
const { batches, tellEnds } = await import("./batchRuns.svelte");
const { asideKey, asideRunsOf, batchBanner, batchLine, owedNews, runsFor } = await import("./batchRun");

const NOW = Date.parse("2026-12-15T04:00:00-08:00");
const CHAT = "5eb30ca1-0d5f-4c1e-9c7a-0a1b2c3d4e5f";

function run(over: Partial<BatchRun> = {}): BatchRun {
  return {
    id: "a1",
    chat: CHAT,
    aside: null,
    out: "/w/rows.google_gemini.jsonl",
    model: "google/gemini-2.5-flash-lite",
    state: "running",
    to_ask: 120,
    asked: 40,
    answered: 39,
    errors: 1,
    spent_usd: 0.03,
    file_spent_usd: 0.03,
    max_usd: 1,
    paid: true,
    started: "2026-12-15T03:50:00-08:00",
    updated: "2026-12-15T03:59:30-08:00",
    notified: false,
    stop_reason: null,
    last_error: null,
    summary: "",
    ...over,
  };
}

afterEach(() => {
  batches.runs = [];
  calls.length = 0;
  document.body.innerHTML = "";
});

describe("the row's words", () => {
  it("says rows done / total and the money against the ceiling; the plan's runs say so instead", () => {
    expect(batchLine(run())).toMatchObject({ state: "running", head: "Batch running", figures: "40 / 120 rows · $0.03 / $1.00 · 1 error" });
    expect(batchLine(run({ paid: false, errors: 0, state: "done", asked: 120 })).figures).toBe("120 / 120 rows · on the plan");
    expect(batchLine(run({ state: "died", stop_reason: "the run's process is gone" }))).toMatchObject({ state: "failed", head: "Batch failed" });
    expect(batchLine(run({ state: "stopped", stop_reason: "ceiling" })).tip).toContain("ceiling");
  });

  it("puts each run in the chat or the aside that started it, and an ended one for half an hour", () => {
    const rows = [
      run({ id: "chat" }),
      run({ id: "aside", aside: "u1" }),
      run({ id: "other", chat: "other-chat" }),
      run({ id: "old", state: "done", updated: "2026-12-15T03:20:00-08:00" }),
      run({ id: "recent", state: "done", updated: "2026-12-15T03:45:00-08:00" }),
    ];
    expect(runsFor(rows, CHAT, null, NOW).map((r) => r.id)).toEqual(["chat", "recent"]);
    expect(runsFor(rows, CHAT, "u1", NOW).map((r) => r.id)).toEqual(["aside"]);
    expect(runsFor(rows, null, null, NOW)).toEqual([]);
    expect(asideRunsOf(rows, CHAT, NOW).map((r) => r.id)).toEqual(["aside"]);
    expect(asideKey("u:1/x")).toBe("u1x");
  });

  it("owes news only for an ended, untold run of the last day", () => {
    const rows = [
      run({ id: "running" }),
      run({ id: "done", state: "done" }),
      run({ id: "told", state: "done", notified: true }),
      run({ id: "stale", state: "done", updated: "2026-12-13T03:00:00-08:00" }),
    ];
    expect(owedNews(rows, NOW).map((r) => r.id)).toEqual(["done"]);
    expect(batchBanner(run({ state: "done", asked: 120 }), "Labels")).toEqual({
      title: "Labels — batch finished",
      body: "120 / 120 rows · $0.03 / $1.00 · 1 error · rows.google_gemini.jsonl",
      failed: false,
    });
    expect(batchBanner(run({ state: "died" }), "Labels").failed).toBe(true);
  });
});

describe("its end, told", () => {
  it("posts the push and marks it told, once", async () => {
    app.sessions = [{ id: CHAT, title: "Labels", first_user: null } as never];
    const rows = [run({ state: "failed", last_error: "HTTP 500" })];
    await Promise.all([tellEnds(rows, NOW), tellEnds(rows, NOW)]);
    const pushes = calls.filter(([c]) => c === "push_note");
    expect(pushes.length).toBe(1);
    expect(pushes[0][1]).toMatchObject({ what: "failed", chat: CHAT, label: "Labels" });
    expect(calls.filter(([c]) => c === "batch_notified")).toEqual([["batch_notified", { id: "a1" }]]);
  });
});

describe("the line in the chat", () => {
  it("shows the chat's running batch with Stop, and stops it", async () => {
    batches.runs = [run(), run({ id: "a2", aside: "u1" })];
    batches.now = NOW;
    const host = document.createElement("div");
    document.body.appendChild(host);
    const c = mount(BatchRunLine, { target: host, props: { chat: CHAT } });
    flushSync();
    const lines = host.querySelectorAll("[data-batch]");
    expect(lines.length).toBe(1);
    expect(lines[0].textContent).toContain("Batch running");
    expect(lines[0].textContent).toContain("40 / 120 rows");
    const btn = host.querySelector<HTMLButtonElement>('button[aria-label="Stop this batch"]');
    btn!.click();
    await new Promise((r) => setTimeout(r, 0));
    // 1278c: the line names its chat, so the backend stops only that chat's run.
    expect(calls).toContainEqual(["batch_stop", { id: "a1", chat: CHAT, aside: null }]);
    unmount(c);
  });

  it("1278c: an aside's line stops with its own aside key", async () => {
    batches.runs = [run({ id: "a2", aside: "u1" })];
    batches.now = NOW;
    const host = document.createElement("div");
    document.body.appendChild(host);
    const c = mount(BatchRunLine, { target: host, props: { chat: CHAT, aside: "u1" } });
    flushSync();
    host.querySelector<HTMLButtonElement>('button[aria-label="Stop this batch"]')!.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(calls).toContainEqual(["batch_stop", { id: "a2", chat: CHAT, aside: "u1" }]);
    unmount(c);
  });
});
