import { describe, expect, it } from "vitest";
import { formEngine, formRunsNote, readJobDraft, writeJobDraft } from "./jobs";

// Item 1177g: the phone's job form picks the engine its runs use and sends it.
describe("the phone form's engine (item 1177g)", () => {
  it("starts on the engine of the chat it is opened from, else Claude", () => {
    expect(formEngine("codex")).toBe("codex");
    expect(formEngine("gemini")).toBe("gemini");
    expect(formEngine("claude-code")).toBe("claude");
    expect(formEngine(null)).toBe("claude");
  });
  it("says where and on which plan its runs go", () => {
    expect(formRunsNote("claude", "the Mac", null)).toContain("weekly limit");
    const g = formRunsNote("gemini", "the Mac", "Nightloom");
    expect(g).toContain("runs on Gemini, on the Mac while Nightloom is open, in its own chat in Nightloom");
    expect(g).toContain("your Gemini plan");
    expect(formRunsNote("codex", "Away", null)).toContain("ChatGPT");
  });
  it("keeps the pick in the form's draft, and drops a word it does not know", () => {
    const m = new Map<string, string>();
    const store = { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) };
    writeJobDraft({ every: "every morning", text: "check", title: "", engine: "codex" }, store);
    expect(readJobDraft(store)?.engine).toBe("codex");
    m.set([...m.keys()][0], JSON.stringify({ every: "x", text: "y", title: "", engine: "nonsense" }));
    expect(readJobDraft(store)?.engine).toBeUndefined();
  });
});
