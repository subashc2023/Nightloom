// Item 1063b: Settings' "Keep chats warm from the away server while this Mac is closed" — its two-line
// sub-line for each state the backend reports, and its row in the pane's inventory. Logic only; no
// component source is read.
import { describe, expect, it } from "vitest";
import type { FlyWarmStatus } from "./api";
import { FLY_WARM_LABEL, FLY_WARM_NEEDS, flyWarmState, flyWarmSubline } from "./flyWarm";
import { CONTROLS, matchingControls } from "./settings/subscriptionPane";

const base: FlyWarmStatus = {
  on: true,
  server: "ok",
  why: null,
  stopped: null,
  server_cli: "2.1.334",
  mac_cli: "2.1.334",
  held: [],
  not_pinged: [],
  not_pinged_why: null,
  owed: 0,
  last_contact_ms: 1,
};

describe("the away keep-warm switch's sub-line", () => {
  it("is two short lines: what it needs, then the server's state", () => {
    const lines = flyWarmSubline(base).split("\n");
    expect(lines).toEqual([FLY_WARM_NEEDS, "On · the server holds no chats now"]);
    expect(FLY_WARM_NEEDS).toMatch(/off until the away server is deployed/i);
  });

  it("says each state in plain words", () => {
    expect(flyWarmState(null)).toBe("Reading…");
    expect(flyWarmState({ ...base, on: false, server: "off" })).toBe("Off · nothing is sent");
    expect(flyWarmState({ ...base, on: false, server: "off", owed: 2 })).toMatch(/letting the server's chats go/);
    expect(flyWarmState({ ...base, server: "no-server" })).toBe("No away server is set up");
    expect(flyWarmState({ ...base, server: "old" })).toBe("The away server is not deployed for it yet");
    expect(flyWarmState({ ...base, server: "unreachable" })).toMatch(/not answering · this Mac does not ping the chats it holds/);
    expect(flyWarmState({ ...base, server: "checking" })).toBe("Asking the away server…");
    expect(flyWarmState({ ...base, held: ["a"] })).toBe("On · the server holds 1 chat");
    expect(flyWarmState({ ...base, held: ["a", "b"] })).toBe("On · the server holds 2 chats");
  });

  it("names a stop after a miss, and a version mismatch", () => {
    expect(flyWarmState({ ...base, stopped: "a ping missed" })).toMatch(/^Stopped after a ping missed/);
    expect(flyWarmState({ ...base, server_cli: "2.1.333" })).toBe("Claude Code differs (Mac 2.1.334, server 2.1.333) · the server will not ping");
    // No server version known yet: no mismatch claimed.
    expect(flyWarmState({ ...base, server_cli: null, held: ["a"] })).toBe("On · the server holds 1 chat");
  });
});

describe("a kit the server will not ping (blocker 2437)", () => {
  it("is never counted as held, and shows apart with its reason in one line", () => {
    expect(flyWarmState({ ...base, not_pinged: ["b"], not_pinged_why: "a link leads outside" })).toBe(
      "On · 1 chat not pinged: a link leads outside",
    );
    const both = flyWarmState({ ...base, held: ["a"], not_pinged: ["b", "c"], not_pinged_why: "x".repeat(200) });
    expect(both.startsWith("On · the server holds 1 chat · 2 chats not pinged: ")).toBe(true);
    expect(both).not.toContain("\n");
    expect(both.length).toBeLessThan(140);
  });
});

describe("its row in Settings", () => {
  it("sits in the cache group, found by the words he would type", () => {
    const row = CONTROLS.find((c) => c.id === "cache-flywarm");
    expect(row?.group).toBe("cache");
    expect(row?.label).toBe(FLY_WARM_LABEL);
    expect(matchingControls("cache", "away server").map((c) => c.id)).toEqual(["cache-flywarm"]);
    expect(matchingControls("cache", "closed").map((c) => c.id)).toEqual(["cache-flywarm"]);
  });
});
