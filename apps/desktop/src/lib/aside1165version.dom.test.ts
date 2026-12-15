// @vitest-environment happy-dom
/*
 * Item 1165: "why tf can i not send any msgs on any of my asides". His state (2026-12-04, read from his
 * store): the asides were asked on chat P; two edits since made P → F1 → F2 (edit forks, no reason), the
 * chat tab followed to F2, and the aside tabs still named P. The REAL Composer, given the aside tab's
 * aside and chat as App passes them, read "Sends only while ‹P› is open" — and P and F2 share one name
 * (a fork keeps the first message), so the open chat looked like the one named. The fix: the asides of a
 * version no tab shows come to the open chat, their tabs too; a version kept open in its own tab keeps
 * its asides (the gate still guards another chat's context).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app, asideStash, asideOf } = await import("./state.svelte");
const { drafts } = await import("./drafts.svelte");
const { liveProps } = await import("./undo934Props.svelte");
const tabs = await import("./tabs");
const { versionAsideHolders } = await import("./versions");
const Composer = (await import("./Composer.svelte")).default;

const P = "6f984381-p";
const F1 = "a8492626-f1";
const F2 = "85808240-f2";
const OTHER = "3faf4c77-other";
const meta = (id: string, from?: string, reason?: string) =>
  ({ id, title: null, first_user: "Exam 4 (Studying materials shared)", path: `/x/${id}.jsonl`, modified: "", ...(from ? { forked_from: { session: from, index: 3, ...(reason ? { reason } : {}) } } : {}) }) as never;
const thread = (id: number) => ({ id, uid: `uid-${id}`, quote: null, draft: false, anchor: null, turns: [], unsent: "wtf is pcsrc" }) as never;

let mounted: Record<string, unknown>[] = [];
async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
  }
  flushSync();
}

/** The pane as his store had it: the chat tab on F2, aside tabs of P. */
function workspace(chatTabs: string[], asideTabs: [string, number][]): void {
  const ws = tabs.emptyWorkspace();
  const pane = ws.panes[0]!;
  pane.tabs = [
    ...chatTabs.map((s) => tabs.makeTab({ kind: "chat", session: s })),
    ...asideTabs.map(([s, th]) => tabs.makeTab({ kind: "aside", session: s, thread: th })),
  ];
  pane.active = pane.tabs[pane.tabs.length - 1]!.id;
  app.tabs = ws;
}
const asideTab = () => tabs.allTabs(app.tabs).find((t) => t.content.kind === "aside")!;

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  asideStash.clear();
  app.asides = [];
  app.connecting = true;
  app.connection = { engine: "claude-code" } as never;
  app.toasts = [];
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  asideStash.clear();
});

describe("1165: an aside of the open chat sends after an edit made a new version", () => {
  it("his state: asides on P, chat tab on F2 (P → F1 → F2) — the aside tab's box is not blocked", async () => {
    app.sessions = [meta(P), meta(F1, P), meta(F2, F1), meta(OTHER)];
    asideStash.set(P, [thread(41), thread(42)]);
    app.activeSessionId = F2;
    workspace([F2, OTHER], [[P, 42]]);
    await settle();
    // App passes the tab's aside and chat to the box (AsideView: `asideOf(session, thread)`, `asideChat={session}`).
    const c = asideTab().content as { session: string; thread: number };
    const props = liveProps({ aside: asideOf(c.session, c.thread) as unknown, asideChat: c.session as string | null });
    mounted.push(mount(Composer, { target: document.body, props: props as never }));
    await settle();
    expect(c.session).toBe(F2);
    expect(props.aside).not.toBeNull();
    expect(app.asides.map((a) => a.id)).toEqual([41, 42]);
    expect(asideStash.has(P)).toBe(false);
    expect(document.body.textContent).not.toContain("sends from");
    expect(document.body.textContent).not.toContain("Asides run on");
  });

  // Item 1274 (his rule, 2026-12-14): ~~their box still says it is not open~~ — an aside sends from its own chat.
  it("a version kept open in its own tab keeps its asides; their box sends from their own chat (no 'not open' line)", async () => {
    app.sessions = [meta(P), meta(F1, P)];
    asideStash.set(P, [thread(51)]);
    app.activeSessionId = F1;
    workspace([F1, P], [[P, 51]]);
    await settle();
    const c = asideTab().content as { session: string; thread: number };
    expect(c.session).toBe(P);
    const props = liveProps({ aside: asideOf(c.session, c.thread) as unknown, asideChat: c.session as string | null });
    mounted.push(mount(Composer, { target: document.body, props: props as never }));
    await settle();
    expect(app.asides).toEqual([]);
    expect(document.body.textContent).not.toContain("sends from");
  });

  it("a hand-off is another chat: its parent's asides stay", async () => {
    app.sessions = [meta(P), meta(F1, P, "handoff")];
    asideStash.set(P, [thread(61)]);
    app.activeSessionId = F1;
    workspace([F1], [[P, 61]]);
    await settle();
    expect(asideStash.has(P)).toBe(true);
    expect((asideTab().content as { session: string }).session).toBe(P);
  });
});

describe("1165: versionAsideHolders", () => {
  const sessions = [meta(P), meta(F1, P), meta(F2, F1), meta(OTHER), meta("h", F2, "handoff")];
  it("ancestors and descendants by edit, not tabbed, not the open chat", () => {
    expect(versionAsideHolders(sessions, F2, [P, F1, OTHER, "h", F2], new Set())).toEqual([P, F1]);
    expect(versionAsideHolders(sessions, P, [F2, OTHER], new Set())).toEqual([F2]);
    expect(versionAsideHolders(sessions, F2, [P], new Set([P]))).toEqual([]);
    expect(versionAsideHolders(sessions, "h", [F2, P], new Set())).toEqual([]);
    expect(versionAsideHolders(sessions, "missing", [P], new Set())).toEqual([]);
  });
});
