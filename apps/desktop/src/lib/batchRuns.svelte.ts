/**
 * The batches chats started (nightshift item 1278b), kept current from app
 * start: the backend's registry read every few seconds while one runs (a
 * quarter minute otherwise, to see a new one). Each chat's and aside's
 * transcript shows its own rows (`BatchRunLine.svelte`), and a run's end
 * is told once — the Mac's banner and the phone's push, by
 * `notifyBatchEnd` — whether or not its chat is open, then marked told in
 * the registry so a relaunch does not tell it again.
 */
import * as api from "./api";
import { app } from "./state.svelte";
import { chatName, notifyBatchEnd } from "./notify";
import { batchBanner, owedNews, type BatchRun } from "./batchRun";

export const batches = $state<{ runs: BatchRun[]; now: number }>({ runs: [], now: Date.now() });

const FAST_MS = 4000;
const SLOW_MS = 15000;
let timer: ReturnType<typeof setTimeout> | null = null;
/** Ends being told now, so a poll during the call does not tell one twice. */
const telling = new Set<string>();

/** The chat's name and project for the banner, from the chats loaded. */
function placeOf(chat: string): { name: string; project: string | null } {
  const s = app.sessions.find((x) => x.id === chat);
  return s ? { name: chatName(s.title, s.first_user), project: app.project?.id ?? null } : { name: "A chat", project: null };
}

/** Tell each owed end once. */
export async function tellEnds(runs: readonly BatchRun[], now: number): Promise<void> {
  for (const r of owedNews(runs, now)) {
    if (telling.has(r.id)) continue;
    telling.add(r.id);
    try {
      const { name, project } = placeOf(r.chat);
      const b = batchBanner(r, name);
      await notifyBatchEnd({ ...b, chat: r.chat, name, project });
      await api.batchNotified(r.id);
    } catch {
      // Told or not, the next poll tries an untold one again.
    } finally {
      telling.delete(r.id);
    }
  }
}

/** One read of the registry. */
export async function refreshBatches(): Promise<void> {
  try {
    const runs = await api.batchRuns();
    batches.runs = runs;
    batches.now = Date.now();
    await tellEnds(runs, batches.now);
  } catch {
    // Outside the app (a test, a harness), or the registry unreadable: as it was.
  }
}

/** From app start: poll, faster while a run runs. Idempotent. */
export function startBatchWatch(): void {
  if (timer !== null) return;
  const loop = async () => {
    await refreshBatches();
    const fast = batches.runs.some((r) => r.state === "running");
    timer = setTimeout(() => void loop(), fast ? FAST_MS : SLOW_MS);
  };
  timer = setTimeout(() => void loop(), 0);
}

/** Stop a run (its rows in flight finish), then read again. `chat` (and an
 *  aside's key) is the line asking: the backend stops only its own (1278c). */
export async function stopBatch(id: string, chat: string, aside: string | null = null): Promise<void> {
  try {
    await api.batchStop(id, chat, aside);
  } finally {
    await refreshBatches();
  }
}
