// @vitest-environment happy-dom
/*
 * Item 1056, blocker 2392 (default "build it"): Council and Fork helpers from here work in an aside.
 * - Council: the aside's question goes with the popover's roster (`ask_aside`'s `council`); the seats' blocks and the
 *   council's record come back and are drawn after the chair's answer (as a chat's council turn), kept with the thread.
 * - Fork: the aside's message's Fork button picks the exchange its helpers fork from (`forkAt`); the next question
 *   carries the thread up to there (`fork`), which the brief hook puts in front of the checkpoint helper's task.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
const SEAT = '<council-seat label="A" model="opus" forked="true" searches="2" tokens="900">\nseat A says x\n</council-seat>';
const RECORD = "<council>\n{}\n</council>";
let blocks: string[] = [SEAT, RECORD];
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  askAside: vi.fn(async () => ({
    answer: "the chair's answer",
    cost_usd: 0,
    cache_read: 10,
    is_error: false,
    notices: [],
    model: "claude-opus-5",
    input_tokens: 10,
    output_tokens: 3,
    council_blocks: blocks,
  })),
  cancelAside: vi.fn(async () => null),
}));

await import("./asides.svelte");
const api = await import("./api");
const { app, followUpAside } = await import("./state.svelte");
const { asideForkCarry, forkAsideAt } = await import("./state/asides.svelte");
const { asideEvents } = await import("./asideTranscript");
const { serializeAsides, loadAsides, ASIDES_KEY } = await import("./asides");
const AsideTranscript = (await import("./AsideTranscript.svelte")).default;

const CHAT = "chat-1056cf";
let seqs = 70_000;
const turn = (q: string, a: string) => ({ seq: ++seqs, question: q, partial: a, answer: a, error: null, cancelled: false, cacheRead: 0, startedAt: 1 });
const lastWire = () => vi.mocked(api.askAside).mock.calls.at(-1)![2]!;

let root: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  localStorage.clear();
  vi.mocked(api.askAside).mockClear();
  blocks = [SEAT, RECORD];
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = [];
  app.toasts = [];
  document.body.innerHTML = "";
});
afterEach(() => {
  if (root) unmount(root);
  root = null;
  app.asides = [];
  app.connection = null;
});

describe("1056: Council in an aside", () => {
  it("the roster goes with the question; the seats and record come back after the chair's answer, and are kept", async () => {
    app.asides = [{ id: 51, uid: "uid-c1", quote: null, draft: false, anchor: null, turns: [turn("why?", "because")] } as never];
    const a = app.asides[0]!;
    await followUpAside("is that right?", a, { council: { seats: [{ model: "opus", engine: "subscription" }, { model: "sonnet", engine: "subscription" }], mode: "disproof" } });
    expect(lastWire().council).toEqual({ seats: [{ model: "opus", engine: "subscription" }, { model: "sonnet", engine: "subscription" }], mode: "disproof", areas: [] });
    const t = a.turns.at(-1)!;
    expect(t.answer).toBe("the chair's answer");
    expect(t.council).toEqual([SEAT, RECORD]);
    // Drawn after the chair's text, as a chat's council turn records them.
    const ev = asideEvents(a);
    const reply = ev.events.at(-1) as { event: string; blocks: { type: string; text?: string }[] };
    expect(reply.event).toBe("assistant_message");
    expect(reply.blocks.map((b) => b.text)).toEqual(["the chair's answer", SEAT, RECORD]);
    // Kept with the thread.
    localStorage.setItem(ASIDES_KEY, serializeAsides(new Map([[CHAT, [a]]]) as never));
    const back = loadAsides(localStorage).get(CHAT)?.[0];
    expect(back?.turns.at(-1)?.council).toEqual([SEAT, RECORD]);
    // A plain question carries no council.
    blocks = [];
    await followUpAside("thanks", a);
    expect(lastWire().council).toBeUndefined();
    expect(a.turns.at(-1)!.council).toBeUndefined();
  });
});

describe("1056: Fork helpers from here in an aside", () => {
  it("the picked exchange is kept; the next question carries the thread up to it; none picked, none sent", async () => {
    app.asides = [{ id: 52, uid: "uid-f1", quote: null, draft: false, anchor: null, turns: [turn("q one", "a one"), turn("q two", "a two")] } as never];
    const a = app.asides[0]!;
    await followUpAside("q three", a);
    expect(lastWire().fork).toBeUndefined();
    expect(forkAsideAt(a, 0)).toBe(true);
    expect(a.forkAt).toBe(0);
    await followUpAside("q four", a);
    const carry = lastWire().fork!;
    expect(carry).toContain("q one");
    expect(carry).toContain("a one");
    expect(carry).not.toContain("q two");
    expect(asideForkCarry({ turns: a.turns, quote: null, forkAt: 99 })).toContain("q four");
    expect(forkAsideAt(a, 99)).toBe(false);
    localStorage.setItem(ASIDES_KEY, serializeAsides(new Map([[CHAT, [a]]]) as never));
    expect(loadAsides(localStorage).get(CHAT)?.[0]?.forkAt).toBe(0);
  });

  it("the aside's message has a working Fork button; pressed, it is the fork point, marked", async () => {
    const a = { id: 53, uid: "uid-f2", quote: null, draft: false, anchor: null, turns: [turn("first", "one"), turn("second", "two")] } as never;
    app.asides = [a];
    const live = app.asides[0]!;
    root = mount(AsideTranscript, { target: document.body, props: { aside: live, open: true, owner: CHAT, frame: "full", scrollKey: "t1056f" } as never });
    flushSync();
    await tick();
    flushSync();
    const forks = [...document.body.querySelectorAll<HTMLButtonElement>("[data-aside-fork]")];
    expect(forks.length).toBe(2);
    expect(forks.every((b) => !b.disabled)).toBe(true);
    forks[0]!.click();
    flushSync();
    await tick();
    flushSync();
    expect(live.forkAt).toBe(0);
    expect(document.body.querySelectorAll("[data-aside-fork].on").length).toBe(1);
  });
});
