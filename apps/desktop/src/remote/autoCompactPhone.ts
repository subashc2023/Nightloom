/**
 * Item 1063: the phone's half of automatic compaction — "Never auto-compact this chat", read and set
 * through the chat's `act` route (op `auto_compact_never`, handled by the Mac's `remoteHandlers.ts`).
 * Its own file so the phone page (`Remote.svelte`, rebuilt by another wave) changes by a few lines only.
 */
import type { ChatAction, ActReply } from "./client";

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

/** The floor the note carries ("auto 150000" → 150000), or null when it carries none. */
export function floorOf(reply: { note?: string } | null | undefined): number | null {
  const n = Number(reply?.note?.split(" ")[1]);
  return Number.isFinite(n) && n > 0 ? n : null;
}

/** Read the chat's choice and the floor; null when the host cannot say (an older Mac, offline). */
export async function readNever(
  via: Acts | null | undefined,
  chat: string,
  project: string | null,
): Promise<{ never: boolean; floor: number | null } | null> {
  if (!via) return null;
  try {
    const r = await via.act(chat, neverAction(), project);
    return { never: neverOf(r), floor: floorOf(r) };
  } catch {
    return null;
  }
}

/** Set it; the host's answer, or throws its sentence. */
export async function setNeverOn(via: Acts, chat: string, project: string | null, never: boolean): Promise<boolean> {
  return neverOf(await via.act(chat, neverAction(never), project));
}
