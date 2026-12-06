// Item 1181: Compact and the hand-off on a Gemini chat (the council is gemini1181c.test.ts).
import { describe, expect, it } from "vitest";
import { engineCaps, handsOffOn, offReason } from "./engineCaps";
import { compactBlock, compactShown } from "./compactCc.svelte";

const facts = { chat: "c1", engine: "gemini", mode: "normal", busy: false, hasSession: true };

describe("Compact on a Gemini chat", () => {
  it("is drawn and can go once the chat has a Gemini reply", () => {
    expect(compactShown(facts)).toBe(true);
    expect(compactBlock(facts, undefined)).toBeNull();
    expect(offReason("gemini", "compact")).toBeNull();
  });
  it("says why it waits: no reply yet, a reply running, a compaction running", () => {
    expect(compactBlock({ ...facts, hasSession: false }, undefined)).toBe("Nothing to compact yet.\nThis chat has no Gemini reply.");
    expect(compactBlock({ ...facts, busy: true }, undefined)).toMatch(/A reply is running/);
    expect(compactBlock(facts, { stage: "running" } as never)).toMatch(/Compacting now/);
  });
  it("stays off in incognito and no-log chats", () => {
    expect(compactShown({ ...facts, mode: "incognito" })).toBe(false);
    expect(compactShown({ ...facts, mode: "ephemeral" })).toBe(false);
  });
});

describe("the hand-off on a Gemini chat", () => {
  it("reads the fill and offers the hand-off, as on Claude and ChatGPT", () => {
    expect(handsOffOn("gemini")).toBe(true);
    expect(engineCaps("gemini").handOff).toBe(true);
    expect(handsOffOn("provider")).toBe(false);
  });
});
