import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: Array<{ cmd: string; id: string; stamp?: string | null }> = [];
let files: Record<string, { stamp: string | null; events: unknown[] }> = {};
vi.mock("./api", () => ({
  openSessionSince: vi.fn(async (id: string, stamp: string | null) => {
    calls.push({ cmd: "since", id, stamp });
    const f = files[id];
    if (!f) throw new Error(`no chat ${id}`);
    return { events: f.stamp !== null && f.stamp === stamp ? null : f.events, stamp: f.stamp };
  }),
  openSession: vi.fn(async (id: string) => {
    calls.push({ cmd: "open", id });
    const f = files[id];
    if (!f) throw new Error(`no chat ${id}`);
    return f.events;
  }),
}));
const { readOpened, forgetOpened, KEPT_LOGS } = await import("./openedLogs");

describe("1186: a switch back to an unchanged chat does not resend its log", () => {
  beforeEach(() => {
    calls.length = 0;
    forgetOpened();
    files = { a: { stamp: "10:1", events: [{ n: 1 }] }, b: { stamp: "20:1", events: [{ n: 2 }] } };
  });

  it("the first open sends the log; a revisit with the same stamp reuses it", async () => {
    const first = await readOpened("a");
    expect(first).toEqual([{ n: 1 }]);
    expect(calls[0]).toEqual({ cmd: "since", id: "a", stamp: null });
    const again = await readOpened("a");
    expect(again).toBe(first);
    expect(calls[1]).toEqual({ cmd: "since", id: "a", stamp: "10:1" });
  });

  it("a changed file is sent in full", async () => {
    await readOpened("a");
    files.a = { stamp: "11:2", events: [{ n: 1 }, { n: 3 }] };
    expect(await readOpened("a")).toEqual([{ n: 1 }, { n: 3 }]);
  });

  it("a running chat (no stamp) is never kept", async () => {
    files.a = { stamp: null, events: [{ n: 1 }] };
    await readOpened("a");
    await readOpened("a");
    expect(calls.map((c) => c.stamp)).toEqual([null, null]);
  });

  it("a missing chat fails with the backend's words", async () => {
    await expect(readOpened("zz")).rejects.toThrow("no chat zz");
  });

  it(`keeps the last ${KEPT_LOGS} chats`, async () => {
    for (let i = 0; i <= KEPT_LOGS; i++) files[`c${i}`] = { stamp: `s${i}`, events: [{ i }] };
    for (let i = 0; i <= KEPT_LOGS; i++) await readOpened(`c${i}`);
    calls.length = 0;
    await readOpened("c0"); // the oldest, dropped
    await readOpened(`c${KEPT_LOGS}`); // the newest, kept
    expect(calls.map((c) => c.stamp)).toEqual([null, `s${KEPT_LOGS}`]);
  });
});
