// @vitest-environment happy-dom
/*
 * Item 1056 (his words: "for what possible fucking reason should it be that you are not able to schedule a message
 * in an aside … This is maybe the thirtieth fucking time"). Two guards:
 *
 * 1. MAIN_CONTROLS: the chat's composer controls, each found in the REAL Composer mounted as the chat's box AND as
 *    an aside's. A control missing from the aside's box fails here. WHEN YOU ADD A CONTROL TO THE CHAT'S COMPOSER,
 *    ADD ITS ROW HERE — an aside must draw it too (enabled, or disabled naming the blocker that asks him).
 * 2. ASIDE_HIDDEN's guard is asideHidden1056.test.ts.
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
const { drafts } = await import("./drafts.svelte");
const { ASIDE_PENDING } = await import("./asideControls");
const Composer = (await import("./Composer.svelte")).default;

/** The chat's composer controls: name → how to find it in a mounted box. */
const MAIN_CONTROLS: Record<string, (root: HTMLElement) => Element | null | undefined> = {
  send: (r) => r.querySelector("button.fil-send"),
  scheduleSend: (r) => r.querySelector(".sched-caret"),
  askAside: (r) => [...r.querySelectorAll("button")].find((b) => /Ask aside/.test(b.textContent ?? "")),
  council: (r) => r.querySelector('[aria-label="Council"]'),
  attach: (r) => r.querySelector('[aria-label="Attach files"]'),
};

// happy-dom rejects a cancelled animation's `finished` (the ⋯ menu's hudIn, cut short by unmount); nobody reads it.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const thread = { id: 31, uid: "uid-1056", quote: null, draft: false, anchor: null, turns: [] } as never;
let mounted: Record<string, unknown>[] = [];
async function box(props: Record<string, unknown>): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(Composer, { target: host, props: props as never }));
  flushSync();
  await tick();
  flushSync();
  return host;
}

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.activeSessionId = "chat-1056";
  app.connection = { engine: "claude-code" } as never;
  app.events = [
    { event: "user_message", text: "hi", at: "2026-11-30T23:00:00Z" },
    { event: "assistant_message", blocks: [{ type: "text", text: "hello" }], at: "2026-11-30T23:00:05Z" },
  ] as never;
  app.asides = [thread];
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  app.connection = null;
  app.asides = [];
});

describe("1056: every main-chat composer control is in an aside's box", () => {
  for (const [name, find] of Object.entries(MAIN_CONTROLS)) {
    it(`${name}: in the chat's box and in the aside's`, async () => {
      const main = await box({});
      expect(find(main), `${name} missing from the chat's box (fix the finder)`).toBeTruthy();
      const side = await box({ aside: thread });
      expect(find(side), `${name} missing from the aside's box — asides mirror the chat`).toBeTruthy();
    });
  }

  // test-change: item 1056b (2026-12-01) — ~~a control drawn disabled in an aside names its blocker~~: blocker 2392's
  // default built Council (and Fork) in asides, so nothing is pending and the aside's Council opens the chat's popover.
  it("the aside's Council works: enabled, the chat's popover; nothing left pending", async () => {
    // The live thread (the store's proxy), as the card passes it: its chat is open, so its Send and Council ask.
    const side = await box({ aside: app.asides[0] });
    const council = side.querySelector<HTMLButtonElement>("[data-aside-council]")!;
    expect(council.disabled).toBe(false);
    expect(ASIDE_PENDING).toEqual({});
    council.click();
    flushSync();
    await tick();
    flushSync();
    expect(document.querySelector(".council-menu"), "the council popover opens from the aside's box").toBeTruthy();
    expect(side.querySelector("[data-aside-ask-aside]")).not.toBeNull();
  });
});

// Item 1055: a small aside folds its controls into a ⋯ menu — each MAIN_CONTROL must still be REACHABLE there (in
// the box, or in the ⋯ menu once opened), never removed. A control added to MAIN_CONTROLS is checked here too.
describe("1055: every main-chat control is reachable in a small aside's box", () => {
  for (const fitRows of [1, 0] as const) {
    for (const [name, find] of Object.entries(MAIN_CONTROLS)) {
      it(`${name}: reachable at fit ${fitRows}`, async () => {
        const side = await box({ aside: thread, fitRows });
        if (find(side)) return;
        const more = side.querySelector<HTMLButtonElement>("[data-aside-more]");
        expect(more, `${name} is not in the small box and there is no ⋯ menu`).toBeTruthy();
        more!.click();
        flushSync();
        await tick();
        flushSync();
        const menu = document.querySelector<HTMLElement>(".more-menu");
        expect(menu && find(menu), `${name} missing from the small aside's box and its ⋯ menu`).toBeTruthy();
      });
    }
  }
});

describe("1056: a scheduled message in an aside's box goes into that aside", () => {
  it("due with the aside idle in the open chat: asked in the aside; closed: waits, saying why", async () => {
    const { deliverAside, isAsideKey } = await import("./scheduleRuntime");
    const { asideDraftKey } = await import("./asides");
    const a = { id: 32, uid: "uid-1056b", quote: null, draft: false, anchor: null, turns: [] as { question: string }[] };
    const key = asideDraftKey(a);
    expect(isAsideKey(key)).toBe(true);
    expect(isAsideKey("chat-1056")).toBe(false);
    const entry = { key, text: "check the logs again", kind: "time", at: Date.now(), state: "waiting", attachments: [] } as never;
    app.asides = [];
    const closed = await deliverAside(entry);
    expect(closed.ok).toBe(false);
    app.asides = [a as never];
    const r = await deliverAside(entry);
    expect(r.ok).toBe(true);
    // The live aside (the store's proxy) has the new exchange with his words.
    expect(app.asides[0]!.turns.at(-1)?.question).toBe("check the logs again");
  });
});
