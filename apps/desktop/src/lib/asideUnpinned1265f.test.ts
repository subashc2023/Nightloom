// Item 1265 follow-up (2026-12-15): a ChatGPT or Gemini aside is not pinned where it branched; its box says so and why.
import { describe, expect, it } from "vitest";
import { unpinnedAsideNote } from "./engineCaps";

describe("the not-pinned note of a ChatGPT or Gemini aside", () => {
  it("is shown for ChatGPT and Gemini asides, each with its own reason", () => {
    const codex = unpinnedAsideNote("codex");
    const gemini = unpinnedAsideNote("gemini");
    expect(codex?.line).toMatch(/not pinned/);
    expect(gemini?.line).toMatch(/not pinned/);
    expect(codex?.tip).toMatch(/app-server/);
    expect(gemini?.tip).toMatch(/no fork/);
    // Tooltips: two short lines (his rule).
    for (const n of [codex, gemini]) expect(n?.tip.split("\n")).toHaveLength(2);
  });

  it("is absent for a Claude Code aside (pinned) and for no engine", () => {
    expect(unpinnedAsideNote("claude-code")).toBeNull();
    expect(unpinnedAsideNote(undefined)).toBeNull();
    expect(unpinnedAsideNote(null)).toBeNull();
  });
});
