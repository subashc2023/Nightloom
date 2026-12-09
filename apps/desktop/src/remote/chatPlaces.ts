/**
 * Item 1239 (the Mac's item 065, "drafts and scroll position are per chat",
 * and 495, "every view keeps its state"): each chat's reading place on the
 * phone. Switching to another chat and back lands where he was reading — the
 * first row still in view at its offset (`ScrollPlace`, the reload's own
 * record) — or at the end when he was at the end, as the Mac's transcript
 * keeps a pinned chat at its foot. Kept on the phone across reloads, newest
 * first, capped.
 */
import type { ScrollPlace } from "./schemeReload";

export const CHAT_PLACES_KEY = "nightloom.remote.chatPlaces";
/** How many chats' places are kept (the oldest drops off). */
export const CHAT_PLACES_CAP = 40;

export type ChatPlaces = [string, ScrollPlace][];

function valid(p: unknown): p is ScrollPlace {
  if (!p || typeof p !== "object") return false;
  const o = p as Record<string, unknown>;
  if (o.atEnd === true) return true;
  return o.atEnd === false && Number.isInteger(o.row) && typeof o.offset === "number" && Number.isFinite(o.offset);
}

/** The kept places, newest first; anything unreadable is dropped. */
export function readChatPlaces(raw: string | null): ChatPlaces {
  if (!raw) return [];
  try {
    const v: unknown = JSON.parse(raw);
    if (!Array.isArray(v)) return [];
    return v.filter((e): e is [string, ScrollPlace] => Array.isArray(e) && typeof e[0] === "string" && valid(e[1])).slice(0, CHAT_PLACES_CAP);
  } catch {
    return [];
  }
}

/** `chat`'s place set to `place`, moved to the front, the list capped. */
export function withChatPlace(list: ChatPlaces, chat: string, place: ScrollPlace): ChatPlaces {
  return [[chat, place] as [string, ScrollPlace], ...list.filter(([c]) => c !== chat)].slice(0, CHAT_PLACES_CAP);
}

export function chatPlaceOf(list: ChatPlaces, chat: string): ScrollPlace | null {
  return list.find(([c]) => c === chat)?.[1] ?? null;
}

export function loadChatPlaces(): ChatPlaces {
  try {
    return readChatPlaces(localStorage.getItem(CHAT_PLACES_KEY));
  } catch {
    return [];
  }
}

export function saveChatPlaces(list: ChatPlaces): void {
  try {
    localStorage.setItem(CHAT_PLACES_KEY, JSON.stringify(list));
  } catch {
    // full or blocked: the place is kept for this page's life only
  }
}
