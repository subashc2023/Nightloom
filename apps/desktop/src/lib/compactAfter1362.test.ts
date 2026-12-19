import { beforeEach, describe, expect, it, vi } from "vitest";

/*
 * Nightshift item 1362 (his question, 2026-12-18: "does everything survive compaction?"). A reply's turn lives as
 * long as anything it left running — a background command, a Monitor, a background subagent — so his Compact was
 * refused for all of it ("A reply is running. Compact when it ends."), with nothing to do but come back. Now a click
 * while a Claude Code chat's reply runs arms "compact when it ends" (Rust waits for the chat to go idle); a second
 * click cancels it; the outcome is told once the chat is idle. Against a stubbed backend.
 */
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  compactClaude: vi.fn(async () => ({ record: "r", ledger: "l", turn: "turn 9", ledger_chars: 1 })),
  compactAfterTurn: vi.fn(async () => undefined),
  compactAfterCancel: vi.fn(async () => true),
}));

const api = await import("./api");
const { compactBlock, compactClick, compactLabel, compactTipFor, compactWaits, compacting, AFTER_TIP, AFTER_WAITING_TIP } = await import(
  "./compactCc.svelte"
);
const { autoCompactNotice } = await import("./autoCompact");

const facts = (over: Partial<Parameters<typeof compactBlock>[0]> = {}) => ({
  chat: "c1",
  engine: "claude-code",
  mode: "normal",
  busy: true,
  hasSession: true,
  ...over,
});

beforeEach(() => {
  for (const k of Object.keys(compacting)) delete compacting[k];
  vi.mocked(api.compactClaude).mockClear();
  vi.mocked(api.compactAfterTurn).mockClear();
  vi.mocked(api.compactAfterCancel).mockClear();
});

describe("item 1362: Compact while a reply (or its background step) runs", () => {
  it("is not refused on a Claude Code chat: the control offers to compact when it ends", () => {
    const f = facts();
    expect(compactBlock(f, undefined)).toBeNull();
    expect(compactWaits(f, undefined)).toBe(true);
    expect(compactLabel(undefined, compactWaits(f, undefined))).toBe("Compact when it ends");
    expect(compactTipFor(f, undefined)).toBe(AFTER_TIP);
  });

  it("stays refused where nothing can wait: ChatGPT, Gemini, no session yet, a compaction running", () => {
    expect(compactBlock(facts({ engine: "codex" }), undefined)).toMatch(/A reply is running/);
    expect(compactBlock(facts({ engine: "gemini" }), undefined)).toMatch(/A reply is running/);
    expect(compactBlock(facts({ hasSession: false }), undefined)).toMatch(/A reply is running/);
    expect(compactBlock(facts(), { stage: "running", message: "" })).toMatch(/Compacting now/);
  });

  it("an idle chat compacts at once, as before", async () => {
    const out = await compactClick(facts({ busy: false }), null, () => {}, () => {});
    expect(out).toBe("compacted");
    expect(api.compactClaude).toHaveBeenCalledTimes(1);
    expect(api.compactAfterTurn).not.toHaveBeenCalled();
    expect(compactLabel(compacting.c1)).toBe("Compact");
  });

  it("a click while it runs arms it (Rust waits); the next click cancels it", async () => {
    const toasts: string[] = [];
    expect(await compactClick(facts(), "p1", (t) => toasts.push(t), () => {}, "aside")).toBe("armed");
    expect(api.compactAfterTurn).toHaveBeenCalledWith("c1", "p1", "aside");
    expect(api.compactClaude).not.toHaveBeenCalled();
    expect(compacting.c1.stage).toBe("waiting");
    expect(compactLabel(compacting.c1)).toBe("Compacts when it ends");
    expect(compactTipFor(facts(), compacting.c1)).toBe(AFTER_WAITING_TIP);
    expect(compactBlock(facts(), compacting.c1)).toBeNull();
    expect(toasts.at(-1)).toMatch(/when this reply ends/);
    // Armed, even after the reply ended in the window: the click cancels, never compacts twice.
    expect(await compactClick(facts({ busy: false }), "p1", (t) => toasts.push(t), () => {})).toBe("cancelled");
    expect(api.compactAfterCancel).toHaveBeenCalledWith("c1");
    expect(api.compactClaude).not.toHaveBeenCalled();
    expect(compacting.c1.stage).toBe("failed");
  });

  it("its outcome, once the chat is idle, is told and the chat re-read; a cancel or the wait says nothing more", () => {
    expect(autoCompactNotice("done", "after-reply", null)).toEqual({
      reload: true,
      toast: "compacted after the reply ended — the next message starts from the summary",
    });
    expect(autoCompactNotice("done", "after-reply", "Master Chat")?.toast).toMatch(/^“Master Chat” compacted after/);
    expect(autoCompactNotice("failed", "after-reply", null, false, "the summary came back short")?.toast).toMatch(
      /did not happen: the summary came back short/,
    );
    expect(autoCompactNotice("failed", "after-reply", null, false, "Not compacted — you cancelled it")).toBeNull();
    // A send won the race at the turn's end: that try failed, Rust waits again — no "did not happen" toast.
    expect(autoCompactNotice("failed", "after-reply", null, false, "A reply is running in this chat — compact when it ends")).toBeNull();
    expect(
      autoCompactNotice("failed", "after-reply", null, false, "A message went in while compacting — nothing changed; compact again"),
    ).toBeNull();
    expect(
      autoCompactNotice("failed", "after-reply", null, false, "Not compacted — messages kept going in as the reply ended")?.toast,
    ).toMatch(/messages kept going in/);
    expect(autoCompactNotice("waiting", "after-reply", null)).toBeNull();
    // His plain click still has no notice here (its own toast).
    expect(autoCompactNotice("done", "click", null)).toBeNull();
  });
});
