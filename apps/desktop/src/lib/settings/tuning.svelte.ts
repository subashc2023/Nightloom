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
  /** Words when tuning.json exists but could not be read (his values are not in use). */
  fileError: string | null;
}>({ values: null, defaults: null, prices: null, errors: {}, refreshing: false, fileError: null });

// Saves go one after another, each built on the values the last one returned,
// so a second change never carries a stale copy of the first.
let queue: Promise<unknown> = Promise.resolve();
function serial<T>(job: () => Promise<T>): Promise<T> {
  const run = queue.then(job, job);
  queue = run.catch(() => undefined);
  return run;
}

function take(r: api.TuningReply): void {
  tuning.values = r.values;
  tuning.defaults = r.defaults;
  tuning.prices = r.prices;
  tuning.fileError = r.error ?? null;
}

export async function loadTuning(): Promise<void> {
  try {
    take(await api.tuningGet());
  } catch {
    // An older backend: the section says "not read yet" and its fields stay disabled.
  }
}

/** Save `field` from what he typed; the refusal's words, or null when saved. */
export function setTuningField(field: TuningField, raw: string): Promise<string | null> {
  return serial(() => saveField(field, raw));
}

async function saveField(field: TuningField, raw: string): Promise<string | null> {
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

/** Every value back to its default; rewrites a tuning.json that could not be read. */
export function resetAllTuning(): Promise<void> {
  return serial(async () => {
    if (!tuning.defaults) return;
    try {
      take(await api.tuningSet(tuning.defaults));
      tuning.errors = {};
      void loadAutoCompactDefault();
    } catch (e) {
      tuning.fileError = String(e);
    }
  });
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
