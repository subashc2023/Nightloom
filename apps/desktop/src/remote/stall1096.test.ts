import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Client, Unreachable } from "./client";
import { STALL_MS, StallWatch, gatewayDown, stallLine, stalls } from "./stall";

// Item 1096: a fake Away — `fetch` stubbed per test; no network.
const BASE = "https://away.example";

describe("gatewayDown", () => {
  it("reads 502–504 as the host not answering, but not the host's own 503", () => {
    expect(gatewayDown(503, "")).toBe(true);
    expect(gatewayDown(502, "bad gateway")).toBe(true);
    expect(gatewayDown(504, "")).toBe(true);
    expect(gatewayDown(503, "Home's stage answers only from the Mac — your click was not sent.")).toBe(false);
    expect(gatewayDown(500, "")).toBe(false);
    expect(gatewayDown(404, "")).toBe(false);
  });
});

describe("StallWatch", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("marks a host after a read waits 3 s, and clears it on the answer", () => {
    const w = new StallWatch();
    const seen: string[][] = [];
    w.subscribe((s) => seen.push([...s]));
    const id = w.begin(BASE, "GET");
    vi.advanceTimersByTime(STALL_MS - 1);
    expect(w.stalled(BASE)).toBe(false);
    vi.advanceTimersByTime(1);
    expect(w.stalled(BASE)).toBe(true);
    w.end(id);
    expect(w.stalled(BASE)).toBe(false);
    expect(seen).toEqual([[BASE], []]);
  });

  it("never marks a host for a slow write, or a read that answered in time", () => {
    const w = new StallWatch();
    w.begin(BASE, "POST");
    const quick = w.begin(BASE, "GET");
    vi.advanceTimersByTime(1900);
    w.end(quick);
    vi.advanceTimersByTime(10_000);
    expect(w.stalled(BASE)).toBe(false);
  });

  it("says which host in the bar's words", () => {
    expect(stallLine("Away")).toMatch(/^Away is not answering yet/);
  });
});

describe("Client against a fake Away", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("a 503 from the gateway is Unreachable at once (held, offline bar), not an error banner", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response("no known healthy instances", { status: 503 })));
    const t0 = Date.now();
    const err = await new Client("tok", BASE).state().catch((e) => e);
    expect(err).toBeInstanceOf(Unreachable);
    expect((err as Unreachable).base).toBe(BASE);
    expect(Date.now() - t0).toBeLessThan(3000);
    expect(stalls.stalled(BASE)).toBe(false);
  });

  it("a hanging Away shows the stall within 3 s, while the call goes on", async () => {
    vi.useFakeTimers();
    let answer: (r: Response) => void = () => {};
    vi.stubGlobal("fetch", vi.fn(() => new Promise<Response>((res) => (answer = res))));
    const call = new Client("tok", BASE).state().catch((e) => e);
    await vi.advanceTimersByTimeAsync(STALL_MS);
    expect(stalls.stalled(BASE)).toBe(true);
    // ~35 s later Fly answers 503: the stall gives way to Unreachable.
    await vi.advanceTimersByTimeAsync(32_000);
    answer(new Response("", { status: 503 }));
    expect(await call).toBeInstanceOf(Unreachable);
    expect(stalls.stalled(BASE)).toBe(false);
  });
});
