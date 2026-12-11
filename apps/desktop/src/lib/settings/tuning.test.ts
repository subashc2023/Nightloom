// Settings → Tuning (item 1246): the words, the refusals, and that every
// field is rendered and bound in the Subscription pane.
import { describe, expect, it } from "vitest";
import modalSrc from "../SettingsModal.svelte?raw";
import type { Tuning } from "../api";
import { changed, defaultWords, kWords, pricesWords, shown, tuningSummary, withField } from "./tuning";
import { matchingControls } from "./subscriptionPane";

const D: Tuning = {
  opus_floor: 175_000,
  fable_floor: 125_000,
  sonnet_never: true,
  openrouter_cap_usd: 2.5,
  openrouter_max_turns: 40,
  openrouter_model: "z-ai/glm-5.3",
};

describe("a typed value", () => {
  it("saves the floors in tokens from k", () => {
    expect(withField(D, "opus_floor", "150")).toEqual({ values: { ...D, opus_floor: 150_000 } });
    expect(withField(D, "fable_floor", " 90.5 ")).toEqual({ values: { ...D, fable_floor: 90_500 } });
  });

  it("refuses a bad value in words, and says it was not saved", () => {
    const bad: [keyof Tuning, string][] = [
      ["opus_floor", "0"],
      ["opus_floor", "-5"],
      ["opus_floor", ""],
      ["fable_floor", "abc"],
      ["opus_floor", "1001"],
      ["openrouter_cap_usd", "0.05"],
      ["openrouter_cap_usd", "-1"],
      ["openrouter_cap_usd", "250"],
      ["openrouter_cap_usd", "25.01"],
      ["openrouter_cap_usd", ""],
      ["openrouter_max_turns", "0"],
      ["openrouter_max_turns", "201"],
      ["openrouter_max_turns", "4.5"],
      ["openrouter_model", ""],
      ["openrouter_model", "glm 5"],
      ["openrouter_model", "glm5"],
    ];
    for (const [f, raw] of bad) {
      const r = withField(D, f, raw);
      expect("error" in r, `${f}=${raw}`).toBe(true);
      if ("error" in r) expect(r.error).toMatch(/not saved|nothing was saved/);
    }
  });

  it("takes the edges of each range", () => {
    expect(withField(D, "openrouter_cap_usd", "$25")).toEqual({ values: { ...D, openrouter_cap_usd: 25 } });
    expect(withField(D, "openrouter_cap_usd", "$0.10")).toEqual({ values: { ...D, openrouter_cap_usd: 0.1 } });
    expect(withField(D, "openrouter_max_turns", "1")).toEqual({ values: { ...D, openrouter_max_turns: 1 } });
    expect(withField(D, "openrouter_max_turns", "200")).toEqual({ values: { ...D, openrouter_max_turns: 200 } });
    expect(withField(D, "sonnet_never", "false")).toEqual({ values: { ...D, sonnet_never: false } });
    expect(withField(D, "openrouter_model", " x-ai/grok-5 ")).toEqual({ values: { ...D, openrouter_model: "x-ai/grok-5" } });
  });
});

describe("the words", () => {
  it("shows each value as its box does, the default beside it", () => {
    expect(shown("opus_floor", D)).toBe("175");
    expect(shown("openrouter_cap_usd", D)).toBe("2.50");
    expect(defaultWords("opus_floor", D)).toBe("default 175k");
    expect(defaultWords("openrouter_cap_usd", D)).toBe("default $2.50");
    expect(defaultWords("sonnet_never", D)).toBe("default never");
    expect(kWords(172_500)).toBe("172.5k");
  });

  it("makes Reset live only for his own value", () => {
    expect(changed("opus_floor", D, D)).toBe(false);
    expect(changed("opus_floor", { ...D, opus_floor: 1 }, D)).toBe(true);
    expect(changed("openrouter_cap_usd", { ...D, openrouter_cap_usd: 2.5000000001 }, D)).toBe(false);
  });

  it("summarises the group on its folded header", () => {
    expect(tuningSummary(null)).toBe("not read yet");
    expect(tuningSummary(D)).toBe("floors 175k / 125k · Sonnet never · OpenRouter $2.50, 40 turns");
  });

  it("says how fresh the fetched prices are", () => {
    const now = 1_000_000_000;
    expect(pricesWords(null, now)).toBe("not fetched yet · built-in prices");
    expect(pricesWords({ fetched_ms: now - 3 * 3_600_000, rows: 474, error: null }, now)).toBe("474 models · fetched 3 h ago");
    expect(pricesWords({ fetched_ms: now - 30_000, rows: 2, error: null }, now)).toBe("2 models · fetched just now");
  });
});

describe("the Tuning group in Settings", () => {
  const pane = (() => {
    const a = modalSrc.indexOf('fold="subscription/tuning"');
    const b = modalSrc.indexOf("</SettingsGroup>", a);
    return modalSrc.slice(a, b);
  })();

  it("binds every field to a save and a Reset", () => {
    for (const f of ["opus_floor", "fable_floor", "sonnet_never", "openrouter_cap_usd", "openrouter_max_turns", "openrouter_model"]) {
      expect(pane, f).toContain(`saveTuning("${f}", e.currentTarget`);
      expect(pane, f).toContain(`tuneFoot("${f}")`);
      expect(pane, f).toContain(`tuneErr("${f}")`);
    }
    expect(modalSrc).toContain("onclick={() => void resetTuningField(field)}>Reset</button");
    expect(pane).toContain("onclick={() => void refreshPrices()}");
  });

  it("is found by the words he would type", () => {
    expect(matchingControls("tuning", "floor").map((c) => c.id)).toEqual(["tuning-opus", "tuning-fable", "tuning-sonnet"]);
    expect(matchingControls("tuning", "openrouter cap").map((c) => c.id)).toEqual(["tuning-cap"]);
    expect(matchingControls("tuning", "tuning").length).toBe(7);
  });
});
