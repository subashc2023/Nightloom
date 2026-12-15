// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

/*
 * Item 1216e (review of 1216d, item 980's "behaviour, not source"): the window's real `approval-nudge` listener,
 * registered by `init()` against a stubbed backend, given a `withdrawn` nudge for a write helper's card — the card
 * comes down in the chat on screen or in a background chat, with the note, and a nudge for a card not up changes
 * nothing and says nothing.
 */
const h = vi.hoisted(() => ({ listeners: {} as Record<string, (e: { payload: unknown }) => void> }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => [], convertFileSrc: (s: string) => s }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, fn: (e: { payload: unknown }) => void) => {
    h.listeners[name] = fn;
    return () => {};
  },
  emit: async () => {},
}));

// As silentHelper.dom.test.ts: the aside store first, so its effect finds the app state.
await import("./asides.svelte");
const st = await import("./state.svelte");
const { app } = st;
await st.init().catch(() => {});

const card = (id: string, chat?: string) => ({ id, name: "Bash", input: { command: "touch x" }, chat }) as never;
const nudge = (id: string, chat?: string) =>
  h.listeners["approval-nudge"]({ payload: { id, name: "Bash", chat, stage: "withdrawn" } });

describe("a write helper's card withdrawn in the window (item 1216e)", () => {
  it("is registered", () => {
    expect(typeof h.listeners["approval-nudge"]).toBe("function");
  });

  it("takes the card down in the chat on screen, with the note, and only that card", () => {
    app.toasts = [];
    app.pendingApprovals = [card("helper:r1:a"), card("helper:r1:b")];
    nudge("helper:r1:a");
    expect(app.pendingApprovals.map((r) => r.id)).toEqual(["helper:r1:b"]);
    expect(app.toasts.map((t) => t.text)).toEqual(["A helper stopped waiting for its command, so it did not run."]);
  });

  it("takes it down in a background chat, leaving the chat on screen alone", () => {
    app.toasts = [];
    app.pendingApprovals = [card("helper:r2:z")];
    app.background["bg-chat"] = { approvals: [card("helper:r2:a", "bg-chat")] } as never;
    nudge("helper:r2:a", "bg-chat");
    expect(app.background["bg-chat"].approvals).toEqual([]);
    expect(app.pendingApprovals.map((r) => r.id)).toEqual(["helper:r2:z"]);
    expect(app.toasts).toHaveLength(1);
    delete app.background["bg-chat"];
  });

  it("says nothing for a card that is not up", () => {
    app.toasts = [];
    app.pendingApprovals = [card("helper:r3:b")];
    nudge("helper:r3:gone");
    expect(app.pendingApprovals.map((r) => r.id)).toEqual(["helper:r3:b"]);
    expect(app.toasts).toEqual([]);
  });
});
