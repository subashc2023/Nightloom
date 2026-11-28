// Item 1034b: a chat's unread mark for the places a row is not drawn by the sidebar (the tab strip, the keep-warm
// list). The rule is `marks.ts` `isUnread`; the marks are item 771's persisted `opened` (leftBehind.svelte.ts).
import { app, chatSelected, liveChats } from "../state.svelte";
import { leftBehind } from "../leftBehind.svelte";
import { isUnread, unreadTip } from "./marks";

/** The chat's reply is newer than when he last had it in front of him; never the chat in front or a running one. */
export function chatUnread(session: string | null | undefined): { on: boolean; hint: string } {
  if (!session) return { on: false, hint: "" };
  const meta = app.sessions.find((s) => s.id === session);
  if (!meta) return { on: false, hint: "" };
  const m = leftBehind.store.marks[session];
  const running = liveChats().some((l) => l.session === session);
  return {
    on: isUnread(meta.last_reply, m?.opened, leftBehind.store.since, chatSelected(session), running),
    hint: unreadTip(meta.last_reply),
  };
}
