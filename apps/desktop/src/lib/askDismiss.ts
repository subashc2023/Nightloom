/**
 * Item 1032 (his words: "an x in the top right … if i dont wanna answer it but ima be in the chat for a while
 * and dont wana see it every time"): a turn-end question card (TurnAsk) dismissed without an answer — the pure
 * part. `askDismiss.svelte.ts` holds the dismissals.
 *
 * A dismissal is per chat and names the question it hid (by its words: a later, different question shows).
 * It lasts until his next message in that chat, which carries a short block **at its end** telling the model
 * the question was dismissed, not answered (blocker 2379) — the way item 775's aside note rides the next
 * message, past the cached prefix. The bubble reads the block back out (`splitDismissNote`), so it is never
 * drawn as his words.
 */
import { questionHead } from "./asideNotes";

/** One dismissed question: its words and options, the reply it ended (event index), and when. */
export interface DismissedAsk {
  question: string;
  options: string[];
  index: number;
  at: number;
}

export const ASK_DISMISS_OPEN = "<nightloom-ask-dismissed>";
export const ASK_DISMISS_CLOSE = "</nightloom-ask-dismissed>";
export const ASK_DISMISS_KEY = "nightloom.askDismissed";

/** Item 1054: the key an aside's dismissal is kept under, beside the chats' ids — its chat first, so a private
 *  chat's aside is kept for the window only, as the chat's own is (`chatOfDismissKey`). */
export const ASIDE_ASK_PREFIX = "aside:";
export function asideAskKey(owner: string | null, a: { uid?: string; id: number }): string {
  return `${ASIDE_ASK_PREFIX}${owner ?? ""}|${a.uid ?? `w${a.id}`}`;
}

/** The chat a dismissal key belongs to: the key itself for a chat, the aside's chat for an aside's. */
export function chatOfDismissKey(key: string): string {
  return key.startsWith(ASIDE_ASK_PREFIX) ? key.slice(ASIDE_ASK_PREFIX.length).split("|")[0]! : key;
}

/** Whether `rec` hides the question `ask`. */
export function hides(rec: DismissedAsk | null | undefined, ask: { question: string } | null | undefined): boolean {
  return !!rec && !!ask && rec.question === ask.question;
}

/** The block his next message ends with. */
export function dismissNoteText(rec: Pick<DismissedAsk, "question">): string {
  return [
    ASK_DISMISS_OPEN,
    `Nightloom note: the user dismissed your last question ("${questionHead(rec.question)}") without answering it.`,
    "This message is not an answer to it; do not ask it again unless it becomes necessary.",
    ASK_DISMISS_CLOSE,
  ].join("\n");
}

const BLOCK = new RegExp(`(?:\\n\\n)?${ASK_DISMISS_OPEN}\\n([\\s\\S]*?)\\n${ASK_DISMISS_CLOSE}\\s*$`);
const QUOTED = /question \("(.*)"\) without answering/;

/** His words and the dismissed question the block names (null: no block). */
export function splitDismissNote(text: string): { text: string; block: string; question: string | null } {
  const m = BLOCK.exec(text);
  if (!m) return { text, block: "", question: null };
  const q = QUOTED.exec(m[1]!);
  return { text: text.slice(0, m.index), block: text.slice(m.index).replace(/^\n\n/, ""), question: q ? q[1]! : "" };
}

function clean(v: unknown): DismissedAsk | null {
  if (v === null || typeof v !== "object") return null;
  const x = v as Record<string, unknown>;
  if (typeof x.question !== "string" || x.question === "") return null;
  return {
    question: x.question,
    options: Array.isArray(x.options) ? x.options.filter((o): o is string => typeof o === "string") : [],
    index: typeof x.index === "number" && Number.isFinite(x.index) ? x.index : -1,
    at: typeof x.at === "number" && Number.isFinite(x.at) ? x.at : 0,
  };
}

/** The dismissals read back from the store, by chat; a store it cannot read is none, never a crash. */
export function loadDismissed(storage: Pick<Storage, "getItem">): Record<string, DismissedAsk> {
  const out: Record<string, DismissedAsk> = {};
  try {
    const raw = storage.getItem(ASK_DISMISS_KEY);
    if (!raw) return out;
    const v = JSON.parse(raw) as unknown;
    if (v === null || typeof v !== "object" || Array.isArray(v)) return out;
    for (const [chat, rec] of Object.entries(v as Record<string, unknown>)) {
      const c = clean(rec);
      if (c) out[chat] = c;
    }
  } catch {
    // nothing kept
  }
  return out;
}

/** Write the dismissals, the chats `skip` names left out (private chats: the window only). */
export function saveDismissed(
  all: Record<string, DismissedAsk>,
  storage: Pick<Storage, "setItem" | "removeItem">,
  skip: (chat: string) => boolean = () => false,
): void {
  try {
    const kept: Record<string, DismissedAsk> = {};
    for (const [chat, rec] of Object.entries(all)) if (!skip(chat)) kept[chat] = rec;
    if (Object.keys(kept).length === 0) storage.removeItem(ASK_DISMISS_KEY);
    else storage.setItem(ASK_DISMISS_KEY, JSON.stringify(kept));
  } catch {
    // Full or refused: kept in memory for the window.
  }
}
