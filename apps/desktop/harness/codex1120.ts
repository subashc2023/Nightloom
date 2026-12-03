// Item 1120 harness — see codex1120.html.
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-mono/latin-400.css";
import "../src/app.css";
import { mount, flushSync, tick } from "svelte";
import { app, applyTurnEvent } from "../src/lib/state.svelte";
import { setLayout } from "../src/lib/layout.svelte";
import { codex, setCodexLimit } from "../src/lib/codexState.svelte";
import { limitLine } from "../src/lib/pickerGroups";
import type { CodexModel, CodexStatus, SessionEvent } from "../src/lib/types";

const s = new URLSearchParams(location.search).get("s") ?? "picker";
const cap = document.getElementById("cap")!;
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const HINT = "npm install -g @openai/codex";
const STATUS: CodexStatus = s === "picker-none"
  ? { installed: false, binary: null, version: null, signed_in: null, install_hint: HINT }
  : { installed: true, binary: "/opt/homebrew/bin/codex", version: "0.64.0", signed_in: s !== "error", install_hint: HINT };
// As the fake app-server's `model/list` answers.
const MODELS: CodexModel[] = s === "picker-none" || s === "error" ? [] : [
  { id: "gpt-5.5-codex", display_name: "GPT-5.5 Codex", default_effort: "medium", efforts: ["low", "medium", "high", "xhigh"], is_default: true },
  { id: "gpt-5.5", display_name: "GPT-5.5", default_effort: "medium", efforts: ["minimal", "low", "medium", "high"], is_default: false },
  { id: "gpt-5.5-codex-mini", display_name: "GPT-5.5 Codex Mini", default_effort: "medium", efforts: ["low", "medium", "high"], is_default: false },
];

(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
  invoke: async (cmd: string) => {
    if (cmd === "codex_status") return STATUS;
    if (cmd === "codex_models") {
      if (MODELS.length === 0) throw "Codex is not installed";
      return MODELS;
    }
    if (cmd === "turn_usage") return [];
    return null;
  },
  transformCallback: () => 0,
  unregisterCallback: () => {},
  metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
};
(window as unknown as Record<string, unknown>).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };

const CHAT = "chat-1120";
const onCodex = s !== "picker" && s !== "picker-none";
const at = (m: number) => new Date(2026, 11, 3, 14, m).toISOString();
const EVENTS: SessionEvent[] = [
  { event: "session_created", id: CHAT, at: at(0) } as unknown as SessionEvent,
  { event: "user_message", text: "Why does the watermark only advance on success?", at: at(1) } as SessionEvent,
  {
    event: "assistant_message",
    blocks: [{ type: "text", text: "Because a unit that fails is redone rather than skipped: redoing is cheap and skipping is not. The runner commits for the unit, verifies the commit, and only then moves the mark." }],
    model: onCodex ? "gpt-5.5-codex" : "claude-opus-5-5",
    at: at(2),
  } as unknown as SessionEvent,
];

setLayout("filament");
app.activeSessionId = CHAT;
app.sessions = [{ id: CHAT, title: "Watermark rules" }] as unknown as typeof app.sessions;
app.project = { id: "p1", name: "Nightshift", path: "/tmp/p1" } as unknown as typeof app.project;
app.events = EVENTS;
app.draft.engine = onCodex ? "codex" : "claude-code";
app.draft.agentModel = "claude-opus-5-5";
app.draft.codexModel = "";
codex.status = STATUS;
codex.models = MODELS;
const CONN = onCodex
  ? { engine: "codex", provider: "codex", model: "gpt-5.5-codex", contextLimit: 272_000, thinking: "default", tools: true, price: null, mcp: [], reviewers: [], workspace: "/tmp/p1", search: null, knowledge: null, agent: null, folders: [] }
  : { engine: "claude-code", provider: "claude-code", model: "claude-opus-5-5", contextLimit: 1_000_000, thinking: "default", tools: true, price: null, mcp: [], reviewers: [], workspace: "/tmp/p1", search: null, knowledge: null, agent: { binary: "/x/claude", version: "2.1.300", subscription: true }, folders: [] };
app.connection = (s === "error" ? null : CONN) as unknown as typeof app.connection;
if (s === "error") app.connectError = "ChatGPT is signed out. Sign in from Settings → Accounts";
if (s === "limit") setCodexLimit(CHAT, limitLine({ resets_at: new Date(2026, 11, 3, 16, 10).getTime() / 1000 }, new Date(2026, 11, 3, 14, 50).getTime()));

async function main(): Promise<void> {
  const { default: Transcript } = await import("../src/lib/Transcript.svelte");
  const { default: Composer } = await import("../src/lib/Composer.svelte");
  mount(Transcript, { target: document.getElementById("tr")!, props: {} });
  mount(Composer, { target: document.getElementById("root")!, props: {} });
  flushSync();
  await tick();
  // bin/snap's off-screen WebKit draws no animation frames and has no pointer: show end states.
  const st = document.createElement("style");
  st.textContent = `.pick-menu, .pick-menu * { animation: none !important; transition: none !important; opacity: 1; }
    .turn-tools { opacity: 1 !important; visibility: visible !important; }`;
  document.head.append(st);
  const lines: string[] = [`s=${s} · engine ${app.draft.engine}`];

  if (s === "stream") {
    // A turn as `send_codex` streams it: the same turn events a provider turn's are.
    app.events = [...EVENTS, { event: "user_message", text: "Show me where the mark moves.", at: at(3) } as SessionEvent];
    app.busy = true;
    app.live = { segments: [] };
    applyTurnEvent({ type: "thinking_delta", text: "Looking for the commit-then-advance step in the runner." });
    applyTurnEvent({ type: "tool_call", id: "c1", name: "shell", input: { command: "rg -n 'advance_watermark' bin/" } });
    applyTurnEvent({ type: "tool_result", tool_use_id: "c1", name: "shell", content: "bin/shiftctl.py:412:    advance_watermark(unit)", is_error: false } as never);
    for (const w of "The mark moves in `bin/shiftctl.py` at line 412, right after the commit is verified. A failed unit never reaches".split(" ")) {
      applyTurnEvent({ type: "text_delta", text: `${w} ` });
    }
    flushSync();
    lines.push(`live segments: ${(app.live?.segments ?? []).map((x) => x.kind).join(", ")}`);
  }
  if (s.startsWith("picker")) {
    try {
      const btn = document.querySelector<HTMLButtonElement>(".pick-btn");
      lines.push(`model button: ${btn?.textContent?.trim() ?? "(none)"}`);
      btn?.click();
      flushSync();
      await tick();
    } catch (e) {
      lines.push(`menu error: ${String(e)}`);
    }
    const rows = [...document.querySelectorAll<HTMLElement>(".pick-menu .pick-group, .pick-menu .pick-row")];
    for (const r of rows) {
      const group = r.classList.contains("pick-group");
      lines.push(group ? `[${r.textContent?.trim()}]` : `  ${r.getAttribute("aria-disabled") === "true" ? "(off) " : ""}${r.querySelector(".pick-row-label")?.textContent?.trim()}${r.querySelector(".pick-row-detail") ? " — " + r.querySelector(".pick-row-detail")!.textContent!.trim() : ""}`);
    }
  }
  if (s === "greyed") {
    await wait(300);
    for (const el of document.querySelectorAll<HTMLElement>("[data-off]")) lines.push(`greyed ${el.dataset.off}: ${el.dataset.why ?? el.getAttribute("aria-label") ?? ""}`);
  }
  if (s === "limit") lines.push(`limit line: ${document.querySelector("[data-codex-limit] .limit-text")?.textContent ?? "(none)"}`);
  if (s === "error") lines.push(`error: ${[...document.querySelectorAll(".limit-card .limit-text")].map((e) => e.textContent).join(" | ")} · button: ${document.querySelector("[data-open-accounts]")?.textContent ?? "(none)"}`);
  cap.textContent = lines.join("\n") + cap.textContent;
}
main().catch((e) => (cap.textContent += `\nmain: ${String(e)}`));
