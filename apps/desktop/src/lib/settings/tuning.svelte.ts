// Settings → Tuning (nightshift item 1246): the window's glue. Reads his
// values from Rust, saves one field at a time, and keeps the refusal's
// words beside the field it refused. The pure rules are in `tuning.ts`.
import * as api from "../api";
import { loadAutoCompactDefault } from "../autoCompact.svelte";
import { shown, withField, type TuningField } from "./tuning";

export const tuning = $state<{
  values: api.Tuning | null;
  defaults: api.Tuning | null;
  prices: api.PriceStatus | null;
  /** The last refusal, by field; cleared by the next save of that field. */
  errors: Partial<Record<TuningField, string>>;
  refreshing: boolean;
}>({ values: null, defaults: null, prices: null, errors: {}, refreshing: false });

function take(r: api.TuningReply): void {
  tuning.values = r.values;
  tuning.defaults = r.defaults;
  tuning.prices = r.prices;
}

export async function loadTuning(): Promise<void> {
  try {
    take(await api.tuningGet());
  } catch {
    // An older backend: the section says "not read yet" and its fields stay disabled.
  }
}

/** Save `field` from what he typed; the refusal's words, or null when saved. */
export async function setTuningField(field: TuningField, raw: string): Promise<string | null> {
  if (!tuning.values) return "Tuning has not been read yet; nothing was saved.";
  const next = withField(tuning.values, field, raw);
  if ("error" in next) {
    tuning.errors = { ...tuning.errors, [field]: next.error };
    return next.error;
  }
  try {
    take(await api.tuningSet(next.values));
    const { [field]: _gone, ...rest } = tuning.errors;
    tuning.errors = rest;
    // The keep-warm group's auto-compact line names the floors.
    void loadAutoCompactDefault();
    return null;
  } catch (e) {
    const error = String(e);
    tuning.errors = { ...tuning.errors, [field]: error };
    return error;
  }
}

/** Back to the built-in value (the field leaves his file). */
export async function resetTuningField(field: TuningField): Promise<void> {
  if (!tuning.values || !tuning.defaults) return;
  await setTuningField(field, shown(field, tuning.defaults));
}

export async function refreshPrices(): Promise<void> {
  tuning.refreshing = true;
  try {
    take(await api.tuningRefreshPrices());
  } catch (e) {
    if (tuning.prices) tuning.prices = { ...tuning.prices, error: String(e) };
  } finally {
    tuning.refreshing = false;
  }
}
