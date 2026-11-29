// @vitest-environment happy-dom
/*
 * Item 1039, review wave 1128 finding 1: an aside's Send now is registered by its Composer under the aside's
 * draft key. AsideView reuses one Composer when a no-thread tab switches to the chat's newest aside, so the
 * registration must follow the box's aside: the new key registered, the old one dropped. The REAL Composer,
 * mounted (as undo934.dom.test.ts does), with its `aside` prop switched in place.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

// `asides` first: the module cycle through `state` settles in the app's own order.
await import("./asides.svelte");
const { app, asideSendNow } = await import("./state.svelte");
const { drafts } = await import("./drafts.svelte");
const { asideDraftKey } = await import("./asides");
const { liveProps } = await import("./undo934Props.svelte");
const Composer = (await import("./Composer.svelte")).default;

const thread = (id: number) => ({ id, uid: `uid-${id}`, quote: null, draft: false, anchor: null, turns: [] }) as never;
let mounted: Record<string, unknown>[] = [];

async function settle(): Promise<void> {
  flushSync();
  await tick();
  flushSync();
}

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.asides = [];
  app.connecting = true;
  app.activeSessionId = "chat-A";
  app.toasts = [];
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
});

describe("1039: the aside's Send now follows the box's aside", () => {
  it("one Composer switched from aside 7 to aside 8: 8's key is registered, 7's dropped", async () => {
    const a = thread(7);
    const b = thread(8);
    app.asides = [a, b];
    const props = liveProps<{ aside: unknown; takeFocus: boolean }>({ aside: a, takeFocus: false });
    mounted.push(mount(Composer, { target: document.body, props: props as never }));
    await settle();
    const ka = asideDraftKey(a);
    const kb = asideDraftKey(b);
    expect(ka).not.toBe(kb);
    // No such row: the registered box takes it and does nothing (frontQueued is false).
    expect(await asideSendNow(ka, 999)).toBe(true);
    expect(await asideSendNow(kb, 999)).toBe(false);
    props.aside = b;
    await settle();
    expect(await asideSendNow(kb, 999)).toBe(true);
    expect(await asideSendNow(ka, 999)).toBe(false);
  });

  it("unmounted: nothing is left registered", async () => {
    const a = thread(9);
    app.asides = [a];
    const c = mount(Composer, { target: document.body, props: { aside: a } as never });
    await settle();
    expect(await asideSendNow(asideDraftKey(a), 999)).toBe(true);
    await unmount(c);
    await settle();
    expect(await asideSendNow(asideDraftKey(a), 999)).toBe(false);
  });
});
