import { CODEX_HOME } from "./engineCaps";
import { describe, expect, it } from "vitest";
import {
  ACCOUNTS_HINT, briefPrompt, chatgptGroup, claudeRowFrom, codexEffortLabel, codexEffortRows, codexModelLabel, codexPaletteRows, codexStateOf, connectErrorAction,
  engineCard, fallbackBrief, limitLine, linkedHint, pickKind, type ChatgptGroupArgs,
} from "./pickerGroups";
import type { CodexModel, CodexStatus } from "./types";

// Item 1120, usage pass groups A and C: the picker's "ChatGPT" group for
// each Codex state, what a pick does, the limit line, the route to Accounts.

const ST = (o: Partial<CodexStatus> = {}): CodexStatus => ({ installed: true, binary: "/usr/local/bin/codex", version: "0.99.0", signed_in: true, install_hint: "npm install -g @openai/codex", ...o });
const MODELS: CodexModel[] = [
  { id: "gpt-5.5-codex", display_name: "GPT-5.5 Codex", default_effort: "medium", efforts: ["low", "medium", "high"], is_default: true },
  { id: "gpt-5.5", display_name: "GPT-5.5", default_effort: null, efforts: ["minimal", "low", "medium", "high"], is_default: false },
];
const args = (o: Partial<ChatgptGroupArgs> = {}): ChatgptGroupArgs => ({ status: ST(), models: MODELS, engine: "claude-code", codexModel: "", hasMessages: false, inHome: false, busy: false, ...o });

describe("the Codex state", () => {
  it("not installed, signed out, unreadable, ready", () => {
    expect(codexStateOf(ST({ installed: false, signed_in: null }), [])).toBe("not-installed");
    expect(codexStateOf(ST({ signed_in: false }), [])).toBe("signed-out");
    expect(codexStateOf(ST({ signed_in: null }), [])).toBe("unreadable");
    expect(codexStateOf(null, [])).toBe("unreadable");
    expect(codexStateOf(ST(), MODELS)).toBe("ready");
    // A cached list never offers a model while the status says it cannot answer.
    expect(codexStateOf(ST({ installed: false }), MODELS)).toBe("not-installed");
    expect(codexStateOf(ST({ signed_in: false }), MODELS)).toBe("signed-out");
    // The sign-in check could not run, but a list is cached: its rows show.
    expect(codexStateOf(ST({ signed_in: null }), MODELS)).toBe("ready");
  });
});

describe("the ChatGPT group", () => {
  it("not installed: one row saying so, opening Settings → Accounts", () => {
    const rows = chatgptGroup(args({ status: ST({ installed: false, signed_in: null }), models: [] }));
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({ group: "ChatGPT", label: "Codex is not installed", detail: ACCOUNTS_HINT, accounts: true });
    expect(rows[0].model).toBeUndefined();
  });
  it("signed out: one row saying so", () => {
    const rows = chatgptGroup(args({ status: ST({ signed_in: false }), models: [] }));
    expect(rows.map((r) => [r.label, r.detail, r.accounts])).toEqual([["ChatGPT is signed out", ACCOUNTS_HINT, true]]);
  });
  it("unknown sign-in and no list: one row saying the models could not be read", () => {
    expect(chatgptGroup(args({ status: ST({ signed_in: null }), models: [] }))[0].label).toBe("ChatGPT's models could not be read");
  });
  it("groups: signed in with models — a row per model, the heading on the first, the default marked", () => {
    const rows = chatgptGroup(args());
    expect(rows.map((r) => [r.label, r.group ?? null, r.model, r.detail ?? null])).toEqual([
      ["GPT-5.5 Codex", "ChatGPT", "gpt-5.5-codex", "· default"],
      ["GPT-5.5", null, "gpt-5.5", null],
    ]);
    expect(rows.every((r) => !r.disabled && !r.on)).toBe(true);
  });
  it("empty chat: a pick switches the engine, and the row says so", () => {
    const rows = chatgptGroup(args({ hasMessages: false }));
    expect(rows.map((r) => r.kind)).toEqual(["engine", "engine"]);
    expect(rows[0].title).toBe("Switches this new chat to ChatGPT");
  });
  it("other company with messages links: the row is marked and its hint says what will happen", () => {
    const rows = chatgptGroup(args({ hasMessages: true }));
    expect(rows.map((r) => r.kind)).toEqual(["linked", "linked"]);
    expect(rows[1].detail).toBe("· new chat");
    expect(rows[1].title).toBe("Starts a new chat on ChatGPT with a brief of this one");
    expect(linkedHint("claude-code")).toBe("Starts a new chat on Claude with a brief of this one");
  });
  it("a cross-company row waits for a running reply, greyed, with the words", () => {
    const row = chatgptGroup(args({ hasMessages: true, busy: true }))[0];
    expect(row.disabled).toBe(true);
    expect(row.title).toContain("A reply is running. Switch when it ends.");
  });
  it("same company switches: on a ChatGPT chat the rows are plain picks, the current one lit", () => {
    const rows = chatgptGroup(args({ engine: "codex", codexModel: "gpt-5.5", hasMessages: true }));
    expect(rows.map((r) => [r.kind, !!r.on, !!r.disabled])).toEqual([["same", false, false], ["same", true, false]]);
    // No model picked: the default's row is the current one.
    expect(chatgptGroup(args({ engine: "codex", codexModel: "" })).map((r) => !!r.on)).toEqual([true, false]);
  });
  it("Home disables ChatGPT rows, with the reason", () => {
    const rows = chatgptGroup(args({ inHome: true }));
    expect(rows.every((r) => r.disabled && r.title === CODEX_HOME)).toBe(true);
  });
});

describe("a pick", () => {
  it("same engine → same; another engine in an empty chat → engine", () => {
    expect(pickKind({ from: "codex", to: "codex", hasMessages: true })).toBe("same");
    expect(pickKind({ from: "claude-code", to: "claude-code", hasMessages: true })).toBe("same");
    expect(pickKind({ from: "claude-code", to: "codex", hasMessages: false })).toBe("engine");
    expect(pickKind({ from: "codex", to: "claude-code", hasMessages: false })).toBe("engine");
  });
  it("the other company's model in a chat with messages → a linked chat, either way", () => {
    expect(pickKind({ from: "claude-code", to: "codex", hasMessages: true })).toBe("linked");
    expect(pickKind({ from: "codex", to: "claude-code", hasMessages: true })).toBe("linked");
    expect(pickKind({ from: "provider", to: "codex", hasMessages: true })).toBe("linked");
    expect(pickKind({ from: "codex", to: "provider", hasMessages: true })).toBe("linked");
  });
  it("the API engine and Claude Code keep today's in-place switch", () => {
    expect(pickKind({ from: "provider", to: "claude-code", hasMessages: true })).toBe("engine");
    expect(pickKind({ from: "claude-code", to: "provider", hasMessages: true })).toBe("engine");
  });
  it("a Claude row on a ChatGPT chat: new chat with a brief once anything is said", () => {
    expect(claudeRowFrom({ engine: "claude-code", hasMessages: true, busy: false })).toBeNull();
    expect(claudeRowFrom({ engine: "codex", hasMessages: true, busy: false })).toEqual({ kind: "linked", detail: "· new chat", title: "Starts a new chat on Claude with a brief of this one", disabled: false });
    expect(claudeRowFrom({ engine: "codex", hasMessages: true, busy: true })?.disabled).toBe(true);
    expect(claudeRowFrom({ engine: "codex", hasMessages: false, busy: false })).toMatchObject({ kind: "engine", disabled: false });
  });
});

describe("names, effort, ⌘K, the rail card", () => {
  it("a model goes by its display name; none picked is the default's", () => {
    expect(codexModelLabel(MODELS, "gpt-5.5")).toBe("GPT-5.5");
    expect(codexModelLabel(MODELS, "")).toBe("GPT-5.5 Codex");
    expect(codexModelLabel([], "")).toBe("default");
    expect(codexModelLabel(MODELS, "gpt-9")).toBe("gpt-9");
  });
  it("effort rows of a Codex model: default first, then its own levels", () => {
    expect(codexEffortRows(MODELS, "gpt-5.5-codex", "high").map((r) => [r.label, r.on])).toEqual([["default", false], ["low", false], ["medium", false], ["high", true]]);
    expect(codexEffortRows(MODELS, "", "")[0]).toMatchObject({ label: "default", detail: "· medium, the model's own", on: true });
    expect(codexEffortRows(MODELS, "gpt-5.5", "").map((r) => r.label)).toEqual(["default", "minimal", "low", "medium", "high"]);
    expect(codexEffortLabel(MODELS, "", "")).toBe("default · medium");
    expect(codexEffortLabel(MODELS, "gpt-5.5", "")).toBe("default");
    expect(codexEffortLabel(MODELS, "gpt-5.5", "low")).toBe("low");
  });
  it("palette rows: one per ChatGPT model, the current marked", () => {
    expect(codexPaletteRows(MODELS, "gpt-5.5").map((r) => [r.label, r.on])).toEqual([["Switch to GPT-5.5 Codex", false], ["Switch to GPT-5.5", true]]);
  });
  it("engine card state: off with the reason when Codex cannot answer, in Home, and in a chat with messages", () => {
    const base = { status: ST(), models: MODELS, engine: "claude-code" as const, hasMessages: false, inHome: false };
    expect(engineCard(base).disabled).toBeNull();
    expect(engineCard({ ...base, status: ST({ installed: false }), models: [] }).disabled).toBe(`Codex is not installed. ${ACCOUNTS_HINT}`);
    expect(engineCard({ ...base, status: ST({ signed_in: false }), models: [] }).disabled).toBe(`ChatGPT is signed out. ${ACCOUNTS_HINT}`);
    expect(engineCard({ ...base, inHome: true }).disabled).toBe(CODEX_HOME);
    expect(engineCard({ ...base, hasMessages: true }).disabled).toMatch(/^Pick a ChatGPT model from the model button/);
    // The chat's own engine: its card is never off (it is the lit one).
    expect(engineCard({ ...base, engine: "codex", hasMessages: true }).disabled).toBeNull();
  });
});

describe("a turn's end and a failed connect", () => {
  it("limit line: one plain line, the reset time in 12-hour form when Codex gave one", () => {
    const now = new Date(2026, 11, 3, 14, 0).getTime();
    expect(limitLine(null)).toBeNull();
    expect(limitLine({ resets_at: null })).toBe("ChatGPT plan limit reached.");
    expect(limitLine({ resets_at: new Date(2026, 11, 3, 16, 10).getTime() / 1000 }, now)).toBe("ChatGPT plan limit reached. Resets 4:10 PM.");
    expect(limitLine({ resets_at: new Date(2026, 11, 4, 0, 5).getTime() / 1000 }, now)).toBe("ChatGPT plan limit reached. Resets 12:05 AM Fri, Dec 4.");
  });
  it("connect error routes to Accounts on the codex engine only", () => {
    expect(connectErrorAction("codex", "Codex is not installed. Install it with: npm install -g @openai/codex")).toEqual({ label: "Open Accounts", settings: "accounts" });
    expect(connectErrorAction("codex", "ChatGPT is signed out. Sign in from Settings → Accounts")).toEqual({ label: "Open Accounts", settings: "accounts" });
    expect(connectErrorAction("codex", null)).toBeNull();
    expect(connectErrorAction("claude-code", "claude: not found")).toBeNull();
    expect(connectErrorAction("provider", "no key")).toBeNull();
  });
  it("fallback quotes the last exchange and says so", () => {
    const t = fallbackBrief("fix the parser\nand the tests", "Done: parser.rs");
    expect(t.startsWith("No brief could be written, so this is the last exchange")).toBe(true);
    expect(t).toContain("I said:\n> fix the parser\n> and the tests");
    expect(t).toContain("The reply was:\n> Done: parser.rs");
    expect(fallbackBrief(null, null)).toContain("(The chat had no exchange to quote.)");
  });
  it("the brief request names the company and asks for one <handoff> block, no edits", () => {
    expect(briefPrompt("codex")).toContain("to a ChatGPT model");
    expect(briefPrompt("claude-code")).toContain("to a Claude model");
    expect(briefPrompt("codex")).toContain("<handoff>");
    expect(briefPrompt("codex")).toContain("Do not edit files");
  });
});

describe("1121: a ChatGPT reply's header", () => {
  it("reply header names the model by its display name, not the raw id", async () => {
    const { codexWho } = await import("./pickerGroups");
    const models = [{ id: "gpt-6-luna", display_name: "GPT-6 Luna", default_effort: null, efforts: [], is_default: true }];
    expect(codexWho(models, "gpt-6-luna")).toEqual({ name: "ChatGPT", model: "GPT-6 Luna" });
    expect(codexWho(models, "claude-opus-5-5")).toBeNull();
    expect(codexWho(models, "")).toBeNull();
  });
});
