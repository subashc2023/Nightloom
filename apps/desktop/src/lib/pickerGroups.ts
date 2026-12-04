// One model picker, grouped by account (item 1120).
//
// Wherever he picks a model for a chat the list has a "Claude" group
// (today's Claude Code rows) and a "ChatGPT" group (the Codex CLI's own
// model list). This file is the logic of the second group and of what a
// pick does; the components draw it. Pure, so it is tested here.

import type { Engine } from "./catalog";
import type { CodexModel, CodexStatus, GeminiModel, GeminiStatus } from "./types";
import { COMPANY_LABEL, companyOf, engineCaps, type Company } from "./engineCaps";

/** Where the Accounts pane is, as every hint names it. */
export const ACCOUNTS_HINT = "Settings → Accounts";

/** What the Codex CLI's state means for the picker. */
export type CodexState = "not-installed" | "signed-out" | "unreadable" | "ready";

/**
 * `status` is `codex_status`'s answer (null before it came); `models` the
 * list `codex_models` gave, cached by the backend. Models in hand mean
 * ready unless the status says outright that Codex is gone or signed out —
 * a cached list must not offer a model that cannot answer.
 */
export function codexStateOf(status: CodexStatus | null, models: readonly CodexModel[]): CodexState {
  if (status && !status.installed) return "not-installed";
  if (status && status.signed_in === false) return "signed-out";
  return models.length > 0 ? "ready" : "unreadable";
}

/** The one disabled row a group shows when it has no models to offer. */
export function codexStateLine(state: Exclude<CodexState, "ready">): string {
  return state === "not-installed"
    ? "Codex is not installed"
    : state === "signed-out"
      ? "ChatGPT is signed out"
      : "ChatGPT's models could not be read";
}

/** What a pick of a model on `to` does in a chat on `from`. */
export type PickKind =
  /** The chat's own engine: the model changes, as before this item. */
  | "same"
  /** Another engine, nothing said yet (or two engines that share
   *  Nightloom's log, as before): the engine switches in place. */
  | "engine"
  /** Another company's engine in a chat with messages: a linked new chat,
   *  seeded with a hand-off brief. */
  | "linked";

/**
 * Same company → the chat switches as today. The other company's model in
 * a chat that already has messages → a linked new chat (his approved
 * default): a Codex thread has none of a Claude chat's history, and the
 * other way round. The API engine and Claude Code keep today's in-place
 * engine switch between them.
 */
export function pickKind(a: { from: Engine; to: Engine; hasMessages: boolean }): PickKind {
  if (a.from === a.to) return "same";
  if (!a.hasMessages) return "engine";
  // Item 1125: Gemini is a company of its own too — its session has none of another engine's history.
  const own = (e: Engine) => e === "codex" || e === "gemini";
  return own(a.from) || own(a.to) ? "linked" : "engine";
}

/** The hint on a row whose pick starts a linked chat: said before it does. */
export function linkedHint(to: Engine): string {
  return `Starts a new chat on ${COMPANY_LABEL[companyOf(to)]} with a brief of this one`;
}

/** A row of the picker as the menus draw it. */
export interface GroupRow {
  id: string;
  label: string;
  /** The dim clause after the label. */
  detail?: string;
  /** The hover's text. */
  title?: string;
  on?: boolean;
  /** Visible, not pressable; `title` says why. */
  disabled?: boolean;
  /** The group's heading above this row. */
  group?: string;
  /** Opens Settings → Accounts instead of picking. */
  accounts?: boolean;
  /** The Codex model this row picks. */
  model?: string;
  kind?: PickKind;
}

export interface ChatgptGroupArgs {
  status: CodexStatus | null;
  models: readonly CodexModel[];
  /** The engine the chat is on, and its Codex model when that is `codex`. */
  engine: Engine;
  codexModel: string;
  hasMessages: boolean;
  /** A Home chat: Home runs on Claude (`CODEX_HOME` says why). */
  inHome: boolean;
  /** A turn or connect runs: a cross-company pick waits for it. */
  busy: boolean;
}

/** The name a Codex model goes by: its display name, else its id. */
export function codexModelLabel(models: readonly CodexModel[], id: string): string {
  if (!id.trim()) {
    const d = models.find((m) => m.is_default);
    return d ? d.display_name || d.id : "default";
  }
  const m = models.find((x) => x.id === id);
  return m ? m.display_name || m.id : id;
}

/** The "ChatGPT" group: its heading on the first row. */
export function chatgptGroup(a: ChatgptGroupArgs): GroupRow[] {
  const group = COMPANY_LABEL.chatgpt;
  const state = codexStateOf(a.status, a.models);
  if (state !== "ready") {
    return [
      {
        id: `codex:${state}`,
        group,
        label: codexStateLine(state),
        detail: ACCOUNTS_HINT,
        title: `${codexStateLine(state)}\nOpen ${ACCOUNTS_HINT}`,
        accounts: true,
      },
    ];
  }
  const home = a.inHome ? engineCaps("codex").home : true;
  const onCodex = a.engine === "codex";
  const cur = a.codexModel.trim();
  return a.models.map((m, i) => {
    const kind = pickKind({ from: a.engine, to: "codex", hasMessages: a.hasMessages });
    const on = onCodex && (cur === m.id || (cur === "" && m.is_default));
    const row: GroupRow = {
      id: `codex:${m.id}`,
      label: m.display_name || m.id,
      model: m.id,
      kind,
      on,
      ...(i === 0 ? { group } : {}),
    };
    const bits: string[] = [];
    if (m.is_default) bits.push("default");
    if (on) bits.push("current");
    if (home !== true) {
      row.disabled = true;
      row.title = home;
      bits.push(home);
    } else if (kind === "linked") {
      bits.push("new chat");
      row.title = a.busy ? `${linkedHint("codex")}\nA reply is running. Switch when it ends.` : linkedHint("codex");
      row.disabled = a.busy;
    } else if (kind === "engine") {
      row.title = "Switches this new chat to ChatGPT";
    }
    if (bits.length > 0) row.detail = `· ${bits.join(" · ")}`;
    return row;
  });
}

/**
 * What a Claude row says and does when the chat is on ChatGPT: its pick is
 * the other company's. Null on a Claude or API chat (the row is today's).
 */
export function claudeRowFrom(a: { engine: Engine; hasMessages: boolean; busy: boolean }): { kind: PickKind; detail: string; title: string; disabled: boolean } | null {
  if (a.engine !== "codex" && a.engine !== "gemini") return null;
  const kind = pickKind({ from: a.engine, to: "claude-code", hasMessages: a.hasMessages });
  if (kind === "linked") {
    return {
      kind,
      detail: "· new chat",
      title: a.busy ? `${linkedHint("claude-code")}\nA reply is running. Switch when it ends.` : linkedHint("claude-code"),
      disabled: a.busy,
    };
  }
  return { kind, detail: "", title: "Switches this new chat to Claude", disabled: false };
}

/** The effort rows of a Codex model: `default` first, then its own levels. */
export function codexEffortRows(models: readonly CodexModel[], model: string, cur: string): { id: string; label: string; detail?: string; on: boolean; effort: string }[] {
  const m = models.find((x) => x.id === model) ?? (model.trim() ? undefined : models.find((x) => x.is_default));
  const def = m?.default_effort ?? null;
  return [
    { id: "default", label: "default", detail: def ? `· ${def}, the model's own` : "the model's own", on: cur === "", effort: "" },
    ...(m?.efforts ?? []).map((e) => ({ id: e, label: e, on: cur === e, effort: e })),
  ];
}

/** The effort button's face on a ChatGPT chat. */
export function codexEffortLabel(models: readonly CodexModel[], model: string, cur: string): string {
  if (cur) return cur;
  const m = models.find((x) => x.id === model) ?? (model.trim() ? undefined : models.find((x) => x.is_default));
  return m?.default_effort ? `default · ${m.default_effort}` : "default";
}

/** ⌘K's rows on a ChatGPT chat: one per model. */
export function codexPaletteRows(models: readonly CodexModel[], cur: string): { id: string; label: string; hint: string; model: string; on: boolean }[] {
  return models.map((m, i) => {
    const on = cur === m.id || (cur.trim() === "" && m.is_default);
    return { id: `codex-model:${m.id}`, label: `Switch to ${m.display_name || m.id}`, hint: on ? "current" : i < 9 ? `model ${i + 1}` : "", model: m.id, on };
  });
}

/** The rail's third engine card: its line, and why it is off when it is. */
export function engineCard(a: { status: CodexStatus | null; models: readonly CodexModel[]; engine: Engine; hasMessages: boolean; inHome: boolean }): { line: string; disabled: string | null } {
  const state = codexStateOf(a.status, a.models);
  const line = "The signed-in codex CLI, billed to your ChatGPT plan. Its own loop, tools and history.";
  if (a.engine === "codex") return { line, disabled: null };
  if (state !== "ready") return { line, disabled: `${codexStateLine(state)}. ${ACCOUNTS_HINT}` };
  if (a.inHome) return { line, disabled: engineCaps("codex").home as string };
  if (a.hasMessages) return { line, disabled: "Pick a ChatGPT model from the model button: it starts a linked chat" };
  return { line, disabled: null };
}

/** The group a chat's engine belongs to, for a heading. */
export function groupOf(engine: Engine): Company {
  return companyOf(engine);
}

// ---- a turn's end, and a failed connect ----

/** `4:10 PM`, in his 12-hour form. */
export function clock12(ms: number): string {
  const d = new Date(ms);
  const h = d.getHours();
  const m = d.getMinutes();
  return `${h % 12 === 0 ? 12 : h % 12}:${m < 10 ? "0" : ""}${m} ${h < 12 ? "AM" : "PM"}`;
}

/**
 * The one line a turn stopped by the ChatGPT plan's limit shows, with the
 * reset time when Codex gave one (`resets_at`, Unix seconds); null when no
 * limit stopped the turn. A reset on another day names the day.
 */
export function limitLine(limit: { resets_at: number | null } | null | undefined, now = Date.now(), who = "ChatGPT"): string | null {
  if (!limit) return null;
  if (limit.resets_at == null || !Number.isFinite(limit.resets_at)) return `${who} plan limit reached.`;
  const at = limit.resets_at * 1000;
  const sameDay = new Date(at).toDateString() === new Date(now).toDateString();
  const day = sameDay ? "" : ` ${new Date(at).toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" })}`;
  return `${who} plan limit reached. Resets ${clock12(at)}${day}.`;
}

/**
 * The button under a failed connect: on the `codex` engine the two errors
 * the backend names (not installed, signed out) are both settled in
 * Settings → Accounts, so the card offers it; null on the other engines.
 */
export function connectErrorAction(engine: Engine, error: string | null): { label: string; settings: "accounts" } | null {
  if ((engine !== "codex" && engine !== "gemini") || !error) return null;
  return { label: "Open Accounts", settings: "accounts" };
}

/** The first message of a linked chat when no brief could be written: the
 *  last exchange quoted, and said so. */
export function fallbackBrief(lastUser: string | null, lastReply: string | null): string {
  const quote = (s: string) => s.trim().split("\n").map((l) => `> ${l}`).join("\n");
  const parts = ["No brief could be written, so this is the last exchange of the chat this one continues, quoted."];
  if (lastUser?.trim()) parts.push(`I said:\n${quote(lastUser)}`);
  if (lastReply?.trim()) parts.push(`The reply was:\n${quote(lastReply)}`);
  if (parts.length === 1) parts.push("(The chat had no exchange to quote.)");
  return parts.join("\n\n");
}

/** The request for a brief, sent as one turn in the chat being left — the
 *  same words on either engine. The reply's `<handoff>` block is the brief. */
export function briefPrompt(to: Engine): string {
  const who = COMPANY_LABEL[companyOf(to)];
  return (
    `I am moving this chat to a ${who} model in a new chat. Write a brief for the model that continues it: ` +
    "the goal, what is done (with paths and numbers), what is in progress, what is next, anything waiting on me, " +
    "and the files worth reading first. It has none of this conversation, so make it complete enough to carry on alone. " +
    "Put the brief inside one <handoff>…</handoff> block at the end of your reply. " +
    "Do not edit files or run commands for this; write the brief and stop."
  );
}

/** Item 1121: a reply's header on a ChatGPT chat — "ChatGPT" and the model's display name from
 *  `codex_models`, never the raw id; null when the id is not a listed ChatGPT model. */
export function codexWho(models: readonly CodexModel[], id: string): { name: string; model: string } | null {
  const m = id ? models.find((x) => x.id === id) : undefined;
  return m ? { name: "ChatGPT", model: m.display_name || m.id } : null;
}

// ---- the "Gemini" group (item 1125): Google AI Pro through the Antigravity CLI ----

/** Why the Gemini group offers no models yet. */
export const GEMINI_NOT_INSTALLED = "The Antigravity CLI is not installed";
/** The one row before any Gemini turn has run: the list comes from Antigravity's first session. */
export const GEMINI_DEFAULT_ROW = "Antigravity's default";
export const GEMINI_LIST_LATER = "the full list appears after the first Gemini reply";

export interface GeminiGroupArgs {
  status: GeminiStatus | null;
  models: readonly GeminiModel[];
  engine: Engine;
  geminiModel: string;
  hasMessages: boolean;
  inHome: boolean;
  busy: boolean;
}

/** The "Gemini" group: not installed → one row opening Accounts; no list cached yet → the CLI's default
 *  alone; else one row per model the last session offered. */
export function geminiGroup(a: GeminiGroupArgs): GroupRow[] {
  const group = COMPANY_LABEL.gemini;
  if (a.status && !a.status.installed) {
    return [{ id: "gemini:not-installed", group, label: GEMINI_NOT_INSTALLED, detail: ACCOUNTS_HINT, title: `${GEMINI_NOT_INSTALLED}\nOpen ${ACCOUNTS_HINT}`, accounts: true }];
  }
  const home = a.inHome ? engineCaps("gemini").home : true;
  const onGemini = a.engine === "gemini";
  const cur = a.geminiModel.trim();
  const kind = pickKind({ from: a.engine, to: "gemini", hasMessages: a.hasMessages });
  const list: { id: string; label: string; isDefault: boolean }[] =
    a.models.length > 0
      ? a.models.map((m) => ({ id: m.id, label: m.display_name || m.id, isDefault: m.is_default }))
      : [{ id: "", label: GEMINI_DEFAULT_ROW, isDefault: true }];
  return list.map((m, i) => {
    const on = onGemini && (cur === m.id || (cur === "" && m.isDefault));
    const row: GroupRow = { id: `gemini:${m.id || "default"}`, label: m.label, model: m.id, kind, on, ...(i === 0 ? { group } : {}) };
    const bits: string[] = [];
    if (a.models.length === 0) bits.push(GEMINI_LIST_LATER);
    else if (m.isDefault) bits.push("default");
    if (on) bits.push("current");
    if (home !== true) {
      row.disabled = true;
      row.title = home;
      bits.push(home);
    } else if (kind === "linked") {
      bits.push("new chat");
      row.title = a.busy ? `${linkedHint("gemini")}\nA reply is running. Switch when it ends.` : linkedHint("gemini");
      row.disabled = a.busy;
    } else if (kind === "engine") {
      row.title = "Switches this new chat to Gemini";
    }
    if (bits.length > 0) row.detail = `· ${bits.join(" · ")}`;
    return row;
  });
}

/** The thinking rows on a Gemini chat: `default` first, then the levels the cached list carries (none
 *  before the first turn — no guessed values). */
export function geminiEffortRows(models: readonly GeminiModel[], model: string, cur: string): { id: string; label: string; detail?: string; on: boolean; effort: string }[] {
  const m = models.find((x) => x.id === model) ?? (model.trim() ? undefined : models.find((x) => x.is_default)) ?? models[0];
  const levels = m?.efforts ?? [];
  return [
    { id: "default", label: "default", detail: levels.length ? "Antigravity's own" : `Antigravity's own · ${GEMINI_LIST_LATER}`, on: cur === "", effort: "" },
    ...levels.map((e) => ({ id: e, label: e, on: cur === e, effort: e })),
  ];
}

/** The thinking button's face on a Gemini chat. */
export function geminiEffortLabel(cur: string): string {
  return cur ? cur : "default";
}

/** ⌘K's rows on a Gemini chat: one per cached model. */
export function geminiPaletteRows(models: readonly GeminiModel[], cur: string): { id: string; label: string; hint: string; model: string; on: boolean }[] {
  return models.map((m, i) => {
    const on = cur === m.id || (cur.trim() === "" && m.is_default);
    return { id: `gemini-model:${m.id}`, label: `Switch to ${m.display_name || m.id}`, hint: on ? "current" : i < 9 ? `model ${i + 1}` : "", model: m.id, on };
  });
}

/** The rail's fourth engine card. */
export function geminiEngineCard(a: { status: GeminiStatus | null; engine: Engine; hasMessages: boolean; inHome: boolean }): { line: string; disabled: string | null } {
  const line = "Google's Antigravity CLI, billed to your Google AI Pro plan. Its own loop, tools and history.";
  if (a.engine === "gemini") return { line, disabled: null };
  if (a.status && !a.status.installed) return { line, disabled: `${GEMINI_NOT_INSTALLED}. ${ACCOUNTS_HINT}` };
  if (a.inHome) return { line, disabled: engineCaps("gemini").home as string };
  if (a.hasMessages) return { line, disabled: "Pick a Gemini model from the model button: it starts a linked chat" };
  return { line, disabled: null };
}

/** A reply's header on a Gemini chat: "Gemini" and the model's display name; null when not listed. */
export function geminiWho(models: readonly GeminiModel[], id: string): { name: string; model: string } | null {
  const m = id ? models.find((x) => x.id === id) : undefined;
  return m ? { name: "Gemini", model: m.display_name || m.id } : null;
}
