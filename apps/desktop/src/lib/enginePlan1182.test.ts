// Item 1182: ChatGPT's and Gemini's plans in the new-chat dial, the gauge card, the pace and the Schedule menu —
// each window by its own length (blocker 2464), never Claude's 5 h and week.
import { describe, expect, it } from "vitest";
import {
  codexChip,
  codexRailRows,
  engineDials,
  enginePaceLine,
  enginePlan,
  handWindow,
  planResetFor,
  resetAdjective,
} from "./codexPlan";
import type { CodexPlan } from "./api";
import type { WindowPace } from "./types";
import { isOtherLimited, kindText, readScheduled, writeScheduled, type Scheduled } from "./schedule";
import { readings, type ReadingsInput } from "./newChatPage";
import { leftWords, windowElapsed, windowTip } from "./dialMotion";

const NOW = Date.parse("2026-12-05T17:00:00Z");
const DAY = 86_400_000;

function pace(p: Partial<WindowPace>): WindowPace {
  return {
    window: "month",
    pct: 1,
    at_ms: NOW,
    resets_at_ms: null,
    ready: true,
    at80_ms: null,
    at100_ms: null,
    end_pct: 12,
    horizon_hours: 24,
    backtest: { checks: 12, err_pts: 2, linear_err_pts: 4 } as WindowPace["backtest"],
    readings: 40,
    history_hours: 200,
    ...p,
  };
}

// ChatGPT's free plan: one 30-day window (measured 2026-12-04).
const chatgpt: CodexPlan = {
  windows: [{ label: "30 days", minutes: 43200, used_percent: 1, resets_at: new Date(NOW + 20 * DAY).toISOString(), pace: pace({}) }],
  plan: "free",
  limit_reached: false,
  sampled_at_ms: NOW,
};
// Gemini's Google AI Pro plan: one weekly window, 9% (measured 2026-12-05 9:14 AM).
const gemini: CodexPlan = {
  windows: [{ label: "week", minutes: 10080, used_percent: 9, resets_at: new Date(NOW + 6 * DAY).toISOString(), pace: pace({ window: "seven_day", ready: false, backtest: { checks: 3 } as WindowPace["backtest"] }) }],
  plan: "Google AI Pro",
  limit_reached: false,
  sampled_at_ms: NOW,
};

describe("1182: whose plan", () => {
  it("the chat's engine picks its own plan; Claude and no reading pick none", () => {
    const plans = { codexPlan: chatgpt, geminiPlan: gemini };
    expect(enginePlan("codex", plans)?.name).toBe("ChatGPT");
    expect(enginePlan("gemini", plans)?.name).toBe("Gemini");
    expect(enginePlan("claude-code", plans)).toBeNull();
    expect(enginePlan("gemini", { codexPlan: chatgpt, geminiPlan: null })).toBeNull();
  });
});

describe("1182: pace in a few words, numbers first", () => {
  it("ready: the 80% line and the end, or the figure at the reset", () => {
    expect(enginePaceLine(pace({ at80_ms: NOW + 2 * DAY, at100_ms: NOW + 3 * DAY }), NOW)).toMatch(/^80% at \w{3} .* · empty at \w{3} /);
    expect(enginePaceLine(pace({}), NOW)).toBe("~12% at reset");
    expect(enginePaceLine(pace({ pct: 85 }), NOW)).toBe("past 80% · ~12% at reset");
  });
  it("still learning says how far, and no pace says nothing", () => {
    expect(enginePaceLine(gemini.windows[0].pace, NOW)).toBe("learning pace (3 of 10)");
    expect(enginePaceLine(null, NOW)).toBeNull();
  });
});

describe("1182: chip, rail and gauge card", () => {
  it("Gemini's chip names Gemini and leads its second line with the pace", () => {
    const c = codexChip(gemini, NOW, "Gemini")!;
    expect(c.figure).toBe("9%");
    expect(c.mark).toBe("wk");
    const [one, two] = c.tip.split("\n");
    expect(one).toMatch(/^Gemini week 9% · resets /);
    expect(two).toMatch(/^learning pace \(3 of 10\) · Google AI Pro plan/);
    expect(c.label).toBe("Gemini week window 9%");
  });
  it("ChatGPT's rail row carries its pace", () => {
    expect(codexRailRows(chatgpt, NOW)[0].pace).toBe("~12% at reset");
  });
  it("the gauge card's dials are named by their own length", () => {
    const d = engineDials(enginePlan("codex", { codexPlan: chatgpt }), NOW);
    expect(d.names?.five).toBe("30 d");
    expect(d.five?.pct).toBe(1);
    expect(d.five?.proj).toBe(12);
    expect(d.week).toBeNull();
    const two: CodexPlan = {
      ...chatgpt,
      windows: [
        { label: "5 hours", minutes: 300, used_percent: 30, resets_at: null },
        { label: "week", minutes: 10080, used_percent: 70, resets_at: null },
      ],
    };
    const d2 = engineDials(enginePlan("codex", { codexPlan: two }), NOW);
    expect([d2.names?.five, d2.names?.week]).toEqual(["5 h", "Week"]);
    expect(engineDials(null, NOW)).toEqual({ five: null, week: null });
  });
});

describe("1182: the new-chat dial", () => {
  const base: ReadingsInput = {
    engine: "codex",
    provider: "",
    connected: true,
    connecting: false,
    subscription: null,
    cliVersion: null,
    model: null,
    limit: null,
    windowName: null,
    windowFrom: null,
    project: null,
    notes: 0,
    vault: 0,
    chats: 0,
    plan: null,
    nightshift: null,
  } as ReadingsInput;
  it("ChatGPT's plan reads by its own length, the pace under it", () => {
    const r = readings({
      ...base,
      enginePlan: { name: "ChatGPT", limit: false, windows: [{ label: "30 days", mark: "30d", pct: 1, resets: "Dec 25 9:00 AM", pace: "~12% at reset" }] },
    }).find((x) => x.key === "plan")!;
    expect(r.label).toBe("ChatGPT plan");
    expect(r.short).toBe("1% 30d");
    expect(r.value).toBe("30 days 1%");
    expect(r.sub).toBe("~12% at reset");
    expect(r.title).toBe("30 days resets Dec 25 9:00 AM\n~12% at reset");
  });
  it("a used-up plan reads limit and warns", () => {
    const r = readings({
      ...base,
      enginePlan: { name: "Gemini", limit: true, windows: [{ label: "week", mark: "wk", pct: 100, resets: "Fri 8:55 AM", pace: null }] },
    }).find((x) => x.key === "plan")!;
    expect(r.short).toBe("limit");
    expect(r.sub).toBe("limit reached · resets Fri 8:55 AM");
    expect(r.warn).toBe(true);
  });
  it("no reading: no plan read-out (never Claude's figures)", () => {
    expect(readings({ ...base, enginePlan: null }).some((x) => x.key === "plan")).toBe(false);
  });
  it("the slow hand runs over the window's own length, its hover naming it", () => {
    const h = handWindow(enginePlan("codex", { codexPlan: chatgpt }))!;
    expect(h.windowMs).toBe(30 * DAY);
    expect(h.name).toBe("ChatGPT 30-day window");
    // Ten days into thirty: a third of the way round.
    expect(windowElapsed(h.resetsAt, NOW, h.windowMs)).toBeCloseTo(1 / 3, 5);
    expect(windowTip(h.used, h.resetsAt, NOW, "Dec 25 9:00 AM", h.name)).toMatch(/^ChatGPT 30-day window: 1% used · resets Dec 25 9:00 AM \(in 20 days\)/);
    expect(leftWords(6 * DAY + 3 * 3_600_000)).toBe("6 days 3 h");
    // Claude's own hand is unchanged.
    expect(windowTip(40, new Date(NOW + 3_600_000).toISOString(), NOW, "10:00 AM")).toMatch(/^5-hour window: 40% used/);
  });
});

describe("1182: Send later at that plan's reset", () => {
  it("names the reset by its window's length", () => {
    expect(resetAdjective("30 days")).toBe("30-day");
    expect(resetAdjective("5 hours")).toBe("5-hour");
    expect(resetAdjective("week")).toBe("weekly");
    expect(planResetFor(enginePlan("gemini", { codexPlan: null, geminiPlan: gemini }), "five_hour")?.plan).toEqual({ engine: "gemini", name: "Gemini weekly reset" });
    expect(planResetFor(enginePlan("codex", { codexPlan: chatgpt }), "seven_day")?.plan.name).toBe("ChatGPT 30-day reset");
    expect(planResetFor(null, "five_hour")).toBeNull();
  });
  it("a plan_reset keeps its plan through the store and says it on the chip", () => {
    const s: Scheduled = {
      key: "c1",
      text: "hi",
      kind: "plan_reset",
      at: NOW + DAY,
      state: "waiting",
      firstTryAt: null,
      nextTryAt: null,
      note: null,
      persist: true,
      plan: { engine: "codex", name: "ChatGPT 30-day reset" },
    };
    const back = readScheduled(writeScheduled({ c1: s }), NOW).c1;
    expect(back.kind).toBe("plan_reset");
    expect(back.plan).toEqual({ engine: "codex", name: "ChatGPT 30-day reset" });
    expect(kindText(back.kind, back.plan)).toBe("ChatGPT 30-day reset");
    // A plan_reset that lost its plan reads as a set time, never as Claude's reset.
    const raw = JSON.parse(writeScheduled({ c1: s }));
    delete raw.c1.plan;
    expect(readScheduled(JSON.stringify(raw), NOW).c1.kind).toBe("time");
  });
  it("still limited: full and its reset ahead; a passed reset is not", () => {
    const full = { limit_reached: true, windows: [{ used_percent: 100, resets_at: new Date(NOW + DAY).toISOString() }] };
    expect(isOtherLimited(full, NOW)).toBe(true);
    expect(isOtherLimited({ ...full, windows: [{ used_percent: 100, resets_at: new Date(NOW - 1).toISOString() }] }, NOW)).toBe(false);
    expect(isOtherLimited({ ...full, limit_reached: false }, NOW)).toBe(false);
    expect(isOtherLimited(null, NOW)).toBe(false);
  });
});
