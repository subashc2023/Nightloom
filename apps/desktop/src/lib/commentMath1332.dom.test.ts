// @vitest-environment happy-dom
/*
 * Item 1332 (his words: "why isnt my latex formatting"). His still: a passage comment open over the box; the quoted
 * passage drew as Markdown, but his own words under it showed `$1$` raw ("…the right threshold is still $1$?").
 * The REAL Composer: his comment's formulas are typeset on the chip and, under the box he types in, in a preview —
 * the box itself and the draft (what the model receives) keep his words exactly as typed.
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
const { drafts, addComment, readDraft } = await import("./drafts.svelte");
const { commentsMessage } = await import("./passageComments");
const Composer = (await import("./Composer.svelte")).default;

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1332";
const NOTE = "so the right threshold is still $1$?";
let mounted: Record<string, unknown>[] = [];

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.activeSessionId = CHAT;
  app.events = [] as never;
  addComment(CHAT, "- the margin is set at one\n- anything under it is dropped", "reply", 1, NOTE);
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
});

async function box(): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(Composer, { target: host, props: {} }));
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
  }
  return host;
}

describe("1332: maths in his comment text", () => {
  it("typesets his formula on the collapsed chip", async () => {
    // The chip shows his first ~28 characters (item 1222's width); a formula inside them is typeset.
    drafts[CHAT].comments![0].note = "is it still $1$?";
    const host = await box();
    const n = host.querySelector(".comment-chip .comment-n")!;
    expect(n, "his words on the chip").toBeTruthy();
    const m = n.querySelector(".user-math");
    expect(m, "the formula typeset").toBeTruthy();
    expect(m!.getAttribute("data-tex")).toBe("$1$");
    expect(n.textContent).not.toContain("$1$");
  });

  it("never shows half a formula on the chip: a cut that would split one cuts before it", async () => {
    const host = await box();
    const n = host.querySelector(".comment-chip .comment-n")!;
    expect(n.textContent).not.toContain("$");
    expect(n.textContent).toContain("…");
  });

  it("previews his formula under the open card's box; the box and the draft keep his words as typed", async () => {
    const host = await box();
    (host.querySelector(".comment-open") as HTMLButtonElement).click();
    for (let i = 0; i < 3; i++) {
      flushSync();
      await tick();
    }
    const ta = host.querySelector(".comment-edit textarea") as HTMLTextAreaElement;
    expect(ta.value, "the box is never typeset").toBe(NOTE);
    const pv = host.querySelector("[data-comment-preview]");
    expect(pv, "the preview").toBeTruthy();
    expect(pv!.querySelector(".user-math")?.getAttribute("data-tex")).toBe("$1$");
    const c = readDraft(CHAT).comments![0];
    expect(c.note).toBe(NOTE);
    expect(commentsMessage(readDraft(CHAT).comments!, "")).toContain(NOTE);
  });

  it("shows no preview when his comment has no maths", async () => {
    drafts[CHAT].comments![0].note = "plain words, $5 off";
    const host = await box();
    (host.querySelector(".comment-open") as HTMLButtonElement).click();
    for (let i = 0; i < 3; i++) {
      flushSync();
      await tick();
    }
    expect(host.querySelector(".comment-edit textarea")).toBeTruthy();
    expect(host.querySelector("[data-comment-preview]")).toBeNull();
  });
});
