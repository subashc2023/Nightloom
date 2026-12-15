// Settings → Tuning (nightshift item 1246): the pure half — reading what he
// typed into a value, the words that refuse a bad one, the default beside
// each field, and the folded header's summary. Rust (`tuning.rs`) checks
// again and is the authority; these words match its.
//
// His words: "make it like a setting or something built into the app so
// that like you can change it easily without having to retrigger a whole
// ass build".
import type { PriceStatus, Tuning } from "../api";

export type TuningField = keyof Tuning;

/** The floors are typed in k tokens and kept in tokens. */
export const FLOOR_MAX_K = 1000;
export const CAP_MIN_USD = 0.1;
/** Real money: a slip like 250 for 2.50 is refused (the same bound as Rust). */
export const CAP_MAX_USD = 25;
/** The batch tool's cap per output file (item 1278): the same bounds as Rust. */
export const BATCH_CAP_MIN_USD = 0.1;
export const BATCH_CAP_MAX_USD = 100;
export const TURNS_MIN = 1;
export const TURNS_MAX = 200;

/** "175k" for 175000. */
export function kWords(tokens: number): string {
  return `${Math.round(tokens / 100) / 10}k`.replace(/\.0k$/, "k");
}

/** "$2.50". */
export function usdWords(usd: number): string {
  return `$${usd.toFixed(2)}`;
}

/** The value as the field shows it (k tokens for a floor). */
export function shown(field: TuningField, t: Tuning): string {
  const v = t[field];
  if (field === "opus_floor" || field === "fable_floor") return String(Math.round((v as number) / 100) / 10);
  if (field === "openrouter_cap_usd" || field === "batch_cap_usd") return (v as number).toFixed(2);
  return String(v);
}

/** "default 175k" and so on, beside each field. */
export function defaultWords(field: TuningField, d: Tuning): string {
  switch (field) {
    case "opus_floor":
    case "fable_floor":
      return `default ${kWords(d[field])}`;
    case "sonnet_never":
      return `default ${d.sonnet_never ? "never" : "by the Opus floor"}`;
    case "openrouter_cap_usd":
      return `default ${usdWords(d.openrouter_cap_usd)}`;
    case "openrouter_max_turns":
      return `default ${d.openrouter_max_turns}`;
    case "openrouter_model":
      return `default ${d.openrouter_model}`;
    case "batch_cap_usd":
      return `default ${usdWords(d.batch_cap_usd)}`;
  }
}

/** Whether the field holds his own value, not the default (Reset is live). */
export function changed(field: TuningField, t: Tuning, d: Tuning): boolean {
  if (field === "openrouter_cap_usd" || field === "batch_cap_usd") return Math.abs(t[field] - d[field]) > 1e-9;
  return t[field] !== d[field];
}

const FLOOR_NAME: Record<string, string> = { opus_floor: "The Opus floor", fable_floor: "The Fable floor" };

/**
 * `t` with `field` set from what he typed, or the words that refuse it (and
 * nothing is saved). A checkbox passes "true" / "false".
 */
export function withField(t: Tuning, field: TuningField, raw: string): { values: Tuning } | { error: string } {
  const text = raw.trim();
  switch (field) {
    case "opus_floor":
    case "fable_floor": {
      const k = Number(text);
      if (text === "" || !Number.isFinite(k) || k <= 0) return { error: `${FLOOR_NAME[field]} must be more than 0 tokens; it was not saved.` };
      if (k > FLOOR_MAX_K) return { error: `${FLOOR_NAME[field]} can be at most 1,000k tokens (no window is bigger); it was not saved.` };
      return { values: { ...t, [field]: Math.round(k * 1000) } };
    }
    case "sonnet_never":
      return { values: { ...t, sonnet_never: text === "true" } };
    case "openrouter_cap_usd": {
      const usd = Number(text.replace(/^\$/, ""));
      if (text === "" || !Number.isFinite(usd) || usd < CAP_MIN_USD - 1e-9 || usd > CAP_MAX_USD + 1e-9) {
        return { error: `The OpenRouter cap must be ${usdWords(CAP_MIN_USD)} to ${usdWords(CAP_MAX_USD)}; ${Number.isFinite(usd) && text !== "" ? usdWords(usd) : "that"} was not saved.` };
      }
      return { values: { ...t, openrouter_cap_usd: Math.round(usd * 100) / 100 } };
    }
    case "openrouter_max_turns": {
      const n = Number(text);
      if (text === "" || !Number.isInteger(n) || n < TURNS_MIN || n > TURNS_MAX) {
        return { error: `The turn limit must be ${TURNS_MIN} to ${TURNS_MAX}; ${text || "that"} was not saved.` };
      }
      return { values: { ...t, openrouter_max_turns: n } };
    }
    case "openrouter_model": {
      if (!text) return { error: "The OpenRouter model cannot be empty; nothing was saved." };
      if (/\s/.test(text) || !text.includes("/")) return { error: `“${text}” is not an OpenRouter model id (they look like z-ai/glm-5.3); nothing was saved.` };
      return { values: { ...t, openrouter_model: text } };
    }
    case "batch_cap_usd": {
      const usd = Number(text.replace(/^\$/, ""));
      if (text === "" || !Number.isFinite(usd) || usd < BATCH_CAP_MIN_USD - 1e-9 || usd > BATCH_CAP_MAX_USD + 1e-9) {
        return { error: `The batch cap must be ${usdWords(BATCH_CAP_MIN_USD)} to ${usdWords(BATCH_CAP_MAX_USD)}; ${Number.isFinite(usd) && text !== "" ? usdWords(usd) : "that"} was not saved.` };
      }
      return { values: { ...t, batch_cap_usd: Math.round(usd * 100) / 100 } };
    }
  }
}

/** When the prices were fetched, in words ("3 h ago", "not yet"). */
export function pricesWords(p: PriceStatus | null, now: number): string {
  if (!p || p.fetched_ms == null || p.rows === 0) return "not fetched yet · built-in prices";
  const min = Math.max(0, Math.floor((now - p.fetched_ms) / 60_000));
  const ago = min < 1 ? "just now" : min < 60 ? `${min} min ago` : min < 48 * 60 ? `${Math.round(min / 60)} h ago` : `${Math.round(min / 1440)} days ago`;
  return `${p.rows} models · fetched ${ago}`;
}

/** The folded header: what each value is now. */
export function tuningSummary(t: Tuning | null): string {
  if (!t) return "not read yet";
  const sonnet = t.sonnet_never ? "Sonnet never" : "Sonnet by Opus's";
  return `floors ${kWords(t.opus_floor)} / ${kWords(t.fable_floor)} · ${sonnet} · OpenRouter ${usdWords(t.openrouter_cap_usd)}, ${t.openrouter_max_turns} turns`;
}
