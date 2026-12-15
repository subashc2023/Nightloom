import { describe, expect, it } from "vitest";
import { Marked } from "marked";
import { handoffTag, plainHandoffs } from "./handoffTag";
import logicSource from "./assistantMessage/logic.svelte.ts?raw";
import railSource from "./rightRail/logic.svelte.ts?raw";
import { compactLine, compactMark } from "./autoCompact";
import { WARM_WRAP_RETIRED, warmWrapActLive } from "./warmWrap";

// Item 1277: an aside never hands off — a `<handoff>` block a model writes
// in an aside is drawn as plain text, never the "Next chat's prompt" card.
const md = new Marked();
md.use(handoffTag);
const card = (s: string) => (md.parse(s) as string).includes("handoff-card");

describe("plainHandoffs (item 1277)", () => {
  it("turns a tagged block into its plain text, so no card is drawn", () => {
    const reply = "Not building it in this chat.\n\n<handoff>\nGoal: build the thing.\nRead HANDOFF.md first.\n</handoff>\n";
    expect(card(reply)).toBe(true);
    const plain = plainHandoffs(reply);
    expect(card(plain)).toBe(false);
    expect(plain).not.toContain("<handoff>");
    expect(plain).toContain("Goal: build the thing.");
    expect(plain).toContain("Not building it in this chat.");
  });
  it("turns item 583's fenced fallback under a hand-off heading into text too", () => {
    const reply = "## Hand-off prompt\n\n```\nGoal: carry on.\n```\n";
    expect(card(reply)).toBe(true);
    const plain = plainHandoffs(reply);
    expect(card(plain)).toBe(false);
    expect(plain).toContain("Goal: carry on.");
  });
  it("leaves a reply with no hand-off as it was", () => {
    const reply = "Plain answer.\n\n```js\nx()\n```\n";
    expect(plainHandoffs(reply)).toBe(reply);
  });
  it("is what a reply drawn in an aside goes through", () => {
    expect(logicSource).toMatch(/runFrom\?\.aside \? plainHandoffs\(/);
  });
});

// Item 1277's check: an aside past 300k gets no hand-off text, row or card; a main chat past its mark gets no
// automatic notice or wrap-up, and its dial row is the compaction state.
describe("no hand-off by itself, past 300k (item 1277)", () => {
  it("draws no Hand-off line row in either rail look; the row is Compaction, a pinned aside's too (item 1265g)", () => {
    // The rail views' markup is not read as text (item 980); the row's value is the logic's, below.
    expect(railSource).toMatch(/rowShown = \$derived\(aside \? asideCompacts\(aside\) : ccShown\)/);
    expect(railSource).toMatch(/compactRow = \$derived\(rowShown \?/);
    expect(railSource).toMatch(/compactTick = \$derived\(rowShown \?/);
    expect(railSource).not.toContain("handoffMark(");
  });
  it("words the compaction state", () => {
    expect(compactLine(false, 175_000, true)).toBe("over 175k, when cold");
    expect(compactLine(true, 175_000, true)).toBe("never (this chat)");
    expect(compactLine(false, 175_000, false)).toBe("off in Settings");
    expect(compactLine(false, "never", true)).toBe("on Compact only");
    expect(compactMark(false, 200_000, true, 1_000_000)).toBe(0.2);
    expect(compactMark(true, 200_000, true, 1_000_000)).toBeNull();
    expect(compactMark(false, "never", true, 1_000_000)).toBeNull();
  });
  it("sends and offers no warm wrap-up", () => {
    expect(WARM_WRAP_RETIRED).toBe(true);
    // A big, idle chat inside the lead of its cache's end: the old rule offered; retired, it is null.
    const facts = { mode: "offer" as const, minTokens: 150_000, context: 300_000, warmUntil: 1_000_000, now: 1_000_000 - 60_000, keeping: false, busy: false, handingOff: false, never: false, away: false };
    expect(warmWrapActLive(facts, false)).toBe("offer");
    expect(warmWrapActLive(facts)).toBeNull();
    expect(warmWrapActLive({ ...facts, mode: "do", away: true })).toBeNull();
  });
});
