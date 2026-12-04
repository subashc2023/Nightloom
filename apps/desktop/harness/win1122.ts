// Items 1122 / 1124 / 1127 / 1130 harness — see win1122.html.
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-mono/latin-400.css";
import "../src/app.css";
import { mount, flushSync, tick } from "svelte";
import { app, draftAside, type Aside } from "../src/lib/state.svelte";
import { setLayout } from "../src/lib/layout.svelte";
import { installFieldUndo } from "../src/lib/fieldUndo";

const q = new URLSearchParams(location.search);
const s = q.get("s") ?? "aside";
const cap = document.getElementById("cap")!;
const root = document.getElementById("root")!;
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
  invoke: async (cmd: string) => (cmd === "turn_usage" || cmd === "list_notes" || cmd === "search_backends" ? [] : null),
  transformCallback: () => 0,
  unregisterCallback: () => {},
  metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
};
(window as unknown as Record<string, unknown>).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };

setLayout("filament");
installFieldUndo();
app.sessions = [{ id: "chat-a", title: "ICS exam 4" }] as unknown as typeof app.sessions;
app.activeSessionId = "chat-a";
app.connection = {
  engine: "claude-code", provider: "claude-code", model: "claude-opus-5-5", contextLimit: 1_000_000, thinking: "default", tools: true,
  price: null, mcp: [], reviewers: [], workspace: "/tmp/p1", search: null, knowledge: null,
  agent: { binary: "/x/claude", version: "2.1.300", subscription: true }, folders: [],
} as unknown as typeof app.connection;
app.project = { id: "p1", name: "Nightshift", path: "/tmp/p1" } as unknown as typeof app.project;
const st = document.createElement("style");
st.textContent = `*, *::before, *::after { animation: none !important; transition: none !important; }`;
document.head.append(st);

async function main(): Promise<void> {
  const lines: string[] = [`s=${s}`];
  if (s === "key") {
    app.providers = [{ kind: "anthropic", available: true, default_model: "claude-opus-5-5", key_source: "stored" }] as typeof app.providers;
    app.settingsOpenOn = "anthropic";
    const { default: SettingsModal } = await import("../src/lib/SettingsModal.svelte");
    root.style.cssText = "position:fixed;inset:0;display:grid;place-items:center";
    mount(SettingsModal, { target: root, props: {} as never });
    flushSync();
    await wait(400);
    const row = document.querySelector(".keyrow");
    row?.scrollIntoView({ block: "end" });
    const r = (sel: string) => document.querySelector(sel)?.getBoundingClientRect();
    const pill = r(".keyrow .ns-pill"), acts = r(".keyrow .key-acts");
    lines.push(`pill x ${pill?.left.toFixed(0)}–${pill?.right.toFixed(0)} · links x ${acts?.left.toFixed(0)}–${acts?.right.toFixed(0)} · overlap ${pill && acts ? pill.right > acts.left && pill.top < acts.bottom && acts.top < pill.bottom : "?"}`);
  } else if (s === "aside") {
    const w = Number(q.get("w") ?? 650);
    const a: Aside = draftAside({ text: "In the datapath figure, this is the Sign Extend box.", role: "assistant", ordinal: 5 }, null)!;
    a.draft = false;
    const { default: AsideCard } = await import("../src/lib/AsideCard.svelte");
    mount(AsideCard, { target: root, props: { aside: a, placement: { top: 10, left: 10, width: w, maxHeight: 300, side: "below" } } as never });
    flushSync();
    await wait(500);
    const inl = document.querySelectorAll(".inline-tools [data-tool]");
    lines.push(`card ${w} px · fit ${document.querySelector(".composer")?.getAttribute("data-aside-fit")} · tools beside ⋯: ${[...inl].map((e) => (e as HTMLElement).dataset.tool).join(", ") || "none"}`);
  } else if (s === "typed") {
    const { default: Composer } = await import("../src/lib/Composer.svelte");
    root.style.cssText = "width:760px;padding:20px";
    mount(Composer, { target: root, props: {} });
    flushSync();
    await tick();
    const ta = document.querySelector<HTMLTextAreaElement>(".composer textarea")!;
    ta.focus();
    for (const ch of "a -> b\n* item") {
      const at = ta.selectionStart;
      const it = ch === "\n" ? "insertLineBreak" : "insertText";
      ta.dispatchEvent(new InputEvent("beforeinput", { bubbles: true, cancelable: true, inputType: it, data: ch === "\n" ? null : ch }));
      ta.value = ta.value.slice(0, at) + ch + ta.value.slice(ta.selectionEnd);
      ta.setSelectionRange(at + 1, at + 1);
      ta.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: it, data: ch === "\n" ? null : ch }));
      flushSync();
    }
    await tick();
    lines.push(`box: ${JSON.stringify(ta.value)}`);
  } else if (s === "confirm") {
    const { default: ConfirmDialog } = await import("../src/lib/ConfirmDialog.svelte");
    let n = 0;
    mount(ConfirmDialog, {
      target: root,
      props: {
        title: "Discard the unsent aside text?",
        lead: "The question typed in this aside has not been asked. Closing the card drops it.",
        facts: [["typed", "I"], ["about", "its 5th reply"]],
        confirmLabel: "Discard",
        onconfirm: () => (n++, (cap.textContent += `\nEnter → Discard pressed (${n})`)),
        onclose: () => (cap.textContent += "\nclosed"),
      },
    });
    flushSync();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  }
  cap.textContent = lines.join("\n") + cap.textContent;
}
void main();
