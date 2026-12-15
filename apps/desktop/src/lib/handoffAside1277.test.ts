import { describe, expect, it } from "vitest";
import { Marked } from "marked";
import { handoffTag, plainHandoffs } from "./handoffTag";
import logicSource from "./assistantMessage/logic.svelte.ts?raw";
import railSource from "./rightRail/logic.svelte.ts?raw";
import railView from "./RightRail.svelte?raw";
import railClassic from "./RightRailClassic.svelte?raw";
import composerSource from "./Composer.svelte?raw";
import { compactLine, compactMark } from "./autoCompact";
import { WARM_WRAP_RETIRED } from "./warmWrap";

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
  it("draws no Hand-off line row in either rail look; the row is Compaction, none in an aside", () => {
    for (const v of [railView, railClassic]) {
      expect(v).not.toContain("<span>Hand-off line</span>");
      expect(v).toContain("<span>Compaction</span>");
    }
    expect(railSource).toMatch(/compactRow = \$derived\(!aside && ccShown \?/);
    expect(railSource).toMatch(/compactTick = \$derived\(!aside && ccShown \?/);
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
    expect(composerSource).toMatch(/const warmAct = \$derived\(\s*!WARM_WRAP_RETIRED &&/);
  });
});
