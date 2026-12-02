// Item 1082 (+1071) harness — see selectall1082.html.
import "../src/app.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import { mount, flushSync, tick } from "svelte";
import { app } from "../src/lib/state.svelte";
import { addComment, setCommentNote, setDraftText } from "../src/lib/drafts.svelte";
import { setLayout } from "../src/lib/layout.svelte";
import { composerFormat } from "../src/lib/composerFormat.svelte";
import { installSelectScope } from "../src/lib/selectScope";

const h = new URLSearchParams(location.hash.slice(1));
const cap = document.getElementById("cap")!;
(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = { invoke: async () => null, transformCallback: () => 0 };
installSelectScope();

const PASSAGE = "A split test (prompts/split_test_prompt.md). For each prompt, the two arms run on the same inputs.";
const TYPED = h.get("quote") === "0" ? "Let's still" : `> ${PASSAGE}\n\nLet's still`;

// snap's offscreen window never runs rAF; CodeMirror measures (and draws its selection) in rAF.
window.requestAnimationFrame = (cb: FrameRequestCallback) => setTimeout(() => cb(performance.now()), 16) as unknown as number;
window.cancelAnimationFrame = (id: number) => clearTimeout(id);
// …and its window is never key, so the page never has focus: CodeMirror paints its selection only when focused.
Document.prototype.hasFocus = () => true;
let rafs = 0;
const rafTick = () => { rafs++; if (rafs < 1000) requestAnimationFrame(rafTick); };
requestAnimationFrame(rafTick);
async function main(): Promise<void> {
  setLayout(h.get("layout") === "classic" ? "classic" : "filament");
  composerFormat.on = h.get("fmt") === "1";
  app.activeSessionId = "chat-a";
  app.sessions = [{ id: "chat-a", title: "A chat" }] as unknown as typeof app.sessions;
  app.connection = { engine: "claude-code", workspace: "/tmp" } as unknown as typeof app.connection;
  (app as unknown as { events: unknown[] }).events = [{ kind: "x" }];
  const { draftKey } = await import("../src/lib/drafts.svelte");
  let props: Record<string, unknown> = {};
  let key = draftKey(app.activeSessionId, app.project?.id, app.pendingMode, app.pendingThread);
  if (h.get("aside") === "1") {
    const { draftAside } = await import("../src/lib/state.svelte");
    const { asideDraftKey } = await import("../src/lib/asides");
    const a = draftAside({ text: PASSAGE, role: "assistant", ordinal: 2 }, null)!;
    a.draft = false;
    key = asideDraftKey(a);
    props = { aside: a };
  }
  setDraftText(key, TYPED);
  if (h.get("comment") !== "0" && h.get("aside") !== "1") {
    const id = addComment(key, PASSAGE, "reply", 2);
    setCommentNote(key, id, "yeah this sounds worth it");
  }
  const { default: Composer } = await import("../src/lib/Composer.svelte");
  mount(Composer, { target: document.getElementById("root")!, props });
  flushSync();
  await tick();
  await new Promise((r) => setTimeout(r, 300));
  const box = (document.querySelector(".composer .cm-content") ?? document.querySelector(".composer .ta-wrap textarea")) as HTMLElement | null;
  if (h.get("focus") === "chip" || h.get("press")) {
    // His press on the comment chip's row (not a button) — or `press=<selector>`, any spot around the box — then ⌘A
    // with the focus on nothing.
    document.querySelector(h.get("press") ?? ".comment-k")?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    (document.activeElement as HTMLElement | null)?.blur();
  } else box?.focus();
  const ev = new KeyboardEvent("keydown", { key: "a", code: "KeyA", metaKey: true, bubbles: true, cancelable: true });
  const target = (document.activeElement ?? document.body) as HTMLElement;
  target.dispatchEvent(ev);
  const keyTaken = ev.defaultPrevented;
  // The Edit menu's Select All runs only when the page let the key go.
  let menu = "skipped";
  if (!keyTaken) menu = String(document.execCommand("selectAll"));
  await new Promise((r) => setTimeout(r, 200));
  const t = box instanceof HTMLTextAreaElement ? box : null;
  const sel = t ? `${t.selectionStart}-${t.selectionEnd} of ${t.value.length}` : `page "${(document.getSelection()?.toString() ?? "").length}" chars, cm sel layers ${document.querySelectorAll(".cm-selectionBackground").length} (layer el ${document.querySelectorAll(".cm-selectionLayer").length}, cursors ${document.querySelectorAll(".cm-cursor").length}, focused ${document.querySelectorAll(".cm-focused").length}, raf ${rafs})`;
  cap.textContent = `fmt=${h.get("fmt") ?? "0"} comment=${h.get("comment") ?? "1"} quote=${h.get("quote") ?? "1"} aside=${h.get("aside") ?? "0"} · focus on ${target.tagName}.${[...target.classList].join(".")} · key prevented=${keyTaken} · menu selectAll=${menu} · box sel ${sel} · active ${document.activeElement?.tagName}`;
}
void main();
