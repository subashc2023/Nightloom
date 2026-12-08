import { beforeEach, describe, expect, it, vi } from "vitest";

/**
 * Item 1202 (blocker 2503, his answer "yeah sure it can reuse"): Run types a
 * block into his own shell when it is idle at an empty prompt, read from his
 * zsh's prompt marks (terminal.rs `ZSH_FILES`). The real terminal store,
 * queue and router over a mocked pty, as 503's harness.
 */
const h = vi.hoisted(() => ({
  listeners: {} as Record<string, (e: { payload: unknown }) => void>,
  nextId: 500,
  run: [] as { cwd: string; command: string }[],
  written: [] as [number, string][],
  closed: [] as number[],
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, fn: (e: { payload: unknown }) => void) => {
    h.listeners[name] = fn;
    return () => {};
  },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown>) => {
    switch (cmd) {
      case "terminal_open":
        return { id: h.nextId++, pid: 1, shell: "zsh", cwd: args.cwd, mark: "tok" };
      case "terminal_run": {
        const id = h.nextId++;
        h.run.push({ cwd: args.cwd as string, command: args.command as string });
        return { id, pid: 1, shell: "zsh", cwd: args.cwd, mark: null };
      }
      case "terminal_write":
        h.written.push([args.id as number, args.data as string]);
        return null;
      case "terminal_close":
        h.closed.push(args.id as number);
        return null;
      case "transcript":
        return [{ event: "session_created" }];
      default:
        return null;
    }
  },
  convertFileSrc: (s: string) => s,
}));

const { app } = await import("./state.svelte");
const { initTerminalEvents, newShell, noteKeys, term, closeShell } = await import("./terminal.svelte");
const { runBlock, stopRun, STOP_GRACE_MS, queueBlock, canQueue } = await import("./shellRun.svelte");
const { readDraft, drafts } = await import("./drafts.svelte");
const { parseRan } = await import("./shellRun");
const { isRunning, tabLabel, runEnded } = await import("./terminal");

await initTerminalEvents();
(globalThis as { window?: unknown }).window ??= { innerWidth: 1440 };
const data = (id: number, text: string) =>
  h.listeners["terminal-data"]({ payload: { id, data: btoa(unescape(encodeURIComponent(text))) } });
const settle = () => new Promise((r) => setTimeout(r, 0));
const queued = (chat: string) => readDraft(chat).queue.map((q) => parseRan(q.text));

/** What his zsh prints: a prompt in `cwd`, the line editor reading. */
const prompt = (id: number, cwd = "/work", tok = "tok") => data(id, `\x1b]1202;${tok};A;${cwd}\x07% \x1b[?2004h`);
const started = (id: number, tok = "tok") => data(id, `\x1b[?2004l\r\r\n\x1b]1202;${tok};C\x07`);
const ended = (id: number, code: number, tok = "tok") => data(id, `\x1b]1202;${tok};D;${code}\x07`);

async function idleShell(): Promise<number> {
  const row = await newShell();
  prompt(row!.id);
  return row!.id;
}

beforeEach(() => {
  h.run.length = 0;
  h.written.length = 0;
  h.closed.length = 0;
  for (const k of Object.keys(drafts)) delete drafts[k];
  term.shells.length = 0;
  for (const k of Object.keys(term.docks)) delete term.docks[k];
  term.pane = null;
  app.activeSessionId = "b";
  app.busy = false;
  app.parked = null;
  app.background = {};
  app.sessions = [{ id: "a", title: "Chat A" }, { id: "b", title: "Chat B" }] as never;
  app.connection = { engine: "codex" } as never;
  app.project = { id: "p1", name: "P", root: "/work", exists: true } as never;
  app.tabs.panes[0].tabs[0].content = { kind: "chat", session: "a" } as never;
});

describe("1202: his idle shell takes the block", () => {
  it("types it at his prompt (one paste, then Return), and the chat gets its code and only its output", async () => {
    const id = await idleShell();
    const row = await runBlock("echo hi\nfalse", { chat: "a" });
    expect(h.run).toEqual([]);
    expect(term.shells).toHaveLength(1);
    expect(row!.id).toBe(id);
    expect(h.written).toEqual([[id, "\x1b[200~echo hi\nfalse\x1b[201~\r"]]);
    const tab = term.shells[0];
    expect(isRunning(tab)).toBe(true);
    expect(tabLabel(tab)).toBe("echo hi");
    expect(canQueue("a")).toBe(true);
    // The echoed line is his prompt's, not the block's output.
    data(id, "% echo hi\r\n> false");
    started(id);
    data(id, "hi\r\n");
    ended(id, 1);
    prompt(id);
    await settle();
    expect(queued("a")).toEqual([{ command: "echo hi\nfalse", status: "exit 1", output: "hi" }]);
    // His shell again: its name, no dot, the note of where the output went.
    expect(runEnded(tab)).toBe(true);
    expect(isRunning(tab)).toBe(false);
    expect(tabLabel(tab)).toBe("zsh");
    expect(tab.exit).toBeNull();
    expect(tab.run?.note).toMatch(/queue/);
    // Idle again: the next Run is typed in too, and his later output is his own.
    data(id, "his own stuff\r\n");
    await runBlock("ls", { chat: "a" });
    expect(h.written).toHaveLength(2);
    expect(h.run).toEqual([]);
  });

  it("a half-typed line of his: a new tab, his line untouched", async () => {
    const id = await idleShell();
    noteKeys(id, "git comm");
    await runBlock("ls", { chat: "a" });
    expect(h.written).toEqual([]);
    expect(h.run).toEqual([{ cwd: "/work", command: "ls" }]);
    expect(term.shells).toHaveLength(2);
  });

  it("xterm's answers to a program's queries are not his typing", async () => {
    const id = await idleShell();
    noteKeys(id, "\x1b[12;1R");
    await runBlock("ls", { chat: "a" });
    expect(h.written).toHaveLength(1);
  });

  it("busy (a program of his running): a new tab", async () => {
    const id = await idleShell();
    started(id);
    await runBlock("ls", { chat: "a" });
    expect(h.written).toEqual([]);
    expect(h.run).toHaveLength(1);
  });

  it("keys typed while his command ran (typeahead) keep the next prompt from being used; an empty Return clears it", async () => {
    const id = await idleShell();
    started(id);
    noteKeys(id, "make");
    ended(id, 0);
    prompt(id);
    await runBlock("ls", { chat: "a" });
    expect(h.written).toEqual([]);
    // He clears his line and presses Return on an empty prompt: no command starts.
    for (const s of [...term.shells]) if (s.id !== id) closeShell(s.id);
    term.docks[term.shells[0].pane!].active = id;
    prompt(id);
    await runBlock("ls", { chat: "a" });
    expect(h.written).toEqual([[id, "\x1b[200~ls\x1b[201~\r"]]);
  });

  it("his shell in another folder than the chat's: a new tab in the chat's folder (blocker 2529)", async () => {
    const row = await newShell();
    prompt(row!.id, "/work/sub");
    await runBlock("ls", { chat: "a" });
    expect(h.written).toEqual([]);
    expect(h.run).toEqual([{ cwd: "/work", command: "ls" }]);
  });

  it("a mark with another token (a program printing one) is not his prompt", async () => {
    const row = await newShell();
    prompt(row!.id);
    started(row!.id);
    prompt(row!.id, "/work", "forged");
    await runBlock("ls", { chat: "a" });
    expect(h.written).toEqual([]);
  });

  it("before the line editor is reading (no bracketed paste yet): a new tab", async () => {
    const row = await newShell();
    data(row!.id, "\x1b]1202;tok;A;/work\x07% ");
    await runBlock("ls", { chat: "a" });
    expect(h.written).toEqual([]);
  });

  it("a mark split across two reads is still read, and no part of it reaches the chat", async () => {
    const id = await idleShell();
    await runBlock("echo x", { chat: "a" });
    started(id);
    data(id, "x\r\n\x1b]1202;to");
    data(id, "k;D;0\x07");
    await settle();
    expect(queued("a")).toEqual([{ command: "echo x", status: "exit 0", output: "x" }]);
  });

  it("Stop sends ⌃C and never kills his shell; past the grace the block is let go as stopped", async () => {
    vi.useFakeTimers();
    try {
      const id = await idleShell();
      await runBlock("sleep 100", { chat: "a" });
      started(id);
      data(id, "zz\r\n");
      await stopRun(id);
      expect(h.written.at(-1)).toEqual([id, "\u0003"]);
      await vi.advanceTimersByTimeAsync(STOP_GRACE_MS + 10);
      expect(h.closed).toEqual([]);
      expect(term.shells[0].exit).toBeNull();
      expect(queued("a")).toEqual([{ command: "sleep 100", status: "stopped by you", output: "zz" }]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("Queue behind a block in his shell runs in his shell when its prompt is back", async () => {
    const id = await idleShell();
    await runBlock("make", { chat: "a" });
    started(id);
    await queueBlock("echo next", { chat: "a" });
    expect(term.shells[0].queue).toHaveLength(1);
    ended(id, 0);
    await settle();
    // The queued block waits for the prompt, then is typed in.
    prompt(id);
    await new Promise((r) => setTimeout(r, 120));
    expect(h.written.at(-1)).toEqual([id, "\x1b[200~echo next\x1b[201~\r"]);
    expect(h.run).toEqual([]);
  });
});
