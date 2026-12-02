// Item 1084: a message sent mid-reply eases up from its waiting dim when the turn takes it.
import { describe, expect, it } from "vitest";
import { BRIGHTEN_MS, LEFT_FOR_MS, brighten, noteLeft, peekLeft, takeLeft } from "./midBrighten";
import bubbleSrc from "./MidTurnBubble.svelte?raw";

describe("midBrighten", () => {
  it("a waiting bubble's leaving is taken once by the delivered one with the same words", () => {
    noteLeft("Let's  still\ndo it", 1000);
    expect(peekLeft("Let's still do it", 1100)).toBe(true);
    expect(takeLeft("Let's still do it", 1100)).toBe(true);
    expect(takeLeft("Let's still do it", 1200)).toBe(false);
  });
  it("expires: a cancel or an edit leaves a note nothing takes", () => {
    noteLeft("gone", 0);
    expect(takeLeft("gone", LEFT_FOR_MS + 1)).toBe(false);
  });
  it("other words are not it", () => {
    noteLeft("one", 0);
    expect(takeLeft("two", 10)).toBe(false);
  });
  it("animates from the waiting dim to full, small and short", () => {
    let got: { k: Keyframe[]; o: KeyframeAnimationOptions } | null = null;
    const el = { animate: (k: Keyframe[], o: KeyframeAnimationOptions) => ((got = { k, o }), null) } as unknown as HTMLElement;
    brighten(el);
    expect(got!.k[0]).toMatchObject({ opacity: 0.55 });
    expect(got!.k[1]).toMatchObject({ opacity: 1 });
    expect(got!.o.duration).toBe(BRIGHTEN_MS);
    expect(BRIGHTEN_MS).toBeLessThanOrEqual(500);
  });
  it("is wired: the waiting bubble notes on leaving, the delivered one brightens when no Send now flight lands", () => {
    expect(bubbleSrc).toMatch(/if \(pending && row\) noteLeft\(row\.text\)/);
    expect(bubbleSrc).toMatch(/brighten\(bubble\)/);
  });
});
