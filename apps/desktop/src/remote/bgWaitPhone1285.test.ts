import { describe, expect, it } from "vitest";
import { emptyTurn, foldTurnEvent } from "./client";
import { liveGrowth, phoneBgWait } from "./bgWaitPhone";

const BG = "Command running in background with ID: b7x2k9q. Output is being written to: /tmp/x";
const seen = (_id: string, now: number) => now - 60_000;

function turn(evs: Parameters<typeof foldTurnEvent>[1][]) {
  return evs.reduce(foldTurnEvent, emptyTurn());
}

describe("item 1285: the phone reads a background step from its live call rows", () => {
  it("a background Bash with no later call naming it is what the reply waits on", () => {
    const live = turn([
      { type: "tool_call", id: "t1", name: "Bash", input: { command: "bin/gloss.sh 48 110", description: "Gloss actions 48 to 110", run_in_background: true } },
      { type: "tool_result", tool_use_id: "t1", name: "Bash", content: BG, is_error: false },
    ]);
    const w = phoneBgWait(live.tools, 100_000, seen);
    expect(w).toMatchObject({ label: "Gloss actions 48 to 110", background: true, more: 0, command: "bin/gloss.sh 48 110", since: 40_000 });
  });
  it("a later call naming its id means the model came back to it", () => {
    const live = turn([
      { type: "tool_call", id: "t1", name: "Bash", input: { command: "x", run_in_background: true } },
      { type: "tool_result", tool_use_id: "t1", name: "Bash", content: BG, is_error: false },
      { type: "tool_call", id: "t2", name: "BashOutput", input: { bash_id: "b7x2k9q" } },
      { type: "tool_result", tool_use_id: "t2", name: "BashOutput", content: "done", is_error: false },
    ]);
    expect(phoneBgWait(live.tools, 100_000, seen)).toBeNull();
  });
  it("a call still running is not a background wait (its row shows it)", () => {
    const live = turn([{ type: "tool_call", id: "t1", name: "Bash", input: { command: "sleep 9" } }]);
    expect(phoneBgWait(live.tools, 100_000, seen)).toBeNull();
  });
  it("a huge input is kept as its head, and the growth signature moves on a result", () => {
    const big = { content: "x".repeat(9000), file_path: "/a" };
    const a = turn([{ type: "tool_call", id: "t1", name: "Write", input: big }]);
    expect(JSON.stringify(a.tools[0]!.waitIn).length).toBeLessThan(4100);
    const b = foldTurnEvent(a, { type: "tool_result", tool_use_id: "t1", name: "Write", content: "ok", is_error: false });
    expect(liveGrowth(a.text, a.tools)).not.toBe(liveGrowth(b.text, b.tools));
  });
});
