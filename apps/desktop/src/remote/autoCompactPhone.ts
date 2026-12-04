/**
 * Item 1063: the phone's half of automatic compaction — "Never auto-compact this chat", read and set
 * through the chat's `act` route (op `auto_compact_never`, handled by the Mac's `remoteHandlers.ts`).
 * Its own file so the phone page (`Remote.svelte`, rebuilt by another wave) changes by a few lines only.
 */
import type { ChatAction, ActReply } from "./client";
import type { ChatFloor } from "../lib/autoCompact";

/** The one call this needs from a phone client. */
export interface Acts {
  act(chat: string, action: ChatAction, project?: string | null): Promise<ActReply>;
}

/** The op that reads (no `never`) or sets the chat's choice. */
export function neverAction(never?: boolean): ChatAction {
  return never === undefined ? { op: "auto_compact_never" } : { op: "auto_compact_never", never };
}

/** The reply's note → the choice: "never…" is on; anything else (an older Mac included) is off. */
export function neverOf(reply: { note?: string } | null | undefined): boolean {
  return reply?.note?.split(" ")[0] === "never";
}

/** The floor the note carries ("auto 150000" → 150000; "auto never" → "never", a Sonnet chat, 1064), or null when it carries none. */
export function floorOf(reply: { note?: string } | null | undefined): ChatFloor {
  const w = reply?.note?.split(" ")[1];
  if (w === "never") return "never";
  const n = Number(w);
  return Number.isFinite(n) && n > 0 ? n : null;
}

/** The Mac's Settings switch the note carries ("auto 150000 off" → false); true when it says nothing
 *  (on, or an older Mac that never sends it — vet 2026-12-02, row 17 iii). */
export function settingsOnOf(reply: { note?: string } | null | undefined): boolean {
  return reply?.note?.split(" ")[2] !== "off";
}

/** Read the chat's choice, the floor and the Settings switch; null when the host cannot say (an older Mac, offline). */
export async function readNever(
  via: Acts | null | undefined,
  chat: string,
  project: string | null,
): Promise<{ never: boolean; floor: ChatFloor; on: boolean } | null> {
  if (!via) return null;
  try {
    const r = await via.act(chat, neverAction(), project);
    return { never: neverOf(r), floor: floorOf(r), on: settingsOnOf(r) };
  } catch {
    return null;
  }
}

/** Set it; the host's answer, or throws its sentence. */
export async function setNeverOn(via: Acts, chat: string, project: string | null, never: boolean): Promise<boolean> {
  return neverOf(await via.act(chat, neverAction(never), project));
}
