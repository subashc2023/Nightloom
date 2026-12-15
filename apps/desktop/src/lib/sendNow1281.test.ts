/*
 * Item 1281 (his "I literally click … send now … and then it just waits for ten more seconds"): a row Send now
 * hurried says what it waits on and for how long, never a bare "sending now".
 */
import { describe, expect, it } from "vitest";
import { nowHead, pendingHead } from "./pendingBubble.svelte";

describe("1281: Send now says what it waits on", () => {
  it("names the step being cut and the seconds since Send now", () => {
    expect(nowHead({ calls: ["Bash"], writing: false, secs: 40 }, 7)).toBe("sending now · cutting Bash · 7 s");
    expect(nowHead(null, 3)).toBe("sending now · Claude reads it next · 3 s");
    expect(nowHead(null, 0)).toBe("sending now · Claude reads it next");
  });
  it("the bubble's state line uses it", () => {
    expect(pendingHead("now", null, { calls: ["Bash", "Read"], writing: false, secs: 12 }, 4)).toBe("sending now · cutting Bash + Read · 4 s");
  });
});
