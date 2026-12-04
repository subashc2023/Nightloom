/*
 * Item 1170 ("a notification saying nightloom finished responding even tho
 * im literally in the app and on the page that the msg was sent"): the page
 * tells every paired host which chat it is showing on a visible, focused
 * screen, and the hosts send no push for that chat while it does
 * (`POST /api/push/viewing`, `push::Push::viewing` on the host).
 *
 * Said again every VIEW_BEAT_MS while shown (the host forgets a word older
 * than 40 s, so a phone that froze before saying "no longer" stops muting
 * soon), and "no longer" at once when the page hides, blurs or leaves the
 * chat — sent with `keepalive`, so it goes out even as iOS suspends the page.
 */

/** How often a shown chat is said again; under the host's 40 s. */
export const VIEW_BEAT_MS = 15000;

/** The chat he is looking at, or null: a chat on screen (not Home), the page visible and focused. */
export function viewedChat(f: { chat: string | null; home: boolean; visible: boolean; focused: boolean }): string | null {
  return f.chat && !f.home && f.visible && f.focused ? f.chat : null;
}

/** One host's `POST /api/push/viewing`. */
export type ViewSay = (chat: string, on: boolean) => void;

/** A host's viewing call over its token (never in a URL). Best effort: an
 *  older host (404), a host with no push (501) or an unreachable one is
 *  simply not told. */
export function viewSay(c: { token: string; base: string }): ViewSay {
  return (chat, on) => {
    void fetch(`${c.base}/api/push/viewing`, {
      method: "POST",
      headers: { Authorization: `Bearer ${c.token}`, "Content-Type": "application/json" },
      body: JSON.stringify({ chat, on }),
      cache: "no-store",
      keepalive: true,
    }).catch(() => {});
  };
}

/** Holds what the hosts were last told: `set` with the chat on screen (or
 *  null) on every change; `beat` on the clock. */
export class ViewingTracker {
  private shown: string | null = null;
  constructor(private hosts: () => ViewSay[]) {}

  get current(): string | null {
    return this.shown;
  }

  set(next: string | null): void {
    if (next === this.shown) return;
    const was = this.shown;
    this.shown = next;
    for (const say of this.hosts()) {
      if (was) say(was, false);
      if (next) say(next, true);
    }
  }

  beat(): void {
    if (!this.shown) return;
    for (const say of this.hosts()) say(this.shown, true);
  }
}
