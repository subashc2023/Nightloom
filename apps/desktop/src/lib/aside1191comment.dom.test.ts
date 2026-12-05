// @vitest-environment happy-dom
/*
 * Item 1191 (his words, 2026-12-05: "why the fuck cant you comment on asides"): selecting text in an aside's reply
 * offered Reply alone — `canComment` was the chat's transcript only, and the aside's box dropped comments. Asides
 * mirror the main chat: the real AsideTranscript is mounted, a passage of its reply selected, and the pill must
 * offer what the main chat's offers (Reply and Comment); Comment puts the chip in the ASIDE's own box (its draft
 * key), never the chat's.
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
const { drafts, draftKey } = await import("./drafts.svelte");
const { asideDraftKey } = await import("./asides");
const AsideTranscript = (await import("./AsideTranscript.svelte")).default;

const REPLY = "The scorer runs once per patch today, after the tests, so a patch that fails the build is never scored.";
const CHAT = "chat-1191";
const A = { id: 7, uid: "uid-1191" };

function aside() {
  return {
    ...A,
    quote: null,
    draft: false,
    anchor: null,
    turns: [{ seq: 51, question: "why?", partial: REPLY, answer: REPLY, error: null, cancelled: false, cacheRead: 0, startedAt: 1 }],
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
  app.activeSessionId = CHAT;
  app.events = [];
  app.connection = { engine: "claude-code" } as never;
  document.body.innerHTML = "";
  // happy-dom lays nothing out: the passage is a line inside a 600 px viewport, as on screen.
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

describe("1191: an aside's reply takes comments, as the main chat's does", () => {
  it("selecting a passage offers Reply and Comment; Comment lands in the aside's own box", async () => {
    const a = aside();
    app.asides = [a];
    root = mount(AsideTranscript, { target: document.body, props: { aside: a, open: true, owner: CHAT, frame: "full", scrollKey: "t1191" } as never });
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
    const buttons = [...document.querySelectorAll<HTMLButtonElement>(".aside-pill .pill-btn")];
    const labels = buttons.map((b) => (b.textContent ?? "").replace(/\s+/g, " ").trim());
    expect(labels).toContain("Reply");
    expect(labels).toContain("Comment");
    buttons.find((b) => /Comment/.test(b.textContent ?? ""))!.click();
    await settle();
    const own = drafts[asideDraftKey(A)]?.comments ?? [];
    expect(own.map((c) => c.quote)).toEqual(["a patch that fails the build"]);
    const chat = drafts[draftKey(CHAT, undefined, undefined, undefined)]?.comments ?? [];
    expect(chat).toHaveLength(0);
  });
});
