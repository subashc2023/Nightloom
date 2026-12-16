// @vitest-environment happy-dom
/*
 * Item 1297 (#10), full review 2026-12-16 (mac-ui #5): an aside's pressed Stop stays pressed until its exchange's
 * process ends — and, as the chat's (`releaseStop`), turns back into a Stop when its own cancel call fails, so a hung
 * ask never leaves the box with a pressed Stop and no Send.
 */
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
const pending = vi.hoisted(() => new Map<number, (v: unknown) => void>());
const cancel = vi.hoisted(() => ({ fail: false }));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  askAside: vi.fn((_text: string, seq: number) => new Promise((res) => pending.set(seq, res))),
  cancelAside: vi.fn(async () => {
    if (cancel.fail) throw new Error("the backend did not answer");
    return null;
  }),
}));

await import("./asides.svelte");
const { app, askAside, asideAsking } = await import("./state.svelte");
const { asideStoppingSince, asideTurnEvent, stopAside } = await import("./state/asides.svelte");

const settle = async () => {
  for (let i = 0; i < 4; i++) await new Promise((r) => setTimeout(r, 0));
};

beforeEach(() => {
  pending.clear();
  cancel.fail = false;
  app.asides = [];
  app.aside = null;
  app.toasts = [];
  app.activeSessionId = "chat-S";
  app.connection = {
    provider: "claude-code", model: "default", thinking: "off", tools: false, contextLimit: null, price: null, mcp: [],
    reviewers: [], workspace: "/tmp", search: null, knowledge: null, engine: "claude-code", agent: null,
  } as never;
});

async function asking() {
  void askAside("why?", { text: "passage", role: "assistant", ordinal: 1 });
  await settle();
  const a = app.asides[app.asides.length - 1]!;
  expect(asideAsking(a)).not.toBeNull();
  return a;
}

describe("1297 #10: the aside's pressed Stop", () => {
  it("stays pressed while the cancel is on its way and the ask has not returned", async () => {
    const a = await asking();
    stopAside(a);
    await settle();
    expect(asideStoppingSince(a)).not.toBeNull();
  });

  it("turns back into a Stop when its cancel call fails", async () => {
    cancel.fail = true;
    const a = await asking();
    stopAside(a);
    expect(asideStoppingSince(a)).not.toBeNull();
    await settle();
    expect(asideStoppingSince(a)).toBeNull();
  });

  it("its retry line says stopping, as the chat's (full review, nit 7)", async () => {
    const a = await asking();
    const t = asideAsking(a)!;
    asideTurnEvent(t, { type: "retry", attempt: 1, max_retries: 10, error: "overloaded", status: 529, delay_ms: 2000, waited_ms: 0 });
    stopAside(a);
    const line = t.segments!.find((g) => g.kind === "retry") as { stopping?: boolean } | undefined;
    expect(line?.stopping).toBe(true);
  });
});
