// Item 1075: every toast is written to the toast log (errors and routine apart) and kept for the bell's Toasts
// tab; a canary notice toasts once ever, never when stale.
import { beforeEach, describe, expect, it, vi } from "vitest";

const logged: { text: string; kind: string; source: string; action: string | null }[] = [];
vi.mock("./api", async (orig) => ({
  ...(await orig<typeof import("./api")>()),
  toastLog: (text: string, kind: string, source: string, action: string | null) => {
    logged.push({ text, kind, source, action });
    return Promise.resolve(null);
  },
}));

import { app } from "./state.svelte";
import { addToast, progressToast, settleToast, toastHistory, updateToast } from "./state/toasts.svelte";
import { CANARY_TOAST_WITHIN_MS, canaryToastsNow, loadCanaryToasted, saveCanaryToasted } from "./centre";

beforeEach(() => {
  vi.useFakeTimers();
  app.toasts = [];
  logged.length = 0;
  toastHistory.length = 0;
});

describe("1075: the toast log", () => {
  it("writes each toast with its kind, the window and its button", () => {
    addToast("Cache ping failed: the chat's process ended");
    addToast("Removed from context", { label: "Undo", run: () => {} });
    expect(logged).toEqual([
      { text: "Cache ping failed: the chat's process ended", kind: "error", source: "window", action: null },
      { text: "Removed from context", kind: "info", source: "window", action: "Undo" },
    ]);
    expect(toastHistory.map((t) => t.text)).toEqual(["Removed from context", "Cache ping failed: the chat's process ended"]);
  });
  it("a progress toast logs its start and its result, not each step", () => {
    const id = progressToast("Dreaming…");
    updateToast(id, "Dreaming… step 2");
    settleToast(id, "The dream could not finish");
    expect(logged.map((l) => [l.text, l.kind])).toEqual([
      ["Dreaming…", "info"],
      ["The dream could not finish", "error"],
    ]);
  });
  it("a toast settled after he closed it is logged once", () => {
    settleToast(999, "Done: 3 notes changed");
    expect(logged.map((l) => l.text)).toEqual(["Done: 3 notes changed"]);
  });
});

describe("1075: a canary notice toasts once, and never stale", () => {
  const now = Date.parse("2026-12-02T10:00:00Z");
  it("toasts a fresh notice not toasted before", () => {
    expect(canaryToastsNow({ id: "canary:758:cache:2.1.334", at: "2026-12-02T09:00:00Z" }, new Set(), now)).toBe(true);
  });
  it("not one already toasted, in this run or an earlier one", () => {
    saveCanaryToasted(new Set(["canary:758:cache:2.1.332"]));
    const kept = loadCanaryToasted();
    expect(canaryToastsNow({ id: "canary:758:cache:2.1.332", at: "2026-12-02T09:59:00Z" }, kept, now)).toBe(false);
  });
  it("not the Nov 27 one on a Dec 2 launch: logged over a day ago, it stays in the bell quietly", () => {
    expect(canaryToastsNow({ id: "canary:758:cache:2.1.332", at: "2026-11-27T22:10:46Z" }, new Set(), now)).toBe(false);
    expect(CANARY_TOAST_WITHIN_MS).toBe(24 * 60 * 60 * 1000);
  });
  it("a notice with no time (the bundle check's is now) toasts", () => {
    expect(canaryToastsNow({ id: "canary:758:bundle:2.1.334", at: null }, new Set(), now)).toBe(true);
  });
});
