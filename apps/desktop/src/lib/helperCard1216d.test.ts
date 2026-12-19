// Item 1216d review: a write helper's card offers no Always (the app takes it as once), on the Mac and the phone.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { helperNote, helperOf } from "./helperCard";
import { phoneCardExtras } from "../remote/client";

describe("a write helper's card", () => {
  it("is known by the app's helper id, and names its engine", () => {
    expect(helperOf({ id: "helper:r-1:toolu_1", input: { helper: "chatgpt", command: "ls" } })).toBe("ChatGPT");
    expect(helperOf({ id: "helper:r-1:t", input: { helper: "openrouter" } })).toBe("OpenRouter");
    expect(helperOf({ id: "helper:r-1:t", input: {} })).toBe("A helper");
    // The model's own input cannot make a card a helper's: only the app's id does.
    expect(helperOf({ id: "toolu_9", input: { helper: "gemini" } })).toBeNull();
    expect(helperOf({ id: "call_1" })).toBeNull();
    expect(helperNote("Gemini")).toContain("A Gemini helper asks for this — this one call, once.");
  });

  it("offers no Always on the phone; other cards keep theirs", () => {
    expect(phoneCardExtras({ id: "helper:r-1:t", input: { helper: "gemini" } }).always).toBe(false);
    expect(phoneCardExtras({ id: "helper:r-1:t", input: { helper: "gemini" } }).later).toBe(true);
    expect(phoneCardExtras({ id: "toolu_1", input: {} }).always).toBe(true);
    expect(phoneCardExtras({}).always).toBe(true);
  });

  it("offers no Always on the Mac card", () => {
    const src = readFileSync(new URL("./ApprovalPrompt.svelte", import.meta.url), "utf8");
    expect(src).toContain("!sends && !helper && !oneRead");
    expect(src).toContain("{#if !sends && !helper}");
    expect(src).toContain("data-card-helper");
  });
});
