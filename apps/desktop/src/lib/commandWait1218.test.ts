import { describe, expect, it } from "vitest";
import { gapPhase } from "./liveContext";
import asideSrc from "./AsideTranscript.svelte?raw";
import logicSrc from "./assistantMessage/logic.svelte.ts?raw";

// Item 1218 (his bug, 2026-12-06, his shot notes/runner-design/1218-his-shot-2026-12-06.png): an aside waiting on a
// background Bash ("Gloss actions 48 to 110 with GLM 5.3") said "Nothing has come back for 3 min 58 s — Claude Code
// may be stuck" and the working row "reading the chat · 4 min 27 s". Both must name the command and how long it ran.
// His note: "reading the chat" also showed at the very end of a thinking block.
const mod = await import("./commandWait").catch(() => null);

const bash = (id: string, description: string, result: string | null, input: Record<string, unknown> = {}) => ({
  kind: "tool",
  call: { id, name: "Bash", input: { command: "python3 gloss.py", description, ...input }, result: result === null ? null : { content: result, is_error: false } },
});
const BG = "Command running in background with ID: b7xk2q. Output is being written to: /tmp/claude-501/x/tasks/b7xk2q.output";
const HIS = [
  bash("t1", "Read gloss prompt and script options", "…"),
  bash("t2", "Tighten gloss prompt; drop 48-49 glosses for redo", "…"),
  bash("t3", "Gloss actions 48 to 110 with GLM 5.3", BG, { run_in_background: true }),
  { kind: "text", text: "GLM is now glossing actions 48 to 110 in the background (63 calls)…" },
];
const at = (id: string, now: number) => (id ? 1_000 : now);

describe("item 1218: what the turn waits on", () => {
  it("his shot: the background Bash, by its description, with how long it has run", () => {
    expect(mod).not.toBeNull();
    const w = mod!.commandWait(HIS, 268_000, at)!;
    expect(w).toMatchObject({ label: "Gloss actions 48 to 110 with GLM 5.3", background: true, more: 0 });
    expect(mod!.commandLine(w, 268_000)).toBe("waiting on “Gloss actions 48 to 110 with GLM 5.3” · in the background · 4 min 27 s");
    // Tooltip: two short lines, numbers first.
    expect(mod!.commandTip(w, 268_000).split("\n")).toEqual(["4 min 27 s on this background command", "The reply goes on when it ends"]);
  });
  it("a later call that names its task (reads its output, TaskOutput, KillShell) means the model came back to it", () => {
    const back = [...HIS, bash("t4", "Read the gloss output", "…", { command: "tail /tmp/claude-501/x/tasks/b7xk2q.output" })];
    expect(mod!.commandWait(back, 5_000, at)).toBeNull();
  });
  it("a call still running is what it waits on, foreground", () => {
    const w = mod!.commandWait([bash("t1", "Run the eval", null)], 61_000, at)!;
    expect(w).toMatchObject({ label: "Run the eval", background: false });
    expect(mod!.commandLine(w, 61_000)).toBe("waiting on “Run the eval” · 1 min 0 s");
  });
  it("no command, no wait: the stuck notice stays for real silence", () => {
    expect(mod!.commandWait([{ kind: "text", text: "hi" }], 5_000, at)).toBeNull();
    expect(mod!.commandWait([bash("t1", "ls", "a b")], 5_000, at)).toBeNull();
  });
  it("the aside's notice names the command instead of calling it stuck; the stuck words stay for silence", () => {
    // Item 1285: a background step is the lit-edge card first; a foreground command keeps 1218's named line.
    expect(asideSrc.indexOf("{#if bgCmd && !waiting}")).toBeGreaterThan(-1);
    const i = asideSrc.indexOf("{:else if asking && cmd && !waiting}");
    expect(i).toBeGreaterThan(-1);
    expect(asideSrc.indexOf("may be stuck")).toBeGreaterThan(i);
    expect(asideSrc).toMatch(/\{:else if asking && wait\?\.kind === "stalled" && !waiting\}/);
    expect(logicSrc).toMatch(/cmdWait \? commandLine\(cmdWait, now\)/);
  });
});

describe("item 1218: \"reading the chat\" only in a real gap", () => {
  const r = { exact: 1000, estimate: 0, rough: false, steps: 3, at: 100, roundAt: 100 };
  const marks = { sentAt: 50, resultAt: 200, callAt: 150 };
  it("a thinking-first round clears it at its first block, with no round mark (ChatGPT, Gemini, an aside)", () => {
    const thinking = [bash("t1", "ls", "a"), { kind: "thinking", text: "Let me look", done: false }];
    expect(gapPhase(r, { ...marks, gap: mod!.tailIsGap(thinking) })).toBeNull();
    expect(gapPhase(null, { ...marks, gap: mod!.tailIsGap(thinking) })).toBeNull();
    expect(gapPhase(null, { ...marks, gap: mod!.tailIsGap(HIS) })).toBeNull();
  });
  it("still reading after a result came back and nothing streamed since", () => {
    expect(gapPhase(r, { ...marks, gap: mod!.tailIsGap([bash("t1", "ls", "a")]) })).toEqual({ kind: "reading", tokens: 1000 });
    expect(gapPhase(null, { ...marks, gap: mod!.tailIsGap([]) })).toEqual({ kind: "reading", tokens: null });
  });
});
