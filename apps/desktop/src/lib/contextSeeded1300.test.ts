// Item 1300, full review 2026-12-16 (mac-ui nit 9): the top bar's "estimated" mark (`contextSeeded`) and the figure
// (`contextUsed`) follow one rule — an estimate only when there is one (the measured prefix plus the seed). With no
// prefix measured anywhere there is no figure, so nothing is marked estimated either.
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

const { app, contextSeeded, contextUsed } = await import("./state.svelte");
const { resetPrefixes } = await import("./prefixEstimate");
import type { SessionEvent } from "./types";

const at = "2026-12-16T09:00:00Z";
const sess = (id: string) => ({ event: "agent_session", agent: "claude-code", id, at }) as SessionEvent;
const comp = (from: string) =>
  ({ event: "hand_off", brief: "x".repeat(30_000), context: 300_000, reason: "compact", compact: { from_session: from, record: "/r", turn: "T", trigger: "auto-cold" }, at }) as SessionEvent;
const reply = (input: number) => ({ event: "assistant_message", blocks: [], usage: { input_tokens: input, output_tokens: 1_000 }, at }) as unknown as SessionEvent;

beforeEach(() => {
  resetPrefixes();
  app.activeSessionId = "chat-1300n";
  app.liveUsage = null;
});

describe("1300: one rule for the seeded figure and its mark", () => {
  it("no prefix measured anywhere: no figure, and not marked estimated", () => {
    app.events = [sess("a"), comp("a"), sess("b")];
    expect(contextUsed()).toBeNull();
    expect(contextSeeded()).toBe(false);
  });

  it("a prefix measured: the estimate, marked so", () => {
    app.events = [sess("a"), reply(40_000), comp("a"), sess("b")];
    expect(contextUsed()).not.toBeNull();
    expect(contextSeeded()).toBe(true);
  });
});
