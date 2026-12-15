import { beforeEach, describe, expect, it, vi } from "vitest";

/*
 * Nightshift item 1039 (2026-11-28; his words, item 1030: "the interrupt button focuses on interrupting with like a
 * stop emoji or wtv even tho it should be like a send now button or some emoji equivalent of that. and doing so
 * shouldn't have like a toast question"): one Send now (the send icon, always full strength) beside Edit and Cancel
 * on every pending row, Jarvis and Classic and asides alike; no confirm, no toast of its own; the state line names
 * what the row waits on. Scaffolding as midturn720.test.ts; a stubbed backend.
 */
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  sendAgent: vi.fn(),
  send: vi.fn(),
  cancel: vi.fn(async () => null),
  injectMessage: vi.fn(async () => false),
  sendNowInjected: vi.fn(async () => "sent"),
  takeBackInjected: vi.fn(async () => "cancelled"),
  approveCall: vi.fn(async () => null),
  listSessions: vi.fn(async () => []),
  transcript: vi.fn(async () => []),
}));


const api = await import("./api");
const { drafts, enqueueMessage } = await import("./drafts.svelte");
const st = await import("./state.svelte");
const { app, injectIntoTurn, openChatKey, send, sendNowPlan, registerAsideSendNow, asideSendNow } = st;
const pb = await import("./pendingBubble.svelte");
const bubbleSrc = (await import("./MidTurnBubble.svelte?raw")).default as string;
const composerSrc = (await import("./Composer.svelte?raw")).default as string;

const CHAT = "chat-536";
const sendAgent = vi.mocked(api.sendAgent);
const providerSend = vi.mocked(api.send);
const inject = vi.mocked(api.injectMessage);
const cancel = vi.mocked(api.cancel);
const sendNowInjected = vi.mocked(api.sendNowInjected);
let finish: (r: unknown) => void = () => {};
let going: Promise<void> = Promise.resolve();
const ENDED = { delivered: [], notices: [], is_error: false, refused: [] };

async function running(text = "hello"): Promise<string> {
  going = send(text);
  await vi.waitFor(() => expect(sendAgent).toHaveBeenCalledTimes(1));
  expect(app.busy).toBe(true);
  return openChatKey();
}

const tool = (name: string, done = false) => ({ kind: "tool", call: { id: name, name, input: {}, result: done ? { content: "", is_error: false } : null } });

beforeEach(async () => {
  finish(ENDED);
  await going;
  vi.clearAllMocks();
  for (const k of Object.keys(drafts)) delete drafts[k];
  for (const k of Object.keys(app.background)) delete app.background[k];
  for (const k of Object.keys(st.handWhy)) delete st.handWhy[k];
  st.stopSend.key = null;
  st.stopSend.qid = null;
  app.project = { id: "p1", name: "P" } as never;
  app.activeSessionId = CHAT;
  app.sessions = [{ id: CHAT, title: "Research" }] as never;
  app.events = [];
  app.busy = false;
  app.parked = null;
  app.error = null;
  app.toasts = [];
  app.pendingApprovals = [];
  app.limitPause = null;
  app.view = "chat";
  app.draft.engine = "claude-code";
  app.connection = { engine: "claude-code", provider: "claude-code", model: "m", tools: [] } as never;
  inject.mockImplementation(async () => false);
  sendNowInjected.mockImplementation(async () => "sent");
  cancel.mockImplementation(async () => null);
  const pending = () =>
    new Promise((res) => {
      finish = res as never;
    });
  sendAgent.mockImplementation(pending as never);
  providerSend.mockImplementation(pending as never);
});

describe("1039: the state line says what a handed-in row waits on", () => {
  it("calls running: their names and the seconds since he sent it", () => {
    const w = pb.mainWait([tool("Bash"), tool("mcp__playwright__browser_navigate")], 9_400);
    expect(w).toEqual({ calls: ["Bash", "browser_navigate"], writing: false, secs: 9 });
    expect(pb.pendingHead("next-step", null, w)).toBe("goes when Bash + browser_navigate finish · 9 s");
    expect(pb.pendingLabel("next-step", w)).toBe("not sent yet — goes when Bash + browser_navigate finish · 9 s");
  });
  it("one call: 'finishes'; a finished call is not waited on; a repeat is named once", () => {
    const w = pb.mainWait([tool("Read", true), tool("Bash"), tool("Bash")], 2_000);
    expect(w.calls).toEqual(["Bash"]);
    expect(pb.pendingHead("next-step", null, w)).toBe("goes when Bash finishes · 2 s");
  });
  it("more than two names: 'Bash + 2 more'", () => {
    const w = pb.mainWait([tool("Bash"), tool("Grep"), tool("Read")], 0);
    expect(pb.pendingHead("next-step", null, w)).toBe("goes when Bash + 2 more finish · 0 s");
  });
  it("a subagent's calls are its call's children, not the main thread's", () => {
    const agent = { kind: "tool", call: { id: "a", name: "Agent", input: {}, result: null, children: [tool("Bash")] } };
    expect(pb.mainWait([agent], 0).calls).toEqual(["Agent"]);
  });
  it("the main agent writing, no call open", () => {
    const w = pb.mainWait([tool("Bash", true), { kind: "text", text: "Here is" }] as never, 30_000);
    expect(w.writing).toBe(true);
    expect(pb.pendingHead("next-step", null, w)).toBe("goes when Claude finishes writing — Send now to cut in");
  });
  it("composing (no call, not writing): Claude's next step", () => {
    const w = pb.mainWait([{ kind: "thinking", text: "", done: false }] as never, 1_000);
    expect(pb.pendingHead("next-step", null, w)).toBe("goes at Claude's next step");
  });
  it("un-handed and delivered rows keep their lines", () => {
    expect(pb.pendingHead("turn-end", null, pb.mainWait([tool("Bash")], 0))).toBe("queued · goes when this turn ends");
  });
  it("the tip: two short lines, numbers first — what it waits on, then what Send now does", () => {
    const calls = pb.waitTip("next-step", pb.mainWait([tool("Bash"), tool("Grep")], 14_000), "now");
    expect(calls.split("\n")).toEqual(["14 s · waiting on 2 running calls", "Send now: cuts them, read at once"]);
    const writing = pb.waitTip("next-step", pb.mainWait([{ kind: "text", text: "x" }] as never, 3_000), "now");
    expect(writing.split("\n")[1]).toBe("Send now: cuts the answer, read at once");
    expect(pb.waitTip("next-step", pb.mainWait([tool("Agent")], 0), "now", null, true).split("\n")[1]).toBe("Send now: agents run, so nothing is cut");
    expect(pb.waitTip("turn-end", null, "stop", "files").split("\n")).toEqual([
      "Not handed in: a file it carries can only go with a new message",
      "Send now: stops the turn, sends this next",
    ]);
    for (const line of calls.split("\n")) expect(line.length).toBeLessThanOrEqual(44);
  });
  it("the bubble reads the wait once a second, not on every event", () => {
    expect(bubbleSrc).toContain("setInterval(() => (wait = untrack(readWait)), 1000)");
    // Item 1281: with the seconds since Send now went out.
    expect(bubbleSrc).toContain("pendingHead(st, held, wait, nowSecsOf(row, nowTick))");
  });
});

describe("1039: every pending row offers exactly Send now, Edit and Cancel", () => {
  it("Send now on a handed-in row and an un-handed one, whatever the plan can do", () => {
    for (const s of ["next-step", "turn-end"] as const) for (const p of ["now", "hand", "stop"] as const) expect(pb.offersSendNow(s, p), `${s}/${p}`).toBe(true);
    expect(pb.offersSendNow("now", "none")).toBe(false);
    expect(pb.offersSendNow("waiting", "reply")).toBe(false);
  });
  it("Jarvis: the send icon, accent, no stop or check icon, no dim", () => {
    const fil = bubbleSrc.slice(bubbleSrc.indexOf("{#if filament}"), bubbleSrc.indexOf("{:else}\n<div"));
    expect(fil).not.toContain('icon="stop"');
    expect(fil).not.toContain('icon="check"');
    expect(fil).not.toContain('data-mt="interrupt"');
    expect(fil).not.toContain('data-mt="arrive"');
    expect(fil).not.toMatch(/class:dim|data-lit/);
    const labels = [...fil.matchAll(/(?<![-\w])label="([^"]+)"/g)].map((m) => m[1]);
    expect(new Set(labels)).toEqual(new Set(["Send now", "Edit", "Cancel"]));
    const i = fil.indexOf('data-mt="send-now"');
    const tag = fil.slice(fil.lastIndexOf("<WaitAct", i), fil.indexOf("/>", i));
    expect(tag).toContain('icon="send"');
    expect(tag).toMatch(/\baccent\b/);
    expect(tag).toContain("sendNow(chatKey, row!.id)");
  });
  it("Classic: the word buttons Send now, Edit, Cancel only", () => {
    const old = bubbleSrc.slice(bubbleSrc.indexOf("{:else}\n<div"), bubbleSrc.indexOf("<style>"));
    const words = [...old.matchAll(/>([A-Z][a-z ]+)<\/button/g)].map((m) => m[1]);
    expect(new Set(words)).toEqual(new Set(["Send now", "Edit", "Cancel"]));
    expect(old).not.toContain("Interrupt and send");
    expect(old).not.toContain("Let it arrive");
  });
  it("an aside's held message gets the same Send now (asides mirror the main chat)", () => {
    const fil = bubbleSrc.slice(bubbleSrc.indexOf("{#if filament}"), bubbleSrc.indexOf("{:else}\n<div"));
    expect(fil).toContain("asideSendNow(chatKey, row!.id)");
    expect(composerSrc).toContain("registerAsideSendNow(k,");
    expect(composerSrc).not.toContain("Interrupt and send");
    expect(composerSrc).not.toContain('icon="stop" label="Interrupt');
  });
});

describe("1039: Send now acts at once, no confirm and no toast of its own (blocker 2381)", () => {
  it("a handed-in row: Claude Code's own send now, nothing said", async () => {
    inject.mockImplementation(async () => true);
    const key = await running();
    const row = enqueueMessage(key, "stop, wrong file", []);
    await injectIntoTurn(key, row);
    await pb.sendNow(key, row.id);
    expect(sendNowInjected).toHaveBeenCalledTimes(1);
    expect(cancel).not.toHaveBeenCalled();
    expect(app.toasts).toEqual([]);
  });
  it("a row the turn cannot take: Stop + send, still no toast", async () => {
    const key = await running();
    const row = enqueueMessage(key, "with a file", [{ kind: "file", name: "a.txt", media_type: "text/plain", path: "/tmp/a.txt" } as never]);
    expect(sendNowPlan(key, row.id)).toBe("stop");
    await pb.sendNow(key, row.id);
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(app.toasts.some((t) => t.text.startsWith("Stopping the turn"))).toBe(false);
  });
  it("an aside: its registered box stops the answer and sends the row next; none registered says so", async () => {
    const seen: number[] = [];
    const off = registerAsideSendNow("aside:x", async (qid) => void seen.push(qid));
    expect(await asideSendNow("aside:x", 7)).toBe(true);
    expect(seen).toEqual([7]);
    off();
    expect(await asideSendNow("aside:x", 8)).toBe(false);
    expect(app.toasts.some((t) => t.text.includes("open the aside"))).toBe(true);
  });
});
