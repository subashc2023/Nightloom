// @vitest-environment happy-dom
/*
 * Item 1185 (his words, 2026-12-05: "why cant i send an aside while a reply is running" "ther's no like aside
 * button in the textbox"). While the chat's turn runs, the REAL Composer offers Ask aside beside Queue; pressing it
 * opens an aside card at once (blocker 2273: it answers when the turn ends) while the main turn keeps running, and
 * the passage comments staged in the box go with the question. Council stays hidden mid-turn (blocker 243).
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
const { drafts, setDraftText, readDraft } = await import("./drafts.svelte");
const Composer = (await import("./Composer.svelte")).default;

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

let mounted: Record<string, unknown>[] = [];
async function settle(): Promise<void> {
  flushSync();
  await tick();
  flushSync();
}
async function box(props: Record<string, unknown> = {}): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(Composer, { target: host, props: props as never }));
  await settle();
  return host;
}
const askAsideBtn = (r: HTMLElement) =>
  [...r.querySelectorAll("button")].find((b) => /Ask aside/.test(b.textContent ?? "")) as HTMLButtonElement | undefined;

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.activeSessionId = "chat-1185";
  app.connection = { engine: "claude-code" } as never;
  app.events = [
    { event: "user_message", text: "hi", at: "2026-12-05T21:00:00Z" },
    { event: "assistant_message", blocks: [{ type: "text", text: "hello" }], at: "2026-12-05T21:00:05Z" },
  ] as never;
  app.asides = [];
  app.busy = true;
  app.parked = null as never;
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  app.busy = false;
  app.connection = null;
  app.asides = [];
});

describe("1185: Ask aside while the chat's reply runs", () => {
  it("the running chat's box offers Ask aside beside Queue, and no Council", async () => {
    const r = await box();
    expect([...r.querySelectorAll("button")].some((b) => b.textContent?.trim() === "Queue")).toBe(true);
    expect(askAsideBtn(r)).toBeTruthy();
    expect(r.querySelector('[aria-label="Council"]')).toBeNull();
  });

  it("pressing it opens an aside with his words and comment chip; the main turn keeps running", async () => {
    const r = await box();
    setDraftText("chat-1185", "what does hs mean");
    drafts["chat-1185"]!.comments = [{ id: 1, quote: "hs;", source: "reply", ordinal: 1, note: "this" }];
    await settle();
    const b = askAsideBtn(r)!;
    expect(b.disabled).toBe(false);
    b.click();
    for (let i = 0; i < 5; i++) await settle();
    expect(app.asides.length).toBe(1);
    const q = (app.asides[0] as { turns: { question: string }[] }).turns[0]!.question;
    expect(q).toContain("what does hs mean");
    expect(q).toContain("hs;");
    expect(app.busy).toBe(true);
    expect(readDraft("chat-1185").text).toBe("");
    expect(readDraft("chat-1185").comments ?? []).toEqual([]);
  });

  it("an aside's own box offers Ask aside while its answer runs", async () => {
    const thread = { id: 41, uid: "uid-1185", quote: null, draft: false, anchor: null, turns: [{ seq: 1, question: "q", partial: "", answer: null, error: null, cancelled: false, cacheRead: 0, startedAt: Date.now() }] } as never;
    app.asides = [thread];
    app.busy = false;
    const r = await box({ aside: thread });
    expect(askAsideBtn(r)).toBeTruthy();
  });
});
