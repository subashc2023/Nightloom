// @vitest-environment happy-dom
/*
 * Item 1355: past 250k in a busy stretch, his send swaps the ready summary in (Rust, `busy_stretch::swap_at_send`)
 * and the message goes out on the swapped chat. The window's `claude-compact` event then says `at_send`, and the
 * toast it raises carries Undo for that turn. Undo pressed while that reply still runs waits for its end, then goes
 * in through the divider's own path (`uncompact_claude`).
 */
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
const bus = vi.hoisted(() => ({ handlers: {} as Record<string, ((e: { payload: unknown }) => void)[]>, calls: [] as string[] }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, fn: (e: { payload: unknown }) => void) => {
    (bus.handlers[name] ??= []).push(fn);
    return () => {};
  },
  emit: async () => {},
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string) => {
    bus.calls.push(cmd);
    if (cmd === "uncompact_claude") return null;
    if (cmd === "transcript") return [];
    throw new Error("no backend");
  },
}));

// Loaded as compactRelease1299.dom.test.ts loads them (the asides' save effect reads `app` once a window exists).
await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { startAutoCompactNotices, undoAfterReply } = await import("./autoCompact.svelte");

const CHAT = "chat-1355";
const fire = (payload: Record<string, unknown>) => {
  for (const fn of bus.handlers["claude-compact"] ?? []) fn({ payload });
};
const settle = () => new Promise((r) => setTimeout(r, 0));

beforeEach(async () => {
  app.activeSessionId = CHAT;
  app.busy = false;
  app.toasts = [];
  app.events = [];
  bus.calls = [];
  startAutoCompactNotices();
  await settle();
});

describe("1355: the swap at his send shows Undo", () => {
  it("the at-send swap's toast carries Undo; a click's swap and an automatic one do not change", async () => {
    fire({ chat: CHAT, stage: "done", message: "", trigger: "busy-stretch", at_send: true });
    const t = app.toasts.at(-1);
    expect(t?.text).toMatch(/your message went out on the summary/i);
    expect(t?.action?.label).toBe("Undo");
    // His click on the card (item 1271): the toast as before, no action.
    fire({ chat: CHAT, stage: "done", message: "", trigger: "busy-stretch" });
    expect(app.toasts.at(-1)?.text).toMatch(/continued from the summary/i);
    expect(app.toasts.at(-1)?.action).toBeUndefined();
  });

  it("Undo pressed while the reply runs waits for its end, then undoes", async () => {
    fire({ chat: CHAT, stage: "done", message: "", trigger: "busy-stretch", at_send: true });
    app.busy = true;
    const done = undoAfterReply(CHAT, 5);
    await new Promise((r) => setTimeout(r, 20));
    expect(bus.calls).not.toContain("uncompact_claude");
    expect(app.toasts.at(-1)?.text).toMatch(/Undo goes in when this reply ends/);
    app.busy = false;
    expect(await done).toBe(true);
    expect(bus.calls).toContain("uncompact_claude");
  });
});
