// Item 1071 harness — see grip1071.html.
import "../src/app.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import { mount, flushSync, tick } from "svelte";
import { app } from "../src/lib/state.svelte";
import { addComment, setCommentNote, setDraftText } from "../src/lib/drafts.svelte";
import { setLayout } from "../src/lib/layout.svelte";
import { handoff } from "../src/lib/handoff.svelte";
import { fold, unfold } from "../src/lib/handoffFold.svelte";

const h = new URLSearchParams(location.hash.slice(1));
const cap = document.getElementById("cap")!;
(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = { invoke: async () => null, transformCallback: () => 0 };
// snap's offscreen window never runs rAF.
window.requestAnimationFrame = (cb: FrameRequestCallback) => setTimeout(() => cb(performance.now()), 16) as unknown as number;
window.cancelAnimationFrame = (id: number) => clearTimeout(id);
const PASSAGE = "A split test (prompts/split_test_prompt.md). For each prompt, the two arms run on the same inputs.";

const r = (sel: string) => {
  const e = document.querySelector(sel);
  if (!e) return "-";
  const b = e.getBoundingClientRect();
  return `${Math.round(b.top)}..${Math.round(b.bottom)}`;
};

async function main(): Promise<void> {
  setLayout(h.get("layout") === "classic" ? "classic" : "filament");
  app.activeSessionId = "chat-a";
  app.sessions = [{ id: "chat-a", title: "A chat" }] as unknown as typeof app.sessions;
  app.connection = { engine: "claude-code", workspace: "/tmp", contextLimit: 1_000_000 } as unknown as typeof app.connection;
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
  setDraftText(key, "After each tool output, keep the facts that some principle finds highly applicable.");
  if (h.get("comment") === "1" && h.get("aside") !== "1") setCommentNote(key, addComment(key, PASSAGE, "reply", 2), "yeah this sounds worth it");
  const banner = h.get("banner") ?? "mini";
  if (banner !== "none") {
    Object.assign(handoff, { chat: "chat-a", stage: "due", fill: 0.31, used: 310_000, limit: 1_000_000 });
    // The fold is kept per chat (localStorage): set it both ways.
    if (banner === "mini") fold("chat-a", "due");
    else unfold("chat-a");
  }
  const { default: Composer } = await import("../src/lib/Composer.svelte");
  mount(Composer, { target: document.getElementById("root")!, props });
  flushSync();
  await tick();
  await new Promise((res) => setTimeout(res, 300));
  const card = document.querySelector(".composer .card")!.getBoundingClientRect();
  const x = card.left + card.width / 2 + 120;
  const at = (y: number) => {
    const e = document.elementFromPoint(x, y);
    return e?.classList.contains("handle") ? "bar" : `${e?.tagName.toLowerCase()}.${[...(e?.classList ?? [])].join(".")}`;
  };
  const top = Math.round(card.top);
  // A real hover, for the shot: the strip's own :hover cannot be faked, so its lit look is drawn by class.
  if (h.get("hover") === "1") document.querySelector(".grip-lane .handle")?.classList.add("dragging");
  cap.textContent =
    `banner=${banner} comment=${h.get("comment") ?? "0"} aside=${h.get("aside") ?? "0"} · banner ${r(".composer .handoff")} · chips ${r(".composer .comments-wrap")} · lane ${r(".composer .grip-lane")} · strip ${r(".composer .grip-lane .handle")} · card top ${top}\n` +
    `at x=${Math.round(x)}: y=card-12 ${at(top - 12)} · card-6 ${at(top - 6)} · card-3 ${at(top - 3)} · card+4 ${at(top + 4)} · card+7 ${at(top + 7)} · card+12 ${at(top + 12)}`;
}
main().catch((e) => (cap.textContent = "main: " + String(e?.stack ?? e)));
