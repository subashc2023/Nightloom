import { describe, expect, it } from "vitest";
import { JOB_ENGINES, engineLine, jobEngine } from "./jobs";

// Item 1177: the job card names a job's engine off Claude, and the picker offers the three.
describe("a job's engine on its card (item 1177)", () => {
  it("reads absent or unknown as Claude, and says nothing then", () => {
    expect(jobEngine({})).toBe("claude");
    expect(jobEngine({ engine: "nonsense" })).toBe("claude");
    expect(engineLine({ id: "j", engine: null })).toBeNull();
  });
  it("names ChatGPT and Gemini, and Home's scan says it reads no mail there", () => {
    expect(engineLine({ id: "j", engine: "codex" })).toBe("Runs on ChatGPT, on the Mac");
    expect(engineLine({ id: "j", engine: "gemini" })).toBe("Runs on Gemini, on the Mac");
    expect(engineLine({ id: "home-morning-scan", engine: "gemini" })).toBe(
      "Runs on Gemini, on the Mac — no mail or calendar (they need Claude)",
    );
  });
  it("offers the three engines by the names he reads", () => {
    expect(JOB_ENGINES.map((e) => e.label)).toEqual(["Claude", "ChatGPT", "Gemini"]);
  });
});
