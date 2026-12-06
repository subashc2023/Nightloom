// @vitest-environment happy-dom
/*
 * Item 1192d (asides mirror the main chat; his blocker 2500 "sure"): the last Mac aside gaps, on the real
 * AsideTranscript —
 *   - Ask aside on a passage selected inside an aside opens a new aside beside it (a sibling off the chat), quoting
 *     the passage with the aside it came from carried, so the model can read a conversation the chat never had;
 *   - the same passage is held in the aside's own box when the focus goes there (the chat's item 694);
 *   - an aside's Rewind puts back the files its rewound exchanges changed (files it made go to the trash) and draws
 *     the chat's Files card, in the aside, for what nothing could put back.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
const calls: { cmd: string; args: Record<string, unknown> }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    if (cmd === "set_aside_files") {
      const paths = (args.paths as string[]) ?? [];
      return { folder: "/trash/rewound", moved: paths.map((p) => ({ from: p, to: `/trash/rewound${p}` })), skipped: [] };
    }
    throw new Error("no backend");
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { asideDraftKey } = await import("./asides");
const { heldPassage } = await import("./heldPassage.svelte");
const { asideQuestion, quoteLabel } = await import("./asideQuote");
const { rewindAsideWithUndo } = await import("./asideRewind.svelte");
const AsideTranscript = (await import("./AsideTranscript.svelte")).default;

const REPLY = "The scorer runs once per patch today, after the tests, so a patch that fails the build is never scored.";
const CHAT = "chat-1192d";
const A = { id: 9, uid: "uid-1192d" };

function aside(segments?: unknown[]) {
  return {
    ...A,
    quote: { text: "the scorer", role: "assistant", ordinal: 3 },
    draft: false,
    anchor: null,
    turns: [
      { seq: 61, question: "why?", partial: REPLY, answer: REPLY, error: null, cancelled: false, cacheRead: 0, startedAt: 1, ...(segments ? { segments } : {}) },
    ],
  } as never;
}

let root: ReturnType<typeof mount> | null = null;
async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
}
const rect = (top: number, h: number) => ({ top, bottom: top + h, left: 10, right: 610, width: 600, height: h, x: 10, y: top, toJSON: () => ({}) }) as DOMRect;
const origRange = Range.prototype.getBoundingClientRect;
const origEl = Element.prototype.getBoundingClientRect;

beforeEach(() => {
  localStorage.clear();
  calls.length = 0;
  app.activeSessionId = CHAT;
  app.events = [];
  app.connection = { engine: "claude-code", workspace: "/p" } as never;
  app.rewoundWrites = null;
  heldPassage.value = null;
  document.body.innerHTML = "";
  Range.prototype.getBoundingClientRect = () => rect(300, 20);
  Element.prototype.getBoundingClientRect = () => rect(0, 600);
});
afterEach(() => {
  if (root) unmount(root);
  root = null;
  app.asides = [];
  Range.prototype.getBoundingClientRect = origRange;
  Element.prototype.getBoundingClientRect = origEl;
});

/** Mount the aside (card frame) in a frame that also holds a stand-in for its box, and select a passage of its reply. */
async function mountAndSelect(a: unknown): Promise<HTMLTextAreaElement> {
  const frame = document.createElement("div");
  const host = document.createElement("div");
  const box = document.createElement("div");
  box.dataset.dropBox = "aside";
  box.innerHTML = '<div class="ta-wrap"><textarea></textarea></div>';
  frame.append(host, box);
  document.body.append(frame);
  root = mount(AsideTranscript, { target: host, props: { aside: a, open: true, owner: CHAT, frame: "compact", scrollKey: "t1192d" } as never });
  await settle();
  const md = [...document.querySelectorAll(".markdown")].find((m) => (m.textContent ?? "").includes("never scored"));
  expect(md, "the aside's reply is drawn").toBeTruthy();
  const w = document.createTreeWalker(md!, NodeFilter.SHOW_TEXT);
  let node: Text | null = null;
  for (let n = w.nextNode(); n; n = w.nextNode()) if ((n.textContent ?? "").includes("never scored")) node = n as Text;
  const i = node!.textContent!.indexOf("a patch that fails");
  const r = document.createRange();
  r.setStart(node!, i);
  r.setEnd(node!, i + "a patch that fails the build".length);
  const s = document.getSelection()!;
  s.removeAllRanges();
  s.addRange(r);
  document.dispatchEvent(new Event("selectionchange"));
  await settle();
  return box.querySelector("textarea")!;
}

describe("1192d: Ask aside inside an aside, and its held passage (blocker 2500)", () => {
  it("the pill offers Ask aside; it opens a new aside beside it quoting the passage, the aside carried", async () => {
    const a = aside();
    app.asides = [a];
    await mountAndSelect(a);
    const buttons = [...document.querySelectorAll<HTMLButtonElement>(".aside-pill .pill-btn")];
    const labels = buttons.map((b) => (b.textContent ?? "").replace(/\s+/g, " ").trim());
    expect(labels.some((l) => l.startsWith("Ask aside")), labels.join(" | ")).toBe(true);
    expect(labels).toContain("Reply");
    expect(labels).toContain("Comment");
    buttons.find((b) => /Ask aside/.test(b.textContent ?? ""))!.click();
    await settle();
    expect(app.asides).toHaveLength(2);
    const sib = app.asides[1]!;
    expect(sib.draft).toBe(true);
    expect(sib.anchor).toBeNull();
    expect(sib.quote?.text).toBe("a patch that fails the build");
    expect(sib.quote?.aside?.quote?.text).toBe("the scorer");
    expect(sib.quote?.aside?.prior).toEqual([{ question: "why?", answer: REPLY }]);
    expect(quoteLabel(sib.quote!, "card")).toBe("the aside's 1st answer");
    // What the model reads: the side conversation first, then the passage and his question.
    const sent = asideQuestion(sib.quote!, "is that a bug?");
    expect(sent).toContain("earlier side conversation (an aside)");
    expect(sent).toContain(REPLY);
    expect(sent.indexOf(REPLY)).toBeLessThan(sent.indexOf("a patch that fails the build\n"));
    expect(sent.trim().endsWith("is that a bug?")).toBe(true);
  });

  it("clicking into the aside's own box holds the passage there, carrying the aside", async () => {
    const a = aside();
    app.asides = [a];
    const ta = await mountAndSelect(a);
    expect(document.querySelector(".aside-pill")).toBeTruthy();
    ta.focus();
    document.getSelection()!.removeAllRanges();
    document.dispatchEvent(new Event("selectionchange"));
    await settle();
    const h = heldPassage.value;
    expect(h?.key).toBe(asideDraftKey(A as never));
    expect(h?.quote.text).toBe("a patch that fails the build");
    expect(h?.quote.aside?.prior[0]?.answer).toBe(REPLY);
    expect(h?.anchor).toBeNull();
  });
});

describe("1192d: an aside's Rewind puts its files back, and its Files card is drawn in the aside", () => {
  it("files it made go to the trash; a shell write nothing can undo is asked about in the aside's card", async () => {
    const segs = [
      { kind: "tool", call: { id: "toolu_W", name: "Write", input: { file_path: "/p/new.md", content: "x" }, result: { content: "File created successfully at: /p/new.md", is_error: false } } },
      { kind: "tool", call: { id: "toolu_B", name: "Bash", input: { command: "echo hi > /p/log.txt" }, result: { content: "", is_error: false } } },
      { kind: "text", text: REPLY },
    ];
    const a = aside(segs);
    app.asides = [a];
    expect(rewindAsideWithUndo(a, 0)).toBe(true);
    await settle();
    const moved = calls.find((c) => c.cmd === "set_aside_files");
    expect(moved?.args.paths).toEqual(["/p/new.md"]);
    expect(app.rewoundWrites?.aside).toBe(A.uid);
    expect(app.rewoundWrites?.files.map((f) => f.path)).toEqual(["/p/log.txt"]);
    // Drawn in this aside (its own card), as the chat draws its own.
    root = mount(AsideTranscript, { target: document.body, props: { aside: a, open: true, owner: CHAT, frame: "full", scrollKey: "t1192d-r" } as never });
    await settle();
    const card = document.querySelector("[data-rewound-card]");
    expect(card, "the aside draws its Files card").toBeTruthy();
    expect(card!.textContent).toContain("log.txt");
  });
});
