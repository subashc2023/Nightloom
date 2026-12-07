import { beforeEach, describe, expect, it } from "vitest";
import { asideDraftKey } from "./asides";
import { app, switchAside } from "./state.svelte";
import type { Aside } from "./state.svelte";
import { answerAsideDiscard, minimizeAside, requestDismissAside } from "./state/asides.svelte";
import { readDraft, setDraftText } from "./drafts.svelte";
import cardSrc from "./AsideCard.svelte?raw";

/**
 * Item 1212 (his ask, 2026-12-06: "even in this smal lversion there hs be an x to kill it"): the minimized
 * aside line gets an × that does exactly what the card's × does — `requestDismissAside` — so a half-typed
 * draft asks Discard / Keep first (App.svelte's dialog) and nothing he typed is lost on Keep.
 */
const answered = (id: number): Aside => ({
  id,
  uid: `uid1212-${id}`,
  quote: { text: "the passage", role: "assistant", ordinal: 2 },
  draft: false,
  turns: [{ seq: 12120 + id, question: "random question outta curiosity", partial: "x", answer: "x", error: null, cancelled: false, cacheRead: 0 }],
  anchor: { turn: 3, block: 0, start: 12, end: 40, side: "below" },
});

describe("1212: the minimized line's ×", () => {
  beforeEach(() => {
    switchAside(null);
    app.activeSessionId = "c1212";
    app.asideDiscard = null;
  });

  it("the line carries an × beside it, wired to the card's own close", () => {
    const mini = cardSrc.slice(cardSrc.indexOf("{#if minimized}"), cardSrc.indexOf("{:else}", cardSrc.indexOf("{#if minimized}")));
    expect(mini).toMatch(/<button[\s\S]*?class="ns-btn ghost small aside-mini-x"[\s\S]*?onclick=\{\(\) => requestDismissAside\(aside\)\}>×<\/button/);
    // Outside the line's role=button, so it is its own control (and never starts a move: headDown skips buttons).
    expect(mini.indexOf("aside-mini-x")).toBeGreaterThan(mini.indexOf("</div>"));
    // Tooltip: two short lines.
    expect(mini).toMatch(/use:tip=\{asking \? "[^"\n]+\\n[^"\n]+" : "[^"\n]+\\n[^"\n]+"\}/);
  });

  it("no draft: the × closes the minimized aside", () => {
    app.asides = [answered(1)];
    const a = app.asides[0]!;
    minimizeAside(a);
    requestDismissAside(a);
    expect(app.asideDiscard).toBeNull();
    expect(app.asides.some((x) => x.uid === a.uid)).toBe(false);
  });

  it("a half-typed draft asks first; Keep keeps the aside and every letter", () => {
    app.asides = [answered(2)];
    const a = app.asides[0]!;
    const key = asideDraftKey(a);
    setDraftText(key, "a half-typed follow-up");
    minimizeAside(a);
    requestDismissAside(a);
    expect(app.asideDiscard).toBe(a);
    answerAsideDiscard(false);
    expect(app.asides.some((x) => x.uid === a.uid)).toBe(true);
    expect(readDraft(key).text).toBe("a half-typed follow-up");
    expect(a.minimized).toBe(true);
  });

  it("Discard closes it", () => {
    app.asides = [answered(3)];
    const a = app.asides[0]!;
    setDraftText(asideDraftKey(a), "words");
    minimizeAside(a);
    requestDismissAside(a);
    answerAsideDiscard(true);
    expect(app.asides.some((x) => x.uid === a.uid)).toBe(false);
  });
});
