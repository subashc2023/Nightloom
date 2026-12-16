/**
 * Item 1302b: every "is this a command" check in the window counts any
 * engine's command call — ChatGPT's and Gemini's `shell` as well as Claude's
 * Bash — never a literal "Bash".
 */
import { describe, expect, it } from "vitest";
import { isCommandCall } from "./agentCommands";
import { withdrawnWords } from "./helperCards";
import { rewoundWrites } from "./rewoundFiles";
import { artifactsOf, writtenText } from "./handoffCarry";
import { chaptersOf } from "./chapters";
import { liveFlags } from "./state.svelte";
import type { SessionEvent } from "./types";

const at = "2026-12-15T12:00:00Z";
const user = (text: string): SessionEvent => ({ event: "user_message", text, at });
const reply = (...blocks: unknown[]): SessionEvent =>
  ({ event: "assistant_message", model: "m", blocks, stop_reason: null, usage: { input_tokens: 0, output_tokens: 0 }, at }) as unknown as SessionEvent;
const use = (id: string, name: string, input: Record<string, unknown>) => ({ type: "tool_use", id, name, input });
const result = (id: string, name: string, content: string, is_error = false): SessionEvent => ({
  event: "tool_result",
  tool_use_id: id,
  name,
  content,
  is_error,
  at,
});

describe("1302b: ChatGPT's and Gemini's `shell` calls are commands everywhere", () => {
  it("is a command on every engine, and nothing else is", () => {
    for (const n of ["Bash", "bash", "PowerShell", "shell"]) expect(isCommandCall(n)).toBe(true);
    for (const n of ["Read", "apply_patch", "BashOutput", "web_search"]) expect(isCommandCall(n)).toBe(false);
  });

  it("a helper's withdrawn command card says command", () => {
    expect(withdrawnWords("shell")).toBe("A helper stopped waiting for its command, so it did not run.");
  });

  it("a rewind lists the files a shell command wrote", () => {
    const events = [user("go"), reply(use("s", "shell", { command: "echo x > notes/out.md" })), result("s", "shell", "")];
    expect(rewoundWrites(events, events.map(() => true), 0)).toEqual([{ path: "notes/out.md", how: "shell", tool: "shell" }]);
  });

  it("a hand-off carries a shell command's commits, paths and words", () => {
    const events = [
      user("go"),
      reply(use("s", "shell", { command: "python3 bin/run.py && git commit -m x" })),
      result("s", "shell", "[w-1302b 1a2b3c4d] 1302: shell counts\n 1 file changed"),
    ];
    const a = artifactsOf(events, events.map(() => true), events.length - 1);
    expect(a.commits).toEqual([{ sha: "1a2b3c4d", subject: "1302: shell counts" }]);
    expect(a.shell.map((p) => p.path)).toContain("bin/run.py");
    expect(writtenText({ id: "s", name: "shell", input: { command: "ls" } } as never)).toBe("ls");
  });

  it("a shell commit is a chapter", () => {
    const evs = [user("go"), reply(use("s", "shell", { command: "git commit -m x" })), result("s", "shell", "[w 1a2b3c4] 1302: tests")];
    expect(chaptersOf(evs, liveFlags(evs)).map((c) => c.kind)).toContain("commit");
  });
});
