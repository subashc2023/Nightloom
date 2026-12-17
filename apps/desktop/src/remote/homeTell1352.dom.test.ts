// @vitest-environment happy-dom
/*
 * Item 1352 issue 18 (audit pass 2, p2-03-home-watching.png): on Away, where Home is not set up, Home's desk held a
 * full "Tell Home…" composer with a dead Send — ~300 px he could type into and never send. None there now; the box
 * stays where Home can take it, and while it holds words he typed (a draft is never hidden).
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import HomeFirst from "./HomeFirst.svelte";
import { ApiError, saveDraft, type Client, type RemoteState } from "./client";

function fake(home: { project: string | null; chat: string | null }): Client {
  const base: Record<string, () => Promise<unknown>> = {
    homeToday: async () => ({ points: 0.3, cap: 5, week: 41, five_hour: 12, stopped: null }),
    homeFeed: async () => ({ rows: [], seen_at: null, as_of: Date.now(), home }),
    homeScan: async () => ({ scan: null }),
    pushFeed: async () => ({ rows: [] }),
    jobs: async () => ({ jobs: [], now: "" }),
    homeHeld: async () => ({ blockers: [] }),
    running: async () => ({ chats: [], contexts: {} }),
    homeRoutes: async () => ({ cards: [], held: [], started: [] }),
    chats: async () => [],
  };
  return new Proxy({ token: "t", base: "" } as unknown as Client, {
    get: (t, k: string) => (k in t ? (t as never)[k] : (base[k] ?? (async () => { throw new ApiError(404, "no route"); }))),
  });
}
const remote = { project: null, active_chat: null, busy: false, connected: true, engine: "claude-code", pending: [], host: "away" } as unknown as RemoteState;
let root: ReturnType<typeof mount> | null = null;
function open(client: Client) {
  root = mount(HomeFirst, { target: document.body, props: { client, active: "away" as never, macPaired: false, remote, openLabel: null, fil: true, resume: null, onopen() {}, onjobs() {}, ondrawer() {}, onnew() {}, onhold() {} } });
  flushSync();
}
const settle = async () => {
  for (let i = 0; i < 8; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};
afterEach(() => {
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
  localStorage.clear();
});

describe("1352 (18): no dead Tell Home box where Home is not set up", () => {
  it("Away without Home: no box, no 'not set up' composer", async () => {
    open(fake({ project: null, chat: null }));
    await settle();
    expect(document.querySelector("[data-home-tell]")).toBeNull();
    expect(document.body.textContent).not.toContain("Home is not set up on this host yet");
  });

  it("a host with Home keeps the box", async () => {
    open(fake({ project: "home", chat: "h" }));
    await settle();
    expect(document.querySelector("[data-home-tell]")).not.toBeNull();
  });

  it("words he typed earlier keep the box on screen, so they are never hidden", async () => {
    saveDraft("new:home", "half a tell");
    open(fake({ project: null, chat: null }));
    await settle();
    expect((document.querySelector("[data-home-tell]") as HTMLTextAreaElement | null)?.value).toBe("half a tell");
  });
});
