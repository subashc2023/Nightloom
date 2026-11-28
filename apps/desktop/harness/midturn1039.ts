// Item 1039 — the held message's one Send now and its state line, on the real Transcript + Composer
// (see midturn1039.html). Views: calls (the screenshot case: Bash + browser_navigate open, sent 14 s ago),
// writing (the main agent writes, no call open), after (Send now pressed: the row is going now).
import "@fontsource-variable/newsreader/wght.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import "@fontsource/ibm-plex-mono/latin-400.css";
import "../src/app.css";
import { mount, flushSync, tick } from "svelte";
import { app, openChatKey, send } from "../src/lib/state.svelte";
import { composerFormat } from "../src/lib/composerFormat.svelte";
import { enqueueMessage, markInjected, markSendNow } from "../src/lib/drafts.svelte";
import { sentAtOf } from "../src/lib/pendingBubble.svelte";
import type { SessionEvent } from "../src/lib/types";

const q = new URLSearchParams(location.search);
const view = q.get("view") ?? (window as unknown as { __h9q?: string }).__h9q?.replace(/^view=/, "") ?? "calls";
const tag = document.getElementById("tag")!;
document.head.insertAdjacentHTML("beforeend", "<style>*{backdrop-filter:none!important}</style>");
document.getElementById("side")!.remove();
const ago = (min: number) => new Date(Date.now() - min * 60_000).toISOString();
(window as unknown as { __stub: (c: string) => Promise<unknown> }).__stub = async (cmd) => {
  if (cmd === "turn_usage" || cmd.startsWith("list_")) return [];
  // A turn that runs until the shot (so the window has its foreground turn, as in the app).
  if (cmd === "send_agent") return new Promise(() => {});
  return null;
};
const CHAT = "chat-a";
const MSG = "Also check whether the second paper's ablation uses the same 120 rounds — if not, say so before you plot anything.";
const at = ago(2);
const live: { kind: string; [k: string]: unknown }[] = [
  { kind: "text", text: "Reading the cut-run numbers first, then I will open the replay dashboard." },
];
if (view === "writing") {
  live.push({ kind: "tool", call: { id: "t1", name: "Bash", input: { command: "python3 scripts/replay_cut.py --rounds 120" }, result: { content: "ok", is_error: false } } });
  live.push({ kind: "text", text: "The cut run is done. The first paper's table 3 puts the proxy's error at 4.1% with 120 rounds, and the replay set" });
} else {
  live.push({ kind: "tool", call: { id: "t1", name: "Bash", input: { command: "python3 scripts/replay_cut.py --rounds 120" }, result: null } });
  live.push({ kind: "tool", call: { id: "t2", name: "mcp__playwright__browser_navigate", input: { url: "http://localhost:8080/replay" }, result: null } });
}

async function main() {
  composerFormat.on = false;
  app.project = { id: "p1", name: "Value Generalization", root: "/Users/you/research/vg" } as unknown as typeof app.project;
  app.connection = { engine: "claude-code", contextLimit: 200_000 } as unknown as typeof app.connection;
  app.activeSessionId = CHAT;
  app.sessions = [{ id: CHAT, title: "Stuart 10 — replay set" }] as unknown as typeof app.sessions;
  app.events = [
    { event: "session_created", id: CHAT, at: ago(30) } as SessionEvent,
    { event: "user_message", text: "Size the replay set for the second evaluator.", at } as SessionEvent,
  ];
  app.draft.engine = "claude-code";
  void send("Size the replay set for the second evaluator.");
  for (let i = 0; i < 50 && !app.busy; i++) await new Promise((r) => setTimeout(r, 20));
  app.busy = true;
  app.live = { ...(app.live ?? {}), segments: live } as unknown as typeof app.live;
  const row = enqueueMessage(openChatKey(), MSG, []);
  markInjected(openChatKey(), row.id, { id: "u-1", turn: "turn:1" });
  if (view === "after") markSendNow(openChatKey(), row.id);
  sentAtOf(row.id, Date.now() - 14_000);
  const { default: Transcript } = await import("../src/lib/Transcript.svelte");
  const { default: Composer } = await import("../src/lib/Composer.svelte");
  mount(Transcript, { target: document.getElementById("tr")!, props: {} });
  mount(Composer, { target: document.getElementById("root")!, props: {} });
  flushSync();
  await tick();
  await new Promise((r) => setTimeout(r, Number(q.get("wait") ?? 1200)));
  const b = document.querySelector(".midturn");
  const st = b?.querySelector(".mt-state");
  const res = {
    view,
    state: st?.textContent ?? null,
    tip: st?.getAttribute("aria-label") ?? null,
    buttons: Array.from(b?.querySelectorAll(".mt-actions button") ?? []).map((x) => x.getAttribute("aria-label") ?? x.textContent?.trim()),
  };
  tag.textContent = Object.entries(res).map(([k, v]) => `${k}=${JSON.stringify(v)}`).join("  ");
}
void main();
