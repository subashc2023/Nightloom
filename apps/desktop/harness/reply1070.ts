// Item 1070 harness — see reply1070.html. The real AssistantMessage (Jarvis or Classic) or the phone's renderer;
// the fake bridge answers `named_files` with sizes for the files "on disk" (plan.md, paper.pdf, run.log).
import "../src/app.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import { mount, flushSync } from "svelte";
import AssistantMessage from "../src/lib/AssistantMessage.svelte";
import AssistantMessageClassic from "../src/lib/AssistantMessageClassic.svelte";
import { app } from "../src/lib/state.svelte";
import { applyLayout, layout } from "../src/lib/layout.svelte";
import { renderMarkdown } from "../src/lib/markdown";
import { replyMediaInline } from "../src/lib/replyMediaInline";

const q = new URLSearchParams((window as unknown as { __h9q?: string }).__h9q ?? location.hash.slice(1));
const root = document.getElementById("root")!;
const cap = document.getElementById("cap")!;
const say = (s: string) => (cap.textContent += (cap.textContent ? "\n" : "") + s);
const D = "/Users/demo/library";
// Item 1155: his line (a PDF placed with image syntax, a space in its path) — a fixture path, not his file.
const HIS = "/Users/demo/projects/ICS-51/.agents/files/exam4/Exam 4-example.pdf";
const DISK: Record<string, number> = { [HIS]: 412_000, [`${D}/.agents/notes/2026-11-30-library-v0-generation-prompt.md`]: 2867, [`${D}/papers/retrieval.pdf`]: 1_240_000, [`${D}/logs/run.log`]: 48_210 };
(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
  invoke: async (cmd: string, args: Record<string, unknown>) => {
    if (cmd === "named_files") return (args.paths as string[]).map((p) => (p in DISK ? { path: p, size: DISK[p] } : null));
    return null;
  },
  transformCallback: () => 0,
};
const placed = [
  "I wrote the generation prompt for your multi-model chats. Here it is, so you can read it before we curate:",
  "",
  `![Library v0 generation prompt](${D}/.agents/notes/2026-11-30-library-v0-generation-prompt.md)`,
  "",
  `It follows the structure of the retrieval paper (![Retrieval paper](${D}/papers/retrieval.pdf)), section 3 especially.`,
  "",
  "The question from my last message still stands: do you want the shelf grouped by year or by topic?",
  "",
  `The full run's log is at \`logs/run.log\` if you want it.`,
].join("\n");
const before = placed
  .replace(`![Library v0 generation prompt](${D}/.agents/notes/2026-11-30-library-v0-generation-prompt.md)`, `It is in \`.agents/notes/2026-11-30-library-v0-generation-prompt.md\`.`)
  .replace(` (![Retrieval paper](${D}/papers/retrieval.pdf))`, ` (\`papers/retrieval.pdf\`)`);
// Item 1070b: the model forgot the marker — files named bare, mid-paragraph; the log only in a list.
const named = [
  `I wrote the generation prompt for your multi-model chats to ${D}/.agents/notes/2026-11-30-library-v0-generation-prompt.md, so you can read it before we curate.`,
  "",
  `It follows the structure of the retrieval paper (${D}/papers/retrieval.pdf), section 3 especially.`,
  "",
  "The question from my last message still stands: do you want the shelf grouped by year or by topic?",
  "",
  `- the full run's log: ${D}/logs/run.log`,
].join("\n");
const his = [
  "Here is the sample exam to work through tonight:",
  "",
  `![Sample Exam 4](${HIS})`,
  "",
  `The same file as a link: [the exam](${HIS}). An old draft that is gone: ![Exam 3 draft](/Users/demo/projects/ICS-51/drafts/Exam 3 draft.pdf)`,
].join("\n");
const text = q.get("his") === "1" ? his : q.get("named") === "1" ? named : q.get("before") === "1" ? before : placed;
document.title = "harness 1070";

if (q.get("phone") === "1") {
  root.classList.add("phone");
  const d = document.createElement("div");
  d.className = "md markdown";
  d.innerHTML = renderMarkdown(text, { breaks: true, localImagesAsText: true });
  root.appendChild(d);
  replyMediaInline(d, { chat: "chat-1070" });
} else {
  if (q.get("classic") === "1") {
    layout.value = "classic";
    applyLayout("classic");
  }
  (app as unknown as { connection: unknown }).connection = { workspace: D };
  app.activeSessionId = "chat-1070";
  mount(q.get("classic") === "1" ? AssistantMessageClassic : AssistantMessage, {
    target: root,
    props: { segs: [{ kind: "text", text }], streaming: false, footer: { model: "opus", usage: { input_tokens: 9000, output_tokens: 320 }, stop_reason: "end_turn" } } as never,
  });
}
flushSync();
setTimeout(() => {
  const inline = [...document.querySelectorAll("[data-reply-file]")].map((e) => e.getAttribute("data-reply-file")!.split("/").pop());
  const chips = document.querySelectorAll(".md-file").length;
  const under = [...document.querySelectorAll(".cards .card.file")].map((e) => e.textContent?.trim().split(/\s+/)[1]);
  const anchored = [...document.querySelectorAll(".md-file-anchor [data-reply-file]")].map((e) => e.getAttribute("data-reply-file")!.split("/").pop());
  say(`${q.get("phone") === "1" ? "phone" : q.get("classic") === "1" ? "classic" : "jarvis"}${q.get("before") === "1" ? " (before)" : ""} · placed cards: ${inline.join(", ") || "none"} · chips: ${chips} · under paragraphs: ${anchored.join(", ") || "none"} · cards under the reply: ${under.join(", ") || "none"}`);
}, 1200);
