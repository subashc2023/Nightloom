// The picker's picks, bound to the window (item 1120): what a row of the
// "Claude" or "ChatGPT" group does in the open chat. The decision is
// `pickerGroups.pickKind`; the linked-chat flow is `crossSwitch.ts`.

import { app, addToast, send, openContinuation, historyFrom, turnWasStopped } from "./state.svelte";
import { applyDraft, chatChoice, saveChatChoices, useEngine } from "./state/connection.svelte";
import { switchCodexModel, switchGeminiModel, switchModel } from "./state/menu.svelte";
import { applyChoice, choiceOf, type ChatChoice } from "./chatChoice";
import type { Engine } from "./catalog";
import { extractStartPrompt, firstMessage, lastReplyText, withHistory } from "./handoff.svelte";
import { readDraft, setDraftText } from "./drafts.svelte";
import { CONNECT_DEADLINE_MS } from "./deadline";
import { isHome } from "./home";
import { offReason } from "./engineCaps";
import { pickKind } from "./pickerGroups";
import { runLinked, type CrossDeps, type CrossResult } from "./crossSwitch";
import { liveFlags } from "./state.svelte";
import { refreshCodex } from "./codexState.svelte";

/** Settings, on the Accounts pane (the sibling build's; id `"accounts"`). */
export function openAccounts(): void {
  app.settingsOpenOn = "accounts";
  app.showSettings = true;
  // What he does there changes the group: read it again on the next open.
  void refreshCodex(true);
}

/** Whether the open chat has anything said in it. */
export function chatHasMessages(): boolean {
  return app.events.some((e) => e.event === "user_message");
}

function lastUserText(): string | null {
  const live = liveFlags(app.events);
  for (let i = app.events.length - 1; i >= 0; i--) {
    const e = app.events[i];
    if (live[i] && e.event === "user_message") return e.text;
  }
  return null;
}

/** Wait for the connect a pick started (or one it was held behind). */
async function connectedOn(chat: string, to: Engine): Promise<boolean> {
  const until = Date.now() + CONNECT_DEADLINE_MS + 5_000;
  for (;;) {
    const up = !app.connecting && !app.applyPending && app.connection?.engine === to && app.activeSessionId === chat;
    if (up) return true;
    if (app.activeSessionId !== chat) return false;
    if (!app.connecting && !app.applyPending && app.connectError) return false;
    if (Date.now() > until) return false;
    await new Promise((r) => setTimeout(r, 100));
  }
}

function withModel(base: ChatChoice, to: Engine, model: string): ChatChoice {
  if (to === "codex") return { ...base, engine: to, codexModel: model };
  if (to === "gemini") return { ...base, engine: to, geminiModel: model };
  if (to === "claude-code") return { ...base, engine: to, agentModel: model };
  return { ...base, engine: to, model };
}

const deps: CrossDeps = {
  busy: () => app.busy || app.connecting,
  chat: () => app.activeSessionId,
  briefInLastReply: () => extractStartPrompt(lastReplyText(app.events)),
  lastExchange: () => ({ user: lastUserText(), reply: lastReplyText(app.events) || null }),
  connected: () => !!app.connection,
  send: async (text) => {
    app.error = null;
    await send(text);
  },
  sendFailed: () => !!app.error || turnWasStopped(),
  openLinked: (from) => openContinuation(from, true),
  connectOn: async (chat, to, model) => {
    // The new chat's choice, recorded before anything reads the default for
    // it (`restoreChatChoice`), then put on the rail and connected. As
    // `useEngine`: the other engine's connection is not this one's.
    const choice = withModel(choiceOf(app.draft), to, model);
    chatChoice.choices.chats[chat] = { ...choice };
    chatChoice.choices.default = { ...choice };
    chatChoice.shownFor = chat;
    saveChatChoices();
    applyChoice(app.draft, choice);
    if (app.connection?.engine !== to) {
      app.connection = null;
      app.agentTurn = null;
      app.agentInit = null;
      app.suggestion = null;
    }
    await applyDraft();
    return connectedOn(chat, to);
  },
  draftText: (chat) => readDraft(chat).text,
  setDraftText,
  firstMessage: (brief, from) => withHistory(firstMessage("", brief), historyFrom(from)),
  toast: addToast,
};

/**
 * A row of the picker was pressed: `model` on `to`. Same company → the
 * chat's model changes, as before. Another engine in an empty chat → the
 * engine switches. The other company's model in a chat with messages → the
 * linked new chat with a brief.
 */
export async function pickModelOn(to: Engine, model: string): Promise<CrossResult | null> {
  const from = app.draft.engine;
  if ((to === "codex" || to === "gemini") && isHome(app.project)) {
    addToast(offReason(to, "home")!);
    return null;
  }
  const kind = pickKind({ from, to, hasMessages: chatHasMessages() });
  if (kind === "same") {
    if (to === "codex") await switchCodexModel(model);
    else if (to === "gemini") await switchGeminiModel(model);
    else if (to === "claude-code") await switchModel(model);
    return null;
  }
  if (kind === "engine") {
    if (app.busy || app.connecting) {
      addToast("A reply is running. Switch when it ends.");
      return null;
    }
    if (to === "codex") app.draft.codexModel = model;
    else if (to === "gemini") app.draft.geminiModel = model;
    else if (to === "claude-code") app.draft.agentModel = model;
    await useEngine(to);
    return null;
  }
  return runLinked(deps, to, model);
}
