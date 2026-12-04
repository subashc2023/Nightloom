// Item 1153 harness — see rewound1153.html.
import "../src/app.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import { mount, flushSync, tick } from "svelte";
import { app, rewindTo } from "../src/lib/state.svelte";
import { setLayout } from "../src/lib/layout.svelte";
import RewoundFilesCard from "../src/lib/RewoundFilesCard.svelte";

const h = new URLSearchParams(location.hash.slice(1)) ;
const q = (window as unknown as { __h9q?: string }).__h9q;
const which = (q ? new URLSearchParams(q) : h).get("case") ?? "his";
const cap = document.getElementById("cap")!;
const P = "/Users/s/Documents/ICS-51";
const THREAD = `${P}/.agents/threads/midterm-studying`;
const NOSNAP = { git: true, root: P, start: null, end: null, now: null, files: [], note: "x" };
const SNAP = {
  git: true, root: P, start: "S", end: "E", now: "N", note: null,
  files: [
    { path: "notes/lab3.md", how: "modified", since: false },
    { path: ".agents/threads/midterm-studying/thread.md", how: "modified", since: false },
    { path: "notes/scratch.md", how: "added", since: false },
  ],
};
const cmds: string[] = [];
(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
  invoke: async (cmd: string, args: Record<string, unknown>) => {
    cmds.push(cmd);
    if (cmd === "rewind") return [...app.events, { event: "rewind", to: 2, at: AT }];
    if (cmd === "rewind_files") return which === "snap" ? SNAP : NOSNAP;
    if (cmd === "canonical_paths") return args.paths;
    if (cmd === "restore_rewound_files") {
      const added = args.added as string[];
      return { restored: args.paths, aside: { folder: "/x", moved: added.map((p) => ({ from: `${P}/${p}`, to: `/x/${p}` })), skipped: [] }, skipped: [], after: "A", before: "B", kept: [] };
    }
    return null;
  },
  transformCallback: () => 0,
};
const AT = "2026-12-04T08:00:00Z";
let n = 0;
const write = (path: string) => [
  { event: "assistant_message", model: "m", blocks: [{ type: "tool_use", id: `t${++n}`, name: "Write", input: { file_path: path, content: "x" } }], stop_reason: null, usage: { input_tokens: 0, output_tokens: 0 }, at: AT },
  { event: "tool_result", tool_use_id: `t${n}`, name: "Write", content: `The file ${path} has been updated`, is_error: false, at: AT },
];
const bash = (command: string) => ({ event: "assistant_message", model: "m", blocks: [{ type: "tool_use", id: `t${++n}`, name: "Bash", input: { command } }], stop_reason: null, usage: { input_tokens: 0, output_tokens: 0 }, at: AT });

async function main(): Promise<void> {
  setLayout("filament");
  app.activeSessionId = "chat-a";
  app.connection = { engine: "claude-code", workspace: P } as unknown as typeof app.connection;
  const head = [{ event: "session_created", id: "chat-a", at: AT }, { event: "user_message", text: "a. physical add is like 2^31", at: AT }, { event: "user_message", text: "And Ill take the test thing in the morning", at: AT }];
  const his = [`${P}/files/homework/homework8.md`, `${P}/notes/lab3-plan.md`];
  const many = [...his, `${P}/files/labs/lab3.asm`, `${P}/files/labs/lab3_test.asm`, `${P}/memory/course-progress.md`, `${P}/stats67-hw5/answers/question-4-final-draft-with-a-long-name.md`];
  const body =
    which === "book" || which === "snap"
      ? [bash(`cd ${P} && printf x >> ${THREAD}/thread.md && printf y >> ${THREAD}/log.md`)]
      : (which === "many" ? many : his).flatMap(write);
  (app as unknown as { events: unknown[] }).events = [...head, ...body];
  await rewindTo(2, true);
  for (let i = 0; i < 30; i++) await Promise.resolve();
  mount(RewoundFilesCard, { target: document.getElementById("root")! });
  flushSync();
  if (which === "ticked") {
    const box = document.querySelectorAll<HTMLInputElement>("#root input")[1];
    box.checked = true;
    box.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
  }
  await tick();
  flushSync();
  cap.textContent = `case=${which} · card: ${document.querySelector("[data-rewound-card]") ? "shown" : "none"} · line: ${JSON.stringify(app.toasts.map((t) => t.text + (t.action ? ` [${t.action.label}]` : "")))}${h.get("debug") || (q ?? "").includes("debug") ? ` · calls: ${cmds.join(",")} · err: ${app.error}` : ""}`;
}
void main();
