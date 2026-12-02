// @vitest-environment happy-dom
/*
 * Item 1085 (his words, 2026-12-01: the open buttons don't "actually do anything"), the phone's half: Home's detail
 * sheet (item 1048) drew each row through `{@const row = detail.row}` / `{@const c = detail.c}`, and its buttons
 * cleared `detail` before reading the row — the derived re-ran on null, the tap threw, nothing opened. Open to
 * answer (a question) and Open chat (a running chat) must call `onopen` with the row's chat and project.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
// Reduced motion: the sheet's fly-out is 0 ms (happy-dom rejects a cancelled Web Animation on unmount).
vi.hoisted(() => {
  const real = globalThis.matchMedia?.bind(globalThis);
  globalThis.matchMedia = ((q: string) =>
    q.includes("prefers-reduced-motion")
      ? ({ matches: true, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} } as unknown as MediaQueryList)
      : real
        ? real(q)
        : ({ matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} } as unknown as MediaQueryList)) as typeof matchMedia;
});
import HomeFirst from "./HomeFirst.svelte";
import { ApiError, type Client, type RemoteState } from "./client";

function fake(push: unknown[], runs: unknown[]): Client {
  const base: Record<string, () => Promise<unknown>> = {
    homeToday: async () => ({ points: 0.3, cap: 5, week: 41, five_hour: 12, stopped: null }),
    homeFeed: async () => ({ rows: [], seen_at: null, as_of: Date.now(), home: { project: "home", chat: "h" } }),
    homeScan: async () => ({ scan: null }),
    pushFeed: async () => ({ rows: push }),
    jobs: async () => ({ jobs: [], now: "" }),
    homeHeld: async () => ({ blockers: [] }),
    running: async () => ({ chats: runs, contexts: {} }),
    homeRoutes: async () => ({ cards: [], held: [], started: [] }),
    chats: async () => [],
  };
  return new Proxy({ token: "t", base: "" } as unknown as Client, {
    get: (t, k: string) => (k in t ? (t as never)[k] : (base[k] ?? (async () => { throw new ApiError(404, "no route"); }))),
  });
}
const remote = { project: "home", active_chat: null, busy: false, connected: true, engine: "claude-code", pending: [], host: "mac" } as unknown as RemoteState;
let root: ReturnType<typeof mount> | null = null;
const opened: unknown[][] = [];
const errors: unknown[] = [];
const onError = (e: ErrorEvent) => {
  errors.push(e.error ?? e.message);
  e.preventDefault();
};
function open(client: Client) {
  opened.length = 0;
  errors.length = 0;
  localStorage.clear();
  window.addEventListener("error", onError);
  root = mount(HomeFirst, {
    target: document.body,
    props: { client, active: "mac" as never, macPaired: true, remote, openLabel: null, fil: true, resume: null, onopen: (...a: unknown[]) => void opened.push(a), onjobs() {}, ondrawer() {}, onnew() {}, onhold() {} },
  });
  flushSync();
}
const settle = async () => {
  for (let i = 0; i < 8; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};
function press(el: Element | null | undefined) {
  expect(el, "the button").toBeTruthy();
  try {
    // A HapticTap is a <label role="button">: Enter is its press, the same `onpress` a tap runs.
    if ((el as HTMLElement).tagName === "LABEL") el!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    else (el as HTMLElement).click();
  } catch (e) {
    errors.push(e);
  }
  flushSync();
}
const button = (label: string) => [...document.querySelectorAll('button, [role="button"]')].find((b) => (b.textContent ?? "").trim() === label);
afterEach(() => {
  window.removeEventListener("error", onError);
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
});

describe("1085: the phone Home detail sheet's open buttons open", () => {
  it("a question's Open to answer opens its chat", async () => {
    open(fake([{ what: "question", chat: "c1", label: "Lease chat", project: "p", at: Date.now() - 60_000 }], []));
    await settle();
    press(document.querySelector(".nd-who"));
    await settle();
    press(button("Open to answer"));
    await settle();
    expect(errors).toEqual([]);
    expect(opened).toEqual([["c1", "p"]]);
  });
  it("a running chat's Open chat opens it", async () => {
    open(fake([], [{ chat: "c2", title: "Long build", project: "q", since: Date.now() - 90_000, waiting: 0 }]));
    await settle();
    press(document.querySelector(".p2-r"));
    await settle();
    press(button("Open chat"));
    await settle();
    expect(errors).toEqual([]);
    expect(opened).toEqual([["c2", "q"]]);
  });
});
