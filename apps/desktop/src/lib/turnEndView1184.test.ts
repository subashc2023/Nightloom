import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { SessionEvent } from "./types";
import { adoptsRead, ghostLanded } from "./turnEndView";

/**
 * Item 1184 (2026-12-05 9:33 AM): chat d35b6178's turn (9:17–9:33 AM) ended,
 * and the screen showed the chat up to his message and nothing after it for
 * ~5 min while the log on disk held the whole turn. The machine's load was
 * 100–215; that turn's first text painted 257 s after it was emitted.
 *
 * The turn's end clears the live reply and re-reads the log; the transcript
 * draws the last live segments as a ghost in between. The ghost went after a
 * fixed 2 s. These tests feed the incident's log (its entry kinds — his text
 * stays out of the repo) through a re-read that takes 300 s.
 */

// The 72 entry kinds of the backup (~/.nightloom/backups/lost-reply-2026-12-05-0935/,
// read 2026-12-05): his message at 38, his mid-turn message at 45, the turn's title at 71.
const KINDS = [
  "session_created", "thread", "user_message", "assistant_message", "tool_result", "tool_result", "tool_result",
  "assistant_message", "agent_session", "title", "user_message", "assistant_message", "tool_result", "assistant_message",
  "tool_result", "assistant_message", "tool_result", "assistant_message", "tool_result", "assistant_message", "tool_result",
  "assistant_message", "tool_result", "assistant_message", "tool_result", "assistant_message", "tool_result",
  "assistant_message", "tool_result", "assistant_message", "tool_result", "assistant_message", "tool_result",
  "assistant_message", "tool_result", "assistant_message", "tool_result", "assistant_message", "user_message",
  "assistant_message", "tool_result", "assistant_message", "tool_result", "tool_result", "assistant_message",
  "user_message", "assistant_message", "tool_result", "assistant_message", "tool_result", "assistant_message",
  "tool_result", "assistant_message", "tool_result", "assistant_message", "tool_result", "assistant_message",
  "tool_result", "assistant_message", "tool_result", "assistant_message", "tool_result", "assistant_message",
  "tool_result", "assistant_message", "tool_result", "assistant_message", "tool_result", "assistant_message",
  "tool_result", "assistant_message", "title",
];
const log = (kinds: string[]) => kinds.map((event, i) => ({ event, at: `t${i}` }) as unknown as SessionEvent);
const FULL = log(KINDS);
/** On screen at the turn's end: the log before the turn, and his message (38). */
const SHOWN = FULL.slice(0, 39);

/**
 * The transcript's ghost, as `transcript/logic.svelte.ts` keeps it: taken when
 * the live reply clears, dropped when the log on screen is replaced. `old` is
 * the rule before 1184 (any new array, or 2 s); the other is the fix.
 */
function ghostRun(rule: "old" | "fixed") {
  let ghost: boolean;
  let base = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  return {
    end(shown: SessionEvent[]) {
      ghost = true;
      base = shown.length;
      if (rule === "old") timer = setTimeout(() => (ghost = false), 2000);
    },
    replaced(events: SessionEvent[]) {
      if (!ghost) return;
      if (rule === "old" || ghostLanded(events, base)) {
        ghost = false;
        if (timer) clearTimeout(timer);
      }
    },
    get ghost() {
      return ghost;
    },
  };
}

/** What the reader sees after his message: the ghost, or the log's entries past it. */
function afterHisMessage(events: SessionEvent[], ghost: boolean): string {
  if (ghost) return "the reply (ghost)";
  return events.length > 39 ? "the reply (recorded)" : "nothing";
}

describe("1184: a finished turn stays on screen until its record lands", () => {
  afterEach(() => vi.useRealTimers());

  it("repro: the old 2 s ghost leaves nothing after his message during a 300 s re-read", async () => {
    vi.useFakeTimers();
    const g = ghostRun("old");
    let events = SHOWN;
    g.end(events);
    const read = new Promise<SessionEvent[]>((r) => setTimeout(() => r(FULL), 300_000));
    void read.then((e) => {
      events = e;
      g.replaced(e);
    });
    await vi.advanceTimersByTimeAsync(2_001);
    expect(afterHisMessage(events, g.ghost)).toBe("nothing"); // his "all its response is gone"
    await vi.advanceTimersByTimeAsync(300_000);
    expect(afterHisMessage(events, g.ghost)).toBe("the reply (recorded)"); // "alr now it's back"
  });

  it("fixed: the reply is on screen at every moment of a 300 s re-read", async () => {
    vi.useFakeTimers();
    const g = ghostRun("fixed");
    let events = SHOWN;
    g.end(events);
    const read = new Promise<SessionEvent[]>((r) => setTimeout(() => r(FULL), 300_000));
    void read.then((e) => {
      events = e;
      g.replaced(e);
    });
    for (let t = 0; t < 300; t += 10) {
      await vi.advanceTimersByTimeAsync(10_000);
      expect(afterHisMessage(events, g.ghost)).not.toBe("nothing");
    }
    await vi.advanceTimersByTimeAsync(1_000);
    expect(afterHisMessage(events, g.ghost)).toBe("the reply (recorded)");
  });

  it("another write to the log in the wait (a title) does not take the ghost", () => {
    const g = ghostRun("fixed");
    g.end(SHOWN);
    g.replaced(log([...KINDS.slice(0, 39), "title"]));
    expect(g.ghost).toBe(true);
    g.replaced(FULL);
    expect(g.ghost).toBe(false);
  });

  it("the record lands whether or not his mid-turn message was drawn first", () => {
    expect(ghostLanded(FULL, 39)).toBe(true);
    expect(ghostLanded(FULL, 40)).toBe(true);
    // A read taken before the turn was flushed holds nothing past his message.
    expect(ghostLanded(FULL.slice(0, 39), 39)).toBe(false);
  });

  it("the turn's-end read never replaces the screen with fewer recorded entries", () => {
    // Shown after the record landed; a stale read (the log before the turn) is refused.
    expect(adoptsRead(FULL, SHOWN)).toBe(false);
    expect(adoptsRead(SHOWN, FULL)).toBe(true);
    expect(adoptsRead(FULL, FULL)).toBe(true);
    // His message drawn at Send that the backend refused still leaves with the read.
    expect(adoptsRead([...SHOWN, ...log(["user_message"])], SHOWN.slice(0, 38))).toBe(true);
  });

  it("the incident's own backup, when on this Mac, has the kinds above", () => {
    const p = join(homedir(), ".nightloom/backups/lost-reply-2026-12-05-0935/d35b6178-2f34-4f35-8a94-1a94fe869f4d.jsonl");
    if (!existsSync(p)) return;
    const kinds = readFileSync(p, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((l) => (JSON.parse(l) as { event: string }).event);
    expect(kinds).toEqual(KINDS);
    expect(ghostLanded(kinds.map((event) => ({ event })), 39)).toBe(true);
  });
});
