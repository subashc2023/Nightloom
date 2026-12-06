import { describe, expect, it } from "vitest";
import { MarkScanner, newPromptState, applyMark, noteKeysIn, canHost, hostedInput, isTerminalReply } from "./terminal";
import type { Segment, ToolCallView } from "./state.svelte";
import type { SessionEvent } from "./types";
import {
  clampHeight,
  clockLabel,
  droppedMarker,
  trimPending,
  decodeBase64,
  exitLabel,
  filesChanged,
  focusedChord,
  isRunning,
  latestCall,
  shortCwd,
  tabLabel,
  terminalChord,
  turnStartedAt,
  type ShellRow,
} from "./terminal";

// The terminal pane (nightshift backlog 113): the strip's states, the
// chords and the notice row's counts, pinned without a DOM.

function row(over: Partial<ShellRow> = {}): ShellRow {
  return { id: 1, shell: "zsh", title: "zsh", cwd: "/Users/s/proj", pid: 42, exit: null, ...over };
}

function call(over: Partial<ToolCallView> = {}): ToolCallView {
  return { id: "toolu_1", name: "Bash", input: {}, result: null, ...over };
}

describe("the strip's tabs (board 12c)", () => {
  it("reads the shell while nothing runs and the command while it does", () => {
    expect(tabLabel(row())).toBe("zsh");
    expect(isRunning(row())).toBe(false);
    const busy = row({ title: "npm" });
    expect(tabLabel(busy)).toBe("npm");
    expect(isRunning(busy)).toBe(true);
  });

  it("an exited shell is its name with the code in the label", () => {
    const gone = row({ title: "sh", exit: { code: 1, signal: null } });
    expect(tabLabel(gone)).toBe("zsh");
    expect(isRunning(gone)).toBe(false);
    expect(exitLabel(gone)).toBe("exit 1");
    expect(exitLabel(row({ exit: { code: null, signal: "SIGHUP" } }))).toBe("ended (SIGHUP)");
    expect(exitLabel(row())).toBeNull();
  });
});

describe("the folder as the boards write it", () => {
  it("shortens the home and elides the middle", () => {
    const home = "/Users/swaraag";
    expect(shortCwd("/Users/swaraag/Documents/CS/Nightloom/Value-Generalization", home)).toBe("~/…/Value-Generalization");
    expect(shortCwd("/Users/swaraag/proj", home)).toBe("~/proj");
    expect(shortCwd("/Users/swaraag", home)).toBe("~");
    expect(shortCwd("/opt/homebrew/lib", home)).toBe("/opt/…/lib");
    expect(shortCwd("/tmp", null)).toBe("/tmp");
    expect(shortCwd("/", null)).toBe("/");
  });
});

describe("the chords", () => {
  const k = (code: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean }> = {}) => ({
    code,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    ...mods,
  });

  it("⌃` alone is the pane's chord", () => {
    expect(terminalChord(k("Backquote", { ctrlKey: true }))).toBe(true);
    expect(terminalChord(k("Backquote", { ctrlKey: true, shiftKey: true }))).toBe(false);
    expect(terminalChord(k("Backquote", { metaKey: true }))).toBe(false);
    expect(terminalChord(k("Backquote"))).toBe(false);
  });

  it("⌘T · ⌘W · ⌘⇧] · ⌘⇧[ act on shells only on macOS", () => {
    expect(focusedChord(k("KeyT", { metaKey: true }), true)).toBe("new");
    expect(focusedChord(k("KeyW", { metaKey: true }), true)).toBe("close");
    expect(focusedChord(k("BracketRight", { metaKey: true, shiftKey: true }), true)).toBe("next");
    expect(focusedChord(k("BracketLeft", { metaKey: true, shiftKey: true }), true)).toBe("prev");
    expect(focusedChord(k("KeyT", { metaKey: true, shiftKey: true }), true)).toBeNull();
    expect(focusedChord(k("KeyT", { ctrlKey: true }), false)).toBeNull();
    expect(focusedChord(k("KeyW", { ctrlKey: true }), true)).toBeNull();
  });
});

describe("the pane's height", () => {
  it("is clamped between the floor and most of the column", () => {
    expect(clampHeight(240, 800)).toBe(240);
    expect(clampHeight(10, 800)).toBe(96);
    expect(clampHeight(5000, 800)).toBe(640);
    expect(clampHeight(200, 100)).toBe(96);
  });
});

describe("the pty's bytes", () => {
  it("come out of the event's base64 whole, invalid UTF-8 and all", () => {
    // "hé" cut after the first byte of é: a string could not carry it.
    expect(Array.from(decodeBase64("aMM="))).toEqual([0x68, 0xc3]);
    expect(Array.from(decodeBase64(""))).toEqual([]);
  });
});

describe("the notice row while a Claude Code turn works here (12c)", () => {
  const segs: Segment[] = [
    { kind: "thinking", text: "…", done: true },
    { kind: "tool", call: call({ name: "Read", input: { file_path: "/p/notes/a.md" } }) },
    { kind: "tool", call: call({ name: "Edit", input: { file_path: "/p/notes/a.md" } }) },
    { kind: "tool", call: call({ name: "mcp__nightloom__write", input: { path: "/p/b.md" } }) },
    { kind: "tool", call: call({ name: "Edit", input: { file_path: "/p/notes/a.md" } }) },
    {
      kind: "tool",
      call: call({
        name: "Agent",
        input: {},
        children: [{ kind: "tool", call: call({ name: "Write", input: { file_path: "/p/c.md" } }) }],
      }),
    },
    { kind: "tool", call: call({ name: "Bash", input: { command: "git diff --stat" } }) },
  ];

  it("counts distinct files changed, a subagent's included", () => {
    expect(filesChanged(segs)).toBe(3);
    expect(filesChanged([])).toBe(0);
  });

  it("names the latest call the way the activity block does", () => {
    expect(latestCall(segs, "/p")).toBe("Bash git diff --stat");
    expect(latestCall(segs.slice(0, 3), "/p")).toBe("Edit notes/a.md");
    expect(latestCall(segs.slice(0, 3), null)).toBe("Edit /p/notes/a.md");
    expect(latestCall(segs.slice(0, 1), "/p")).toBeNull();
    const long = "x".repeat(80);
    expect(latestCall([{ kind: "tool", call: call({ input: { command: long } }) }], null)).toBe(
      `Bash ${"x".repeat(47)}…`,
    );
  });

  it("trims undrawn output from the front, whole chunks, and names the loss", () => {
    const c = (n: number) => new Uint8Array(n);
    const q = [c(400), c(300), c(300), c(100)];
    const t = trimPending(q, 1000);
    expect(t.chunks.map((x) => x.length)).toEqual([c(300), c(300), c(100)].map((x) => x.length));
    expect(t.dropped).toBe(400);
    const same = trimPending(q, 1100);
    expect(same.chunks).toBe(q);
    expect(same.dropped).toBe(0);
    expect(trimPending([], 10)).toEqual({ chunks: [], dropped: 0 });
    expect(droppedMarker(300 * 1024)).toContain("300 KB of output not shown");
  });

  it("counts the clock from the newest user message", () => {
    const events: SessionEvent[] = [
      { event: "user_message", text: "a", at: "2026-09-17T03:00:00Z" },
      { event: "user_message", text: "b", at: "2026-09-17T03:05:00Z" },
    ] as SessionEvent[];
    expect(turnStartedAt(events)).toBe(Date.parse("2026-09-17T03:05:00Z"));
    expect(turnStartedAt([])).toBeNull();
    expect(clockLabel(41_000)).toBe("41 s");
    expect(clockLabel(123_000)).toBe("2 min 3 s");
  });
});

describe("1202: his zsh's prompt marks", () => {
  const enc = (t: string) => new TextEncoder().encode(t);
  const feedAll = (st: ReturnType<typeof newPromptState>, sc: InstanceType<typeof MarkScanner>, t: string) => {
    for (const m of sc.feed(enc(t)).marks) applyMark(st, m, "tok");
  };
  const row = { id: 1, shell: "zsh", title: "zsh", cwd: "/w", pid: 1, exit: null, mark: "tok" };

  it("reads A, C, D and the paste mode, a mark split anywhere included", () => {
    const text = "x\x1b]1202;tok;A;/w/a;b\x07% \x1b[?2004h";
    for (let cut = 0; cut <= text.length; cut++) {
      const sc = new MarkScanner();
      const marks = [...sc.feed(enc(text.slice(0, cut))).marks, ...sc.feed(enc(text.slice(cut))).marks];
      expect(marks.map((m) => [m.kind, m.arg])).toEqual([
        ["A", "/w/a;b"],
        ["P", "h"],
      ]);
    }
  });
  it("an idle empty prompt in the folder can host; typing, a running command, another folder, another token cannot", () => {
    const sc = new MarkScanner();
    const st = newPromptState();
    feedAll(st, sc, "\x1b]1202;tok;A;/w\x07% \x1b[?2004h");
    expect(canHost(row, st, "/w")).toBe(true);
    expect(canHost(row, st, "/w/")).toBe(true);
    expect(canHost(row, st, "/other")).toBe(false);
    expect(canHost({ ...row, mark: "else" }, st, "/w")).toBe(false);
    expect(canHost({ ...row, exit: { code: 0, signal: null } }, st, "/w")).toBe(false);
    noteKeysIn(st, "\x1b[3;1R");
    expect(canHost(row, st, "/w")).toBe(true);
    noteKeysIn(st, "l");
    expect(canHost(row, st, "/w")).toBe(false);
    feedAll(st, sc, "\x1b]1202;tok;A;/w\x07\x1b[?2004h");
    expect(canHost(row, st, "/w")).toBe(true);
    feedAll(st, sc, "\x1b[?2004l\x1b]1202;tok;C\x07");
    expect(canHost(row, st, "/w")).toBe(false);
  });
  it("tells xterm's replies from keys", () => {
    expect(isTerminalReply("\x1b[12;40R")).toBe(true);
    expect(isTerminalReply("\x1b[?1;2c")).toBe(true);
    expect(isTerminalReply("\x1b[A")).toBe(false);
    expect(isTerminalReply("ls")).toBe(false);
  });
  it("types a block as one bracketed paste, then Return", () => {
    expect(hostedInput("a\r\nb\n\n")).toBe("\x1b[200~a\nb\x1b[201~\r");
  });
});
