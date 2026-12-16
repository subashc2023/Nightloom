import { describe, expect, it } from "vitest";
import { RESUME_MARGIN_MS, limitPauseFrom, limitSentence, pauseLabel, resetLabel, resumeDelayMs, resumeMessage, untilReset } from "./limit";

// Item 611b: the reset reads 12-hour AM/PM whatever the locale (was "02:05 PM" / "14:05").
describe("resetLabel (item 611b)", () => {
  const now = new Date(2026, 10, 11, 9, 0).getTime();
  it("is 12-hour today and carries the date on another day", () => {
    expect(resetLabel({ resetsAtMs: new Date(2026, 10, 11, 14, 5).getTime() }, now)).toBe("2:05 PM");
    expect(resetLabel({ resetsAtMs: new Date(2026, 10, 12, 0, 5).getTime() }, now)).toMatch(/ 12:05 AM$/);
    expect(resetLabel({ resetsAtMs: null }, now)).toBe("later");
  });
});

// A turn paused by the usage limit (nightshift backlog 164, pass 1): the
// mark, the reset, the one Resume that never runs into an exhausted
// window, and what it sends.
describe("the limit pause (backlog 164)", () => {
  const now = Date.parse("2026-09-18T02:31:35Z");
  const resets = 1789714200; // 06:50Z, the CLI's figure from his chat
  const res = {
    limit: { resets_at: resets, window: "five_hour", text: "You've hit your session limit · resets 11:50pm (America/Los_Angeles)", subagents: ["toolu_01Lg"] },
  };

  it("reads the pause off the turn's result, and nothing off an ordinary end", () => {
    const p = limitPauseFrom(res, "chat1", now)!;
    expect(p.session).toBe("chat1");
    expect(p.resetsAtMs).toBe(resets * 1000);
    expect(p.window).toBe("five_hour");
    expect(p.subagents).toEqual(["toolu_01Lg"]);
    expect(limitPauseFrom({ limit: null }, "chat1", now)).toBeNull();
  });

  it("waits for the reset plus the margin, and not at all after it", () => {
    const p = limitPauseFrom(res, null, now)!;
    expect(resumeDelayMs(p, now)).toBe(resets * 1000 + RESUME_MARGIN_MS - now);
    expect(resumeDelayMs(p, resets * 1000 + RESUME_MARGIN_MS)).toBe(0);
    expect(resumeDelayMs(p, resets * 1000 + RESUME_MARGIN_MS + 1)).toBe(0);
    expect(resumeDelayMs({ resetsAtMs: null }, now)).toBe(0);
  });

  it("marks the turn paused, not failed, and says when", () => {
    const p = limitPauseFrom(res, null, now)!;
    expect(pauseLabel(p, now)).toMatch(/^paused by the 5-hour limit · continues at /);
    expect(pauseLabel(p, resets * 1000 + RESUME_MARGIN_MS)).toBe("paused by the 5-hour limit · the window has reset");
    expect(pauseLabel({ resetsAtMs: null, window: null }, now)).toBe("paused by the usage limit · continues at later");
  });

  it("names the subagents that died and says to resume, not relaunch", () => {
    // A result from before pass 2 (no `agents`): named by the spawning call.
    const one = resumeMessage({ subagents: ["toolu_01Lg"] });
    expect(one).toContain("One subagent stopped on the limit before returning: the one spawned by `toolu_01Lg`.");
    expect(one).toContain("Resume it with SendMessage to its agent id");
    const two = resumeMessage({ subagents: ["a", "b"] });
    expect(two).toContain("2 subagents stopped on the limit before returning: the one spawned by `a`, the one spawned by `b`.");
    expect(resumeMessage({ subagents: [] })).not.toContain("subagent");
  });

  // Pass 2 (2026-10-09): the agent id SendMessage takes, from the stream's
  // `task_started`, and a child no line of its own named.
  it("names each stopped child by its agent id, and matches serve.rs word for word", () => {
    const agents = [
      { tool_use_id: "toolu_a", agent_id: "a1", description: "law scan", status: "running" },
      { tool_use_id: "toolu_b", agent_id: "", description: "", status: "" },
    ];
    const p = limitPauseFrom({ limit: { ...res.limit, subagents: ["toolu_a"], agents } }, "chat1", now)!;
    expect(p.agents).toEqual(agents);
    // The same sentence `serve.rs`'s `the_resume_message_is_limit_ts_word_for_word` pins.
    expect(resumeMessage(p)).toContain(
      " 2 subagents stopped on the limit before returning: `a1` (law scan; spawned by `toolu_a`), the one spawned by `toolu_b`. Resume each with SendMessage to its agent id",
    );
    expect(resumeMessage({ subagents: [], agents: [agents[0]] })).toContain(
      " One subagent stopped on the limit before returning: `a1` (law scan; spawned by `toolu_a`). Resume it with",
    );
  });
});

describe("the card's sentence and countdown (item 1294)", () => {
  const resetsAtMs = new Date(2026, 11, 15, 3, 10).getTime();
  const text = "You've hit your 5-hour limit · resets 3:10am (America/Los_Angeles)";
  it("keeps the CLI's sentence until the reset, then says when it reset instead of quoting a passed time", () => {
    expect(limitSentence({ resetsAtMs, window: "five_hour", text }, resetsAtMs - 60_000)).toBe(text);
    expect(limitSentence({ resetsAtMs, window: "five_hour", text }, resetsAtMs + RESUME_MARGIN_MS + 11 * 3600_000)).toBe("The window reset at 3:10 AM.");
    expect(limitSentence({ resetsAtMs: null, window: null, text }, resetsAtMs + 3600_000)).toBe(text);
    expect(limitSentence({ resetsAtMs, window: "asked", text: "x" }, resetsAtMs + 3600_000)).toBe("x");
  });
  it("counts down to the reset", () => {
    expect(untilReset({ resetsAtMs }, resetsAtMs - (3600 + 47 * 60 + 12) * 1000)).toBe("1:47:12");
    expect(untilReset({ resetsAtMs }, resetsAtMs - 245_000)).toBe("4:05");
    expect(untilReset({ resetsAtMs }, resetsAtMs)).toBe("");
    expect(untilReset({ resetsAtMs: null }, resetsAtMs)).toBe("");
  });
});
