// Item 1133 harness — see viewer1133.html. The real AssistantMessage with an ```svg block (drawn by diagrams.ts, as
// main.ts installs it), then a click on the drawing: the shared PictureViewer should open on it.
import "../src/app.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import { mount, flushSync } from "svelte";
import AssistantMessage from "../src/lib/AssistantMessage.svelte";
import { app } from "../src/lib/state.svelte";
import { installDiagrams } from "../src/lib/diagrams";

// The built page runs this script in <head>: wait for the body.
function go(): void {
  const q = new URLSearchParams((window as unknown as { __h9q?: string }).__h9q ?? location.hash.slice(1));
  const root = document.getElementById("root")!;
  const cap = document.getElementById("cap")!;
  const say = (s: string) => (cap.textContent += (cap.textContent ? "\n" : "") + s);
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = { invoke: async () => null, transformCallback: () => 0 };
  if (q.get("light") === "1") document.documentElement.dataset.scheme = "light";
  const svg = [
    '<svg xmlns="http://www.w3.org/2000/svg" width="520" height="200" font-family="Helvetica" font-size="13">',
    '<text x="10" y="52">RD2 = value of rt</text><line x1="170" y1="50" x2="245" y2="70" stroke="black" stroke-width="1.5"/>',
    '<text x="10" y="132">SignImm = the immediate</text><line x1="180" y1="128" x2="245" y2="118" stroke="black" stroke-width="1.5"/>',
    '<path d="M245 40 L285 60 L285 140 L245 160 Z" fill="none" stroke="black" stroke-width="1.5"/>',
    '<text x="252" y="76">0</text><text x="252" y="126">1</text>',
    '<line x1="285" y1="100" x2="355" y2="100" stroke="black" stroke-width="1.5"/><text x="360" y="96">ALU input B</text>',
    '<text x="360" y="114" fill="#2a6fd6">(always rt\'s value now)</text>',
    '<line x1="265" y1="150" x2="265" y2="180" stroke="#d2562a" stroke-width="1.5"/><text x="205" y="195" fill="#d2562a">ALUSrc (stuck at 0)</text>',
    "</svg>",
  ].join("");
  const text = [
    "Every instruction reads **two registers**, no matter its type. **ALUSrc** is a 2-input mux that picks the ALU's second input:",
    "",
    "```svg",
    svg,
    "```",
    "",
    "Normally addi sets ALUSrc = 1 and uses the immediate.",
  ].join("\n");
  document.title = "harness 1133";
  installDiagrams();
  app.activeSessionId = "chat-1133";
  mount(AssistantMessage, {
    target: root,
    props: { segs: [{ kind: "text", text }], streaming: false, footer: { model: "opus", usage: { input_tokens: 9000, output_tokens: 320 }, stop_reason: "end_turn" } } as never,
  });
  flushSync();
  setTimeout(() => {
    const img = document.querySelector<HTMLImageElement>(".md-diagram-img");
    if (q.get("open") !== "0") img?.click();
    flushSync();
    const v = document.querySelector(".pv-over");
    say(`drawn: ${img ? "yes" : "no"} · viewer open: ${v ? "yes" : "no"} · viewer picture on paper: ${v?.querySelector("img.svg") ? "yes" : "no"}`);
  }, 800);
}
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", go, { once: true });
else go();
