// Moving a chat to the other company's model (item 1120): a linked new
// chat seeded with a hand-off brief — his approved default. The flow, with
// the app behind an interface so it is tested here; `crossSwitch.svelte.ts`
// binds it to the window.
//
// The chat being left is asked for the brief in one turn of its own engine
// (the same words on Claude and on ChatGPT, `briefPrompt`); the reply's
// `<handoff>` block is the brief, drawn as the hand-off card every wrapped
// chat has. The new chat is the continued-chat machinery's (`continue_session`:
// each chat names the other), on the other engine, and the brief is its
// first message. The old chat is kept as it is. The half-typed draft goes to
// the new chat's box. With no brief — the turn failed, was stopped, or
// wrote no block — the new chat starts from the last exchange, quoted, and
// says so.

import type { Engine } from "./catalog";
import { COMPANY_LABEL, companyOf } from "./engineCaps";
import { briefPrompt, fallbackBrief } from "./pickerGroups";

export interface CrossDeps {
  busy(): boolean;
  /** The open chat's id; null on a New chat. */
  chat(): string | null;
  /** The brief already in the chat's last reply (a wrapped chat), or null. */
  briefInLastReply(): string | null;
  /** The last thing he said and the last reply, for the fallback. */
  lastExchange(): { user: string | null; reply: string | null };
  connected(): boolean;
  /** Send one turn in the open chat; resolves at its end. */
  send(text: string): Promise<void>;
  /** The last send failed or was stopped. */
  sendFailed(): boolean;
  /** Open the linked new chat; its id. Throws what the call threw. */
  openLinked(from: string): Promise<string>;
  /** Put the new chat on `to` / `model` and connect; true once connected. */
  connectOn(chat: string, to: Engine, model: string): Promise<boolean>;
  draftText(chat: string): string;
  setDraftText(chat: string, text: string): void;
  /** The brief as the new chat's first message (the history pointer under it). */
  firstMessage(brief: string, from: string): string;
  toast(text: string): void;
}

export type CrossResult =
  | { ok: false; why: "busy" | "no-chat" | "left" | "open-failed" }
  | { ok: true; chat: string; brief: "written" | "reused" | "fallback"; sent: boolean };

export const BUSY_LINE = "A reply is running. Switch when it ends.";

let running = false;
/** A switch is in flight (its brief turn, or the new chat's connect). */
export function crossing(): boolean {
  return running;
}

export async function runLinked(d: CrossDeps, to: Engine, model: string): Promise<CrossResult> {
  if (running || d.busy()) {
    d.toast(BUSY_LINE);
    return { ok: false, why: "busy" };
  }
  const from = d.chat();
  if (!from) return { ok: false, why: "no-chat" };
  const who = COMPANY_LABEL[companyOf(to)];
  running = true;
  try {
    // The exchange before the brief is asked for: what the fallback quotes.
    const before = d.lastExchange();
    let brief = d.briefInLastReply();
    let how: "written" | "reused" | "fallback" = brief ? "reused" : "fallback";
    if (!brief && d.connected()) {
      d.toast(`Asking this chat for a brief, then opening the ${who} chat`);
      await d.send(briefPrompt(to));
      if (d.chat() !== from) {
        d.toast(`You left the chat, so it was not moved to ${who}. Pick the model again to move it.`);
        return { ok: false, why: "left" };
      }
      if (!d.sendFailed()) {
        brief = d.briefInLastReply();
        if (brief) how = "written";
      }
    }
    const first = d.firstMessage(brief ?? fallbackBrief(before.user, before.reply), from);
    const draft = d.draftText(from);
    let opened: string;
    try {
      opened = await d.openLinked(from);
    } catch (e) {
      d.toast(String(e));
      return { ok: false, why: "open-failed" };
    }
    // The half-typed draft follows him to the new chat; never lost.
    if (draft) {
      d.setDraftText(opened, draft);
      d.setDraftText(from, "");
    }
    const up = await d.connectOn(opened, to, model);
    let sent = false;
    if (up && !d.busy()) {
      await d.send(first);
      sent = !d.sendFailed();
    }
    if (!sent) {
      // The brief is never lost either: it waits in the new chat's box,
      // above the draft.
      const box = d.draftText(opened);
      if (!box.includes(first)) d.setDraftText(opened, box ? `${first}\n\n${box}` : first);
      d.toast(`${who} did not take the brief. It is in the new chat's box; send it when ${who} is connected.`);
    }
    if (how === "fallback") d.toast("No brief could be written, so the new chat starts from the last exchange, quoted");
    return { ok: true, chat: opened, brief: how, sent };
  } finally {
    running = false;
  }
}
