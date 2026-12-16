// @vitest-environment happy-dom
/*
 * Item 1290 (his words, 2026-12-15: "i clicked ask again and this shit deleted my entire history … and resent a message
 * i sent last night that isnt even what i wanted it to do"): his PoC 7 labeling aside ran one exchange for 2h43m (his
 * typed question, then task notifications and more inside the same run) until the 5-hour limit stopped it. The limit
 * card's Ask again asked that exchange again in place: rewound it, let the thread's session go, and re-forked the main
 * chat at the thread's branch point with his last typed question — the 2h43m session hidden behind ‹ 2/2, and ‹ 1/2
 * did not pin the thread to it again. Now: the card's Continue sends the pause's continue message into the thread's
 * own session at its newest point; ‹ › re-pins a kept version's session; the limit outlives a relaunch.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";
import type { Aside, AsideTurn } from "./state.svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
const calls: { cmd: string; args: Record<string, unknown> }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    if (cmd === "transcript") return [];
    if (cmd === "ask_aside")
      return { answer: "carried on", is_error: false, notices: [], cache_read: 0, changes: [], pin: { session: "sess-own", mode: "pinned" } };
    return null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app, clearResumes } = await import("./state.svelte");
const { keepAsideVersion, rewindAside, showAsideVersion } = await import("./state/asides.svelte");
const { serializeAsides, loadAsides } = await import("./asides");
const { asideEvents } = await import("./asideTranscript");
const AsideTranscript = (await import("./AsideTranscript.svelte")).default;

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1290";
const TYPED = "Alr I added credit to it";
const pause = () => ({
  session: null,
  resetsAtMs: Date.now() - 60 * 60_000,
  window: "five_hour",
  text: "You've hit your session limit",
  subagents: [],
  agents: [],
  hitAtMs: Date.now() - 6 * 60 * 60_000,
});
const turn = (seq: number, over: Partial<AsideTurn> = {}): AsideTurn =>
  ({ seq, question: `q${seq}`, partial: `a${seq}`, answer: `a${seq}`, error: null, cancelled: false, cacheRead: 0, pinned: true, ...over }) as AsideTurn;

/** His thread: an earlier exchange, then the long one the limit stopped (its question his last typed one). */
function thread(): Aside {
  return {
    id: 1290,
    uid: "uid-1290",
    quote: null,
    draft: false,
    anchor: null,
    turns: [turn(129_001), turn(129_002, { question: TYPED, answer: "worked 2h43m", partial: "worked 2h43m", error: "the aside failed", limit: pause() })],
    cli: { session: "sess-own", baseSession: "sess-main", baseAt: "uuid-branch", sync: 1 },
  } as unknown as Aside;
}

let root: ReturnType<typeof mount> | null = null;
async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    flushSync();
    await tick();
    for (let j = 0; j < 20; j++) await Promise.resolve();
  }
  flushSync();
}
const asks = () => calls.filter((c) => c.cmd === "ask_aside");

beforeEach(() => {
  calls.length = 0;
  clearResumes();
  localStorage.clear();
  document.body.innerHTML = "";
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = [];
  app.busy = false;
  app.toasts = [];
});
afterEach(() => {
  if (root) unmount(root);
  root = null;
  app.asides = [];
});

describe("1290: an aside's limit card continues the thread, never re-asks backwards", () => {
  it("the card's button sends the continue message into the thread's own session; nothing is rewound", async () => {
    const a = thread();
    app.asides = [a];
    const long = a.turns[1]!;
    root = mount(AsideTranscript, { target: document.body, props: { aside: a, open: true, owner: CHAT, frame: "full", scrollKey: "t1290" } as never });
    await settle();
    // test-change: item 1294b — the limit card is his L2 Lock-on card now; its Continue is `.lm-go`.
    const btn = document.querySelector<HTMLButtonElement>("[data-limit-card] button.lm-go");
    expect(btn, "the limit card is drawn with its button").toBeTruthy();
    expect(btn!.textContent?.trim()).toBe("Continue");
    btn!.click();
    await settle();
    const sent = asks();
    expect(sent).toHaveLength(1);
    // Its own session, at its newest point: the pinned session id, and only the continue message — no carried thread,
    // no re-sent typed question.
    expect((sent[0]!.args.pin as { session?: string }).session).toBe("sess-own");
    expect(String(sent[0]!.args.text)).toMatch(/^The last turn was paused by the plan's usage limit/);
    expect(String(sent[0]!.args.text)).not.toContain(TYPED);
    // The long exchange stays where it was; the continuation is a new exchange after it; no version was made.
    expect(a.turns).toHaveLength(3);
    expect(a.turns[1]).toBe(long);
    expect(long.versions).toBeUndefined();
    expect(a.cli?.session).toBe("sess-own");
  });

  it("full review should-fix 1: Continue never goes into a compaction being written for the thread (the 1299 rule)", async () => {
    const { noteHold, holds } = await import("./compactHold.svelte");
    const { continueAsideAfterLimit } = await import("./state/resumes.svelte");
    const a = thread();
    app.asides = [a];
    noteHold(CHAT, "uid-1290", true);
    try {
      // The Mac card's Continue: nothing sent, the thread untouched, he is told why.
      root = mount(AsideTranscript, { target: document.body, props: { aside: a, open: true, owner: CHAT, frame: "full", scrollKey: "t1290h" } as never });
      await settle();
      document.querySelector<HTMLButtonElement>("[data-limit-card] button.lm-go")!.click();
      await settle();
      expect(asks()).toHaveLength(0);
      expect(a.turns).toHaveLength(2);
      expect(app.toasts.map((t) => (t as { text?: string }).text ?? String(t)).join(" ")).toMatch(/being compacted/);
      expect(await continueAsideAfterLimit(a, a.turns[1]!.limit!)).toBe(false);
      expect(asks()).toHaveLength(0);
    } finally {
      for (const k of Object.keys(holds)) delete holds[k];
    }
    // Landed: the same Continue goes.
    expect(await continueAsideAfterLimit(a, a.turns[1]!.limit!)).toBe(true);
    expect(asks()).toHaveLength(1);
  });

  it("‹ › back to a kept version pins the thread to that version's session again", () => {
    const a = thread();
    const gone = rewindAside(a, 1, false);
    expect(a.cli?.session).toBeUndefined();
    // The re-asked exchange came back pinned to a new session.
    a.turns.push(turn(129_003, { question: TYPED }));
    a.cli!.session = "sess-fork";
    keepAsideVersion(a, 1, gone);
    expect(showAsideVersion(a, 1, 1)).toBe(true);
    expect(a.turns[1]!.answer).toBe("worked 2h43m");
    expect(a.cli?.session).toBe("sess-own");
    expect(showAsideVersion(a, 1, 2)).toBe(true);
    expect(a.cli?.session).toBe("sess-fork");
    expect(showAsideVersion(a, 1, 1)).toBe(true);
    expect(a.cli?.session).toBe("sess-own");
  });

  it("the limit and a version's session outlive a relaunch: the card, not a bare 'the aside failed'", () => {
    const a = thread();
    const gone = rewindAside(a, 1, false);
    a.turns.push(turn(129_003, { question: TYPED }));
    a.cli!.session = "sess-fork";
    keepAsideVersion(a, 1, gone);
    showAsideVersion(a, 1, 1);
    const store = new Map<string, string>();
    store.set("nightloom.asides", serializeAsides(new Map([[CHAT, [a]]])));
    const back = loadAsides({ getItem: (k: string) => store.get(k) ?? null }).get(CHAT)![0]!;
    const last = back.turns[1]!;
    expect(last.limit?.window).toBe("five_hour");
    expect(last.limit?.resetsAtMs).toBe(a.turns[1]!.limit!.resetsAtMs);
    // The limit card stands for it: no separate error note on the last exchange.
    expect([...asideEvents(back).notes.values()].flat().filter((n) => n.kind === "error")).toEqual([]);
    // The kept version (the fork) still knows its session for a switch after the relaunch.
    expect(last.versions?.tails[0]?.[0]?.pinSession).toBe("sess-fork");
  });
});
