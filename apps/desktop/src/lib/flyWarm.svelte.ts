/**
 * Item 1063b: the window's glue for "Keep chats warm from the away server while this Mac is closed" —
 * the status read from Rust when Settings opens, replaced whenever the backend says it changed
 * (`fly-warm`), and the switch. Words are in `flyWarm.ts`.
 */
import { listen } from "@tauri-apps/api/event";
import * as api from "./api";

export const flyWarm = $state<{ status: api.FlyWarmStatus | null }>({ status: null });

let listening = false;

export async function loadFlyWarm(): Promise<void> {
  if (!listening) {
    listening = true;
    void listen<api.FlyWarmStatus>("fly-warm", (e) => {
      if (e.payload) flyWarm.status = e.payload;
    }).catch(() => {
      listening = false;
    });
  }
  try {
    flyWarm.status = await api.flyWarmStatus();
  } catch {
    // An older backend: the switch stays unknown and disabled.
  }
}

/** Set the switch; resolves to the refusal's words, or null. */
export async function setFlyWarm(on: boolean): Promise<string | null> {
  try {
    flyWarm.status = await api.flyWarmSet(on);
    return null;
  } catch (e) {
    return String(e);
  }
}
