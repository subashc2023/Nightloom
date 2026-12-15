// @vitest-environment happy-dom
/*
 * Item 1054 (his words: "why … isnt there an x on the question as soon as it's an Aside"): an aside's turn-end
 * question is the chat's own card (TurnAskHost → TurnAsk) drawn in the aside's transcript, with 1032's X,
 * "1 question dismissed · show", Undo and the kept half-typed answer — keyed to the aside, not the chat — and
 * the aside's next follow-up tells the model the question was dismissed. Both looks (Jarvis and Classic) draw
 * the aside through AsideTranscript, so the real AsideTranscript is mounted here.
 *
 * The other card kinds an aside can show (AskUserQuestion's form, a tool's permission card, Playwright's,
 * the secret request) are drawn by ApprovalPrompt in the aside as in the chat (item 919): the same component,
 * so the same controls — asideParity919.test.ts holds that (`source.approvals`).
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
const { dismissedAsks, isDismissed, takeDismissNote } = await import("./askDismiss.svelte");
const { asideAskKey, chatOfDismissKey, loadDismissed } = await import("./askDismiss");
const AsideTranscript = (await import("./AsideTranscript.svelte")).default;
const asidesState = (await import("./state/asides.svelte.ts?raw")).default as string;

const Q = "Should the aside read the three in full?";
const REPLY = `Here is where it stands.

<ask>
${Q}
- Yes, read them now
- No, leave it
</ask>`;
const CHAT = "chat-1054";

function aside() {
  return {
    id: 4,
    uid: "uid-1054",
    quote: null,
    draft: false,
    anchor: null,
    turns: [{ seq: 41, question: "what next?", partial: REPLY, answer: REPLY, error: null, cancelled: false, cacheRead: 0, startedAt: 1 }],
  } as never;
}

let root: ReturnType<typeof mount> | null = null;
async function draw(a = aside()) {
  app.asides = [a];
  root = mount(AsideTranscript, { target: document.body, props: { aside: a, open: true, owner: CHAT, frame: "full", scrollKey: "t1054" } as never });
  flushSync();
  await tick();
  flushSync();
}
const card = () => document.body.querySelector<HTMLElement>(".turn-ask");
const KEY = asideAskKey(CHAT, { id: 4, uid: "uid-1054" });

beforeEach(() => {
  localStorage.clear();
  for (const k of Object.keys(dismissedAsks)) delete dismissedAsks[k];
  app.activeSessionId = CHAT;
  app.events = [];
  app.toasts = [];
  document.body.innerHTML = "";
});
afterEach(() => {
  if (root) unmount(root);
  root = null;
  app.asides = [];
});

describe("1054: the question card and its X in an aside", () => {
  it("an aside's turn-end question is the chat's card, with the X", async () => {
    await draw();
    expect(card()).not.toBeNull();
    expect(card()!.textContent).toContain(Q);
    expect(card()!.querySelector(".ta-x")).not.toBeNull();
    // Inside the aside's own transcript, so its reply's <ask> box reads "live" (the card shows it once).
    expect(card()!.closest(".transcript")).not.toBeNull();
  });

  it("X hides it in this aside only (not the chat), kept; show and Undo bring it back with the half-typed words", async () => {
    await draw();
    const ta = document.body.querySelector<HTMLTextAreaElement>(".turn-ask textarea.aq-otherin")!;
    ta.value = "half-typed in the aside";
    ta.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    card()!.querySelector<HTMLButtonElement>(".ta-x")!.click();
    flushSync();
    expect(card()).toBeNull();
    const line = document.body.querySelector<HTMLElement>(".ta-dismissed")!;
    expect(line.textContent).toContain("1 question dismissed");
    expect(line.hasAttribute("data-turn-ask")).toBe(true);
    expect(isDismissed(KEY, { question: Q })).toBe(true);
    expect(isDismissed(CHAT, { question: Q })).toBe(false);
    expect(loadDismissed(localStorage)[KEY]?.question).toBe(Q);
    // Undo on the toast.
    const toast = app.toasts.at(-1) as { action?: { label: string; run: () => void } } | undefined;
    expect(toast?.action?.label).toBe("Undo");
    toast!.action!.run();
    flushSync();
    expect(card()).not.toBeNull();
    expect(document.body.querySelector<HTMLTextAreaElement>(".turn-ask textarea.aq-otherin")!.value).toBe("half-typed in the aside");
    // X again, then the line's show.
    card()!.querySelector<HTMLButtonElement>(".ta-x")!.click();
    flushSync();
    document.body.querySelector<HTMLButtonElement>(".ta-d-show")!.click();
    flushSync();
    expect(card()).not.toBeNull();
    expect(document.body.querySelector<HTMLTextAreaElement>(".turn-ask textarea.aq-otherin")!.value).toBe("half-typed in the aside");
  });

  it("a remount (a tab switch, a reload) keeps it dismissed", async () => {
    await draw();
    card()!.querySelector<HTMLButtonElement>(".ta-x")!.click();
    flushSync();
    unmount(root!);
    root = null;
    document.body.innerHTML = "";
    await draw();
    expect(card()).toBeNull();
    expect(document.body.querySelector(".ta-dismissed")).not.toBeNull();
  });

  it("no card once he has written after it, or while the aside runs", async () => {
    const a = aside() as unknown as { turns: unknown[] };
    a.turns.push({ seq: 42, question: "never mind", partial: "ok", answer: "ok", error: null, cancelled: false, cacheRead: 0, startedAt: 2 });
    await draw(a as never);
    expect(card()).toBeNull();
  });

  it("the model is told: the dismissal is keyed to the aside and taken once by its next follow-up", () => {
    expect(chatOfDismissKey(KEY)).toBe(CHAT);
    expect(chatOfDismissKey(CHAT)).toBe(CHAT);
    dismissedAsks[KEY] = { question: Q, options: [], index: 1, at: 0 };
    const n = takeDismissNote(KEY);
    expect(n?.text).toContain("dismissed your last question");
    expect(takeDismissNote(KEY)).toBeNull();
    // followUpAside appends it after his words (the question shown stays his).
    // Item 1274: keyed by the aside's own chat (`host.chat`), whatever chat is open.
    expect(asidesState).toMatch(/takeDismissNote\(asideAskKey\(host\.chat, a\)\)/);
  });
});
