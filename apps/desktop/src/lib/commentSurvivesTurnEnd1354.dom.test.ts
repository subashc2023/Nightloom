// @vitest-environment happy-dom
/*
 * Item 1354 (his words: "Bro it jus deleted my comment / I was in the process of typing a comment / While a emssage
 * was sresponding / adn the second the ai finished its response my shit wsa gone"). Every turn's end runs
 * `settleInjected`, which dropped any draft with no text, chip or held row — comments were not counted, so a box
 * holding only a half-typed comment lost its whole draft (recovered from the WAL, 2026-12-18 2:49 PM). The REAL
 * Composer: he opens a comment, types into it with the box empty, the reply ends; the words are still there, on
 * screen and in the store that a quit writes. Also every other "entry empties" path (`isEmptyDraft`).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const d = await import("./drafts.svelte");
const { requestCommentFocus } = await import("./commentRequest.svelte");
const Composer = (await import("./Composer.svelte")).default;

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1354";
const WORDS = "isnt there a way to like have it auto kill runtime if it runs into an error? or is that bad cuz then we cant debug";
let mounted: Record<string, unknown>[] = [];

beforeEach(() => {
  for (const k of Object.keys(d.drafts)) delete d.drafts[k];
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code", contextLimit: 1_000_000 } as never;
  app.events = [
    { event: "user_message", text: "run the FP8 cells", at: new Date().toISOString() },
    { event: "assistant_message", blocks: [{ type: "text", text: "One caveat: if cell 2b fails, Colab cancels everything after it." }], at: new Date().toISOString() },
  ] as never;
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  app.connection = null;
});

async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
  }
}

describe("1354: a reply ending keeps a half-typed comment", () => {
  it("types into an open comment with the box empty; the turn ends; the words stay on screen and in the store", async () => {
    const host = document.createElement("div");
    document.body.append(host);
    mounted.push(mount(Composer, { target: host, props: {} }));
    await settle();
    const id = d.addComment(CHAT, "One caveat: if cell 2b fails, Colab cancels everything after it.", "reply", 1);
    requestCommentFocus(CHAT, id);
    await settle();
    const ta = host.querySelector<HTMLTextAreaElement>(".comment-ta");
    expect(ta, "the comment's text field").toBeTruthy();
    ta!.value = WORDS;
    ta!.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();
    expect(d.readDraft(CHAT).text, "the box itself is empty").toBe("");

    // The reply finishes: what every turn's end runs (state.svelte.ts, runInChat and the main send's finally).
    d.settleInjected("turn-1354", []);
    await settle();

    expect(d.drafts[CHAT], "the chat's draft still exists").toBeTruthy();
    expect(d.draftComments(CHAT).map((c) => c.note)).toEqual([WORDS]);
    expect(host.querySelector<HTMLTextAreaElement>(".comment-ta")?.value, "still in the open comment").toBe(WORDS);
    // And it is what a quit writes.
    const stored = JSON.parse(d.serializeDrafts(d.drafts)) as Record<string, { comments?: { note: string }[] }>;
    expect(stored[CHAT]?.comments?.[0]?.note).toBe(WORDS);
  });
});

describe("1354: no queue path drops a comments-only draft", () => {
  const withComment = (key: string) => d.addComment(key, "a passage", "reply", 1, "half-typed");
  const held = (key: string) => d.enqueueMessage(key, "held", []);

  it("isEmptyDraft counts comments", () => {
    expect(d.isEmptyDraft({ text: "", attachments: [], queue: [], comments: [] })).toBe(true);
    expect(d.isEmptyDraft({ text: "", attachments: [], queue: [], comments: [{ id: 1, quote: "q", source: "reply", ordinal: 1, note: "" }] })).toBe(false);
  });
  it("shiftQueue (the drain after a turn)", () => {
    withComment(CHAT);
    held(CHAT);
    d.shiftQueue(CHAT);
    expect(d.draftComments(CHAT)[0]?.note).toBe("half-typed");
  });
  it("dropQueued", () => {
    withComment(CHAT);
    const q = held(CHAT);
    d.dropQueued(CHAT, q.id);
    expect(d.draftComments(CHAT)[0]?.note).toBe("half-typed");
  });
  it("markDelivered (a row the running turn took)", () => {
    withComment(CHAT);
    const q = held(CHAT);
    d.markInjected(CHAT, q.id, { id: "u-1", turn: "t-1" });
    expect(d.markDelivered("u-1")).toBe(true);
    expect(d.draftComments(CHAT)[0]?.note).toBe("half-typed");
  });
  it("settleInjected across every key, the chat on screen or not", () => {
    withComment("other-chat");
    d.settleInjected("t-2", []);
    expect(d.draftComments("other-chat")[0]?.note).toBe("half-typed");
  });
  it("moveQueue (a pending chat's queue follows the chat it made)", () => {
    withComment("new:p:chat");
    held("new:p:chat");
    d.moveQueue("new:p:chat", "made-chat");
    expect(d.draftComments("new:p:chat")[0]?.note).toBe("half-typed");
  });
});
