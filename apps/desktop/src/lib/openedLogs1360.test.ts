// Item 1360: a closed tab's chat log is let go at once (the page sat at ~1 GB with up to eight logs kept).
import { describe, expect, it, vi } from "vitest";

vi.mock("./api", () => ({
  openSessionSince: async (id: string) => ({ events: [{ id }], stamp: "s1" }),
  openSession: async () => [],
}));

const logs = await import("./openedLogs");

describe("closed tabs let their logs go (1360)", () => {
  it("names the chats gone from the strip", () => {
    expect(logs.closedChats(new Set(["a", "b", "c"]), new Set(["a", "c"]))).toEqual(["b"]);
    expect(logs.closedChats(new Set(["a"]), new Set(["a", "d"]))).toEqual([]);
  });
  it("forgetting a closed chat frees its kept log", async () => {
    logs.forgetOpened();
    await logs.readOpened("a");
    await logs.readOpened("b");
    expect(logs.keptCount()).toBe(2);
    for (const id of logs.closedChats(new Set(["a", "b"]), new Set(["a"]))) logs.forgetOpened(id);
    expect(logs.keptCount()).toBe(1);
  });
});
