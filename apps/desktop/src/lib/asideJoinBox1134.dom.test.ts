// @vitest-environment happy-dom
/*
 * Item 1134, review 2 finding 1: the aside BOX's send, not only the state module. The REAL Composer, mounted on an
 * aside whose answer has shown no text yet: he types and presses Return → one exchange asks both questions, in
 * order, and no queued row is left. (At cc9750a7 the join sat after the busy path's enqueue and never ran: this
 * would have shown a queued row.)
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
  Object.defineProperty(navigator, "platform", { value: "MacIntel", configurable: true });
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
// An answer that never ends until the test says so: the exchange stays "asking".
const pending = vi.hoisted(() => new Map<number, (v: unknown) => void>());
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  askAside: vi.fn((_text: string, seq: number) => new Promise((res) => pending.set(seq, res))),
  cancelAside: vi.fn(async () => null),
}));

await import("./asides.svelte");
const { app, askAside, asideAsking, draftAside } = await import("./state.svelte");
const { drafts, readDraft } = await import("./drafts.svelte");
const { asideDraftKey } = await import("./asides");
const { composerFormat } = await import("./composerFormat.svelte");
const api = await import("./api");
const Composer = (await import("./Composer.svelte")).default;

const quote = { text: "passage 2", role: "assistant" as const, ordinal: 2 };
let mounted: Record<string, unknown>[] = [];
const swallow = (e: PromiseRejectionEvent) => e.preventDefault?.();

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  pending.clear();
  composerFormat.on = false;
  app.asides = [];
  app.aside = null;
  app.toasts = [];
  app.activeSessionId = "chat-A";
  app.connection = {
    provider: "claude-code", model: "default", thinking: "off", tools: false, contextLimit: null, price: null, mcp: [],
    reviewers: [], workspace: "/tmp", search: null, knowledge: null, engine: "claude-code", agent: null,
  } as never;
  vi.mocked(api.askAside).mockClear();
  vi.mocked(api.cancelAside).mockClear();
  document.body.innerHTML = "";
  window.addEventListener("unhandledrejection", swallow as never);
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  window.removeEventListener("unhandledrejection", swallow as never);
});

async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
}
const box = () => document.querySelector("textarea[data-own-undo]") as HTMLTextAreaElement;
function type(s: string): void {
  const ta = box();
  ta.focus();
  for (const ch of s) {
    ta.dispatchEvent(new InputEvent("beforeinput", { bubbles: true, cancelable: true, inputType: "insertText", data: ch }));
    const at = ta.selectionStart;
    ta.value = ta.value.slice(0, at) + ch + ta.value.slice(ta.selectionEnd);
    ta.selectionStart = ta.selectionEnd = at + 1;
    ta.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: ch }));
  }
  flushSync();
}
function key(k: string): void {
  box().dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
  flushSync();
}

describe("1134: the aside box's Return before any text arrives", () => {
  // Item 1273: on the Claude Code engine an aside is pinned (its own session), and its running answer takes the
  // message on stdin as the chat's turn does — no stop and restart; the row waits, handed in, until it is read.
  it("a pinned aside's answer is never restarted: the message is handed in, no stop", async () => {
    const d = draftAside(quote, null)!;
    void askAside("why is the test red?", d.quote, d, {});
    await settle();
    const a = app.asides.find((x) => x === d) ?? d;
    expect(asideAsking(a)?.pinned).toBe(true);
    mounted.push(mount(Composer, { target: document.body, props: { aside: a } as never }));
    await settle();
    type("and which commit broke it?");
    key("Enter");
    await settle();
    expect(api.cancelAside).not.toHaveBeenCalled();
    expect(a.turns).toHaveLength(1);
    expect(a.turns[0]!.question).toBe("why is the test red?");
    expect(readDraft(asideDraftKey(a)).queue.map((q) => q.text)).toEqual(["and which commit broke it?"]);
    expect(box().value).toBe("");
  });

  it.skip("joins the running answer: one exchange with both questions, no queued row (legacy asides; superseded on Claude Code by 1273)", async () => {
    const d = draftAside(quote, null)!;
    void askAside("why is the test red?", d.quote, d, {});
    await settle();
    const a = app.asides.find((x) => x === d) ?? d;
    const first = asideAsking(a)!;
    expect(first).not.toBeNull();
    mounted.push(mount(Composer, { target: document.body, props: { aside: a } as never }));
    await settle();
    type("and which commit broke it?");
    key("Enter");
    await settle();
    expect(api.cancelAside).toHaveBeenCalledWith(first.seq);
    expect(a.turns).toHaveLength(1);
    expect(a.turns[0]!.question).toBe("why is the test red?\n\nand which commit broke it?");
    expect(vi.mocked(api.askAside).mock.calls).toHaveLength(2);
    expect(readDraft(asideDraftKey(a)).queue).toHaveLength(0);
    expect(document.querySelector("[data-queue-head]")).toBeNull();
    expect(box().value).toBe("");
  });
});
