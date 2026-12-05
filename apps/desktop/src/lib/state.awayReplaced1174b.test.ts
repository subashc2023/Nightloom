import { describe, expect, it, vi } from "vitest";
import { app } from "./state.svelte";
import { rereadIfStale, rereadReplaced } from "./state/sessions.svelte";
import { drafts } from "./drafts.svelte";
import type { SessionEvent } from "./types";

/**
 * Item 1174b: a sync pass swapped the phone's newer version of the open
 * chat in. The window re-reads it where it stands — the phone's turn joins
 * the end, the draft stays — and never while a turn runs here.
 */
const OLD = [{ event: "user_message", text: "one", at: "2026-12-05T00:00:00Z" }] as unknown as SessionEvent[];
const NEW = [...OLD, { event: "user_message", text: "phone two", at: "2026-12-05T00:01:00Z" }] as unknown as SessionEvent[];

const opened = vi.fn(async (_id: string) => NEW);
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  openSession: (id: string) => opened(id),
  transcript: vi.fn(async () => []),
}));

describe("a chat brought up to date from the phone (item 1174b)", () => {
  it("re-reads the open chat in place and keeps its draft", async () => {
    app.activeSessionId = "x";
    app.events = OLD;
    app.busy = false;
    const before = JSON.stringify(drafts);
    await rereadReplaced(["x"]);
    expect(opened).toHaveBeenCalledWith("x");
    expect(app.events).toEqual(NEW);
    expect(app.activeSessionId).toBe("x");
    expect(JSON.stringify(drafts)).toBe(before);
  });

  it("leaves the open chat alone while a turn runs here, and other chats' views to their panes", async () => {
    opened.mockClear();
    app.activeSessionId = "x";
    app.events = OLD;
    app.busy = true;
    await rereadReplaced(["x", "y"]);
    expect(opened).not.toHaveBeenCalled();
    expect(app.events).toEqual(OLD);
    // Review fix 5: re-read once the turn ends.
    app.busy = false;
    await rereadIfStale();
    expect(opened).toHaveBeenCalledWith("x");
    expect(app.events).toEqual(NEW);
    opened.mockClear();
    await rereadIfStale();
    expect(opened).not.toHaveBeenCalled();
  });
});
