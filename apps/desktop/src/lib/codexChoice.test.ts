import { beforeEach, describe, expect, it } from "vitest";
import { defaultDraft, loadLastConnection, readEngine, saveLastConnection } from "./catalog";
import { applyChoice, choiceOf, loadChoices, noteConnected, readChoice, sameChoice, saveChoices, wantedChoice, type ChatChoices } from "./chatChoice";

// Item 1120, usage pass group D: the `codex` engine in stored state. A
// stored `"codex"` was dropped as unknown before this item.

const disk = new Map<string, string>();
const storage = { getItem: (k: string) => disk.get(k) ?? null, setItem: (k: string, v: string) => void disk.set(k, v) };
beforeEach(() => {
  disk.clear();
  (globalThis as { localStorage?: unknown }).localStorage = storage;
});

describe("draft round-trip", () => {
  it("a draft on codex reads back on codex, with its model and effort", () => {
    saveLastConnection({ ...defaultDraft(), engine: "codex", codexModel: "gpt-5.5", codexEffort: "high" });
    const d = loadLastConnection();
    expect([d?.engine, d?.codexModel, d?.codexEffort]).toEqual(["codex", "gpt-5.5", "high"]);
  });
  it("a draft from before this item reads as before, the new fields empty", () => {
    const old = { ...defaultDraft(), engine: "claude-code" } as Record<string, unknown>;
    delete old.codexModel;
    delete old.codexEffort;
    disk.set("nightloom.last-connection", JSON.stringify(old));
    const d = loadLastConnection();
    expect([d?.engine, d?.codexModel, d?.codexEffort]).toEqual(["claude-code", "", ""]);
  });
  it("the engine is read strictly: a stray value is the provider engine, a non-string model is empty", () => {
    disk.set("nightloom.last-connection", JSON.stringify({ ...defaultDraft(), engine: "mistral", codexModel: 7 }));
    const d = loadLastConnection();
    expect([d?.engine, d?.codexModel]).toEqual(["provider", ""]);
    expect([readEngine("codex"), readEngine("claude-code"), readEngine("provider"), readEngine("Codex"), readEngine(null)]).toEqual(["codex", "claude-code", "provider", null, null]);
  });
  it("a fresh draft has the fields, empty", () => {
    expect([defaultDraft().codexModel, defaultDraft().codexEffort]).toEqual(["", ""]);
  });
});

describe("choice round-trip", () => {
  it("a codex choice is kept (it was dropped), its model with it", () => {
    expect(readChoice({ engine: "codex", provider: "anthropic", model: "", agentModel: "opus", codexModel: "gpt-5.5" })).toEqual({ engine: "codex", provider: "anthropic", model: "", agentModel: "opus", codexModel: "gpt-5.5" });
  });
  it("a choice stored before the field still reads, codexModel empty; an unknown engine is none", () => {
    expect(readChoice({ engine: "claude-code", provider: "anthropic", model: "", agentModel: "opus" })).toEqual({ engine: "claude-code", provider: "anthropic", model: "", agentModel: "opus" });
    expect(readChoice({ engine: "codex", provider: "", model: "", agentModel: "", codexModel: 3 })).toEqual({ engine: "codex", provider: "", model: "", agentModel: "" });
    // Item 1125: "gemini" is an engine now; a stray name is still none.
    expect(readChoice({ engine: "mistral", provider: "x", model: "", agentModel: "" })).toBeNull();
  });
  it("per-chat choices survive a save and a load, one chat on each company", () => {
    const choices: ChatChoices = { default: null, chats: {} };
    const d = { ...defaultDraft(), engine: "codex" as const, codexModel: "gpt-5.5" };
    noteConnected(choices, "chat-gpt", choiceOf(d));
    noteConnected(choices, "chat-claude", choiceOf({ ...defaultDraft(), agentModel: "opus" }));
    saveChoices(storage, choices);
    const back = loadChoices(storage);
    expect(wantedChoice(back, "chat-gpt")).toMatchObject({ engine: "codex", codexModel: "gpt-5.5" });
    expect(wantedChoice(back, "chat-claude")).toMatchObject({ engine: "claude-code", agentModel: "opus" });
  });
  it("two ChatGPT models are two choices; applying one puts its model on the draft", () => {
    const a = choiceOf({ ...defaultDraft(), engine: "codex", codexModel: "gpt-5.5" });
    const b = { ...a, codexModel: "gpt-5.5-codex" };
    expect(sameChoice(a, b)).toBe(false);
    expect(sameChoice(a, { ...a })).toBe(true);
    const d = defaultDraft();
    expect(applyChoice(d, b)).toBe(true);
    expect([d.engine, d.codexModel]).toEqual(["codex", "gpt-5.5-codex"]);
    expect(applyChoice(d, b)).toBe(false);
  });
});
