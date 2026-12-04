// The 1121 review's window fixes (notes/runner-design/1121-review-2026-12-03.md): a message sent into a
// running reply (finding 1), Codex's delivered line (7), Edit's Save greyed (8).
import { describe, expect, it } from "vitest";
import { codexMidTurn } from "./codexMidTurn";
import { CODEX_MID_TURN, CODEX_SAVE_EDIT, offReason } from "./engineCaps";
import { CODEX_DELIVERED_AFTER, deliveredNotice } from "./midTurn";
import { liveFlags } from "./state.svelte";
import type { SessionEvent } from "./types";

const AT = "2026-12-03T20:00:00Z";
const user = (text: string): SessionEvent => ({ event: "user_message", text, at: AT }) as SessionEvent;
const mark = (id: string, agent = "codex"): SessionEvent => ({ event: "agent_session", agent, id, at: AT });
const reply = (text: string, stop = "end_turn", tokens = 10): SessionEvent =>
  ({
    event: "assistant_message",
    model: "gpt-fake-large",
    blocks: [{ type: "text", text }],
    stop_reason: stop,
    usage: { input_tokens: tokens, output_tokens: tokens },
    at: AT,
  }) as SessionEvent;
const mids = (evs: SessionEvent[]) => [...codexMidTurn(evs, liveFlags(evs))];

describe("finding 1: a message sent into a running reply", () => {
  it("is the steer only — not a turn's opening, not one whose turn never started", () => {
    const evs = [
      user("count to 400"), // 0
      mark("thr"),
      mark("thr#t1"),
      reply("1 2 3"),
      user("stop and say BANANA"), // 4: the steer
      reply("BANANA"),
      user("again"), // 6
      mark("thr#t2"),
      reply("ok"),
      user("this one fails"), // 9
      reply("No reply: no server", "error: no server", 0),
    ];
    expect(mids(evs)).toEqual([4]);
  });

  it("is never found in an item-1120 chat, a Claude chat, or once rewound", () => {
    expect(mids([user("one"), mark("thr"), reply("a"), user("two"), reply("b")])).toEqual([]);
    expect(mids([user("one"), mark("s-1", "claude-code"), reply("a"), user("two"), reply("b")])).toEqual([]);
    const rewound = [user("x"), mark("thr#t1"), reply("a"), user("steer"), reply("b"), { event: "rewind", to: 3, at: AT } as SessionEvent];
    expect(mids(rewound)).toEqual([]);
  });

  it("greys with one sentence, Rust's own", () => {
    expect(CODEX_MID_TURN).toMatch(/^Codex's history can only be cut where a reply starts/);
    expect(CODEX_MID_TURN.split(". ").length).toBe(1);
  });
});

describe("finding 7: Codex's delivered line", () => {
  it("names ChatGPT and its next step; a Claude chat's line is as before", () => {
    expect(deliveredNotice(CODEX_DELIVERED_AFTER, "stop now\nmore", true)).toBe(
      "Delivered mid-reply — ChatGPT reads it at its next step: “stop now”",
    );
    expect(deliveredNotice("after Bash", "hi")).toBe("Delivered mid-reply, after Bash — Claude is reading it now: “hi”");
  });
});

describe("finding 8: Edit's Save on a ChatGPT chat", () => {
  it("is greyed with Rust's refusal; other engines keep it", () => {
    expect(offReason("codex", "saveEdit")).toBe(CODEX_SAVE_EDIT);
    expect(offReason("claude-code", "saveEdit")).toBeNull();
    expect(offReason("api", "saveEdit")).toBeNull();
  });
});
