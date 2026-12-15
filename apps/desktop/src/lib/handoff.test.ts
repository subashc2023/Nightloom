import { describe, expect, it } from "vitest";
import {
  AWAY_MS,
  RE_ASK,
  WRAP_UP,
  noteCodeProject,
  autoQueues,
  extractStartPrompt,
  isAway,
  lastReplyText,
  nextStage,
  isStaleWrapUp,
  parseStored,
  queueHold,
  replaceStaleWrapUp,
} from "./handoff.svelte";
import { SECTIONS, SECTIONS_MARK, wrapUpWithSections } from "./handoffCarry";
import type { SessionEvent } from "./types";

// The context-full hand-off (nightshift backlog 086; pass 2 per blocker
// 120): the stage machine that decides when the wrap-up is asked, the away
// rule, and the start prompt read out of the reply — tested as the pure
// functions they are, since the running app could not be driven the day
// they were built.

describe("nextStage", () => {
  it("arms once the fill crosses the chat's threshold, and not before", () => {
    expect(nextStage("idle", 0.69, 0.7, 0)).toBe("idle");
    expect(nextStage("idle", 0.7, 0.7, 0)).toBe("due");
    expect(nextStage("idle", 0.95, 0.7, 0)).toBe("due");
  });

  it("holds due until the wrap-up goes, then wrapped after that turn", () => {
    expect(nextStage("due", 0.99, 0.7, 0)).toBe("due");
    expect(nextStage("wrapping", 0.8, 0.7, 0)).toBe("wrapped");
    expect(nextStage("wrapped", 0.8, 0.7, 0)).toBe("wrapped");
  });

  it("after Stay here, asks again only past the re-ask mark and higher than where it was dismissed", () => {
    // Dismissed at 72%: the same fill, and anything under 85%, is quiet.
    expect(nextStage("idle", 0.72, 0.7, 0.72)).toBe("idle");
    expect(nextStage("idle", 0.8, 0.7, 0.72)).toBe("idle");
    expect(nextStage("idle", RE_ASK, 0.7, 0.72)).toBe("due");
    // Dismissed at 90%: 88% does not re-ask, 91% does.
    expect(nextStage("idle", 0.88, 0.7, 0.9)).toBe("idle");
    expect(nextStage("idle", 0.91, 0.7, 0.9)).toBe("due");
  });

  // Item 390 (his bug): a rewind under the mark puts the notice away.
  it("goes back to idle when the fill drops under the mark", () => {
    expect(nextStage("due", 0.5, 0.7, 0)).toBe("idle");
    expect(nextStage("wrapped", 0.5, 0.7, 0)).toBe("idle");
    expect(nextStage("wrapping", 0.5, 0.7, 0)).toBe("wrapped");
  });

  it("respects a per-chat threshold lower or higher than the default", () => {
    expect(nextStage("idle", 0.05, 0.03, 0)).toBe("due");
    expect(nextStage("idle", 0.8, 0.9, 0)).toBe("idle");
  });
});

describe("the wrap-up text", () => {
  it("names the file, its contents, the <handoff> tags and the stop", () => {
    expect(WRAP_UP).toContain("HANDOFF.md");
    // ~~`["what we were doing", "what is done", "what is next", "files that matter"]`~~ —
    // item 760: those parts are 747's fixed sections now, which the text names.
    expect(WRAP_UP).toContain('"Hand-off contents"');
    expect(WRAP_UP).not.toContain("files that matter");
    // ~~`toContain("start-prompt")`~~ — item 464: the tagged hand-off.
    expect(WRAP_UP).toContain("<handoff>");
    expect(WRAP_UP).toContain("</handoff>");
    expect(WRAP_UP).toContain("no code fence");
    expect(WRAP_UP).toContain("do not tell me to copy it");
    expect(WRAP_UP).not.toContain("start-prompt");
    expect(WRAP_UP).toMatch(/Then stop/);
  });

  it("is a message of its own: nothing marks it as appended (pass 1's rule and marker are gone)", () => {
    expect(WRAP_UP).not.toMatch(/^---/);
    expect(WRAP_UP).not.toContain("Added by Nightloom");
  });
});

// The away rule (blocker 120): no send and no keystroke for a minute, and
// the window not in front (or the chat not the open one). Both halves.
describe("isAway", () => {
  const t0 = 1_000_000;
  it("is present while he typed or sent within the minute, whatever the window", () => {
    expect(isAway(t0 + AWAY_MS - 1, t0, false, true)).toBe(false);
    expect(isAway(t0 + AWAY_MS - 1, t0, false, false)).toBe(false);
  });
  it("is present after a quiet minute when the window is in front on this chat", () => {
    expect(isAway(t0 + AWAY_MS, t0, true, true)).toBe(false);
  });
  it("is away after a quiet minute with the window behind, or the chat not the open one", () => {
    expect(isAway(t0 + AWAY_MS, t0, false, true)).toBe(true);
    expect(isAway(t0 + AWAY_MS, t0, true, false)).toBe(true);
    expect(isAway(t0 + 3 * AWAY_MS, t0, false, false)).toBe(true);
  });
});

// What puts the wrap-up in the queue by itself: the crossing, away, and
// never after a Stay here (blocker 121's default) — a notice he has seen
// never queues.
describe("autoQueues", () => {
  it("queues at the crossing when he is away", () => {
    expect(autoQueues("idle", "due", true, 0)).toBe(true);
  });
  it("only shows the notice when he is present", () => {
    expect(autoQueues("idle", "due", false, 0)).toBe(false);
  });
  it("never queues while a notice is already open, or on the wrap-up's own turn", () => {
    expect(autoQueues("due", "due", true, 0)).toBe(false);
    expect(autoQueues("wrapping", "wrapped", true, 0)).toBe(false);
    expect(autoQueues("idle", "idle", true, 0)).toBe(false);
  });
  it("never queues after a Stay here, even at the re-ask crossing", () => {
    expect(autoQueues("idle", "due", true, 0.72)).toBe(false);
  });
});

// The composer's queue (backlog 089) at a turn's end. ~~F11: due holds~~ —
// since pass 2 the wrap-up rides no message, so a notice holds nothing and
// the queued wrap-up goes through the queue; what holds is a Stop (F12) and
// the wrap-up's own turn having ended.
describe("queueHold", () => {
  it("lets the queue send itself when nothing was stopped and no hand-off just happened", () => {
    expect(queueHold("idle", false)).toBeNull();
    expect(queueHold("due", false)).toBeNull();
    expect(queueHold("wrapping", false)).toBeNull();
  });

  it("holds once HANDOFF.md is written, so no more work lands in the full chat unasked", () => {
    expect(queueHold("wrapped", false)).toBe("wrapped");
  });

  it("holds after a Stop, and names the hand-off first when both apply", () => {
    expect(queueHold("idle", true)).toBe("stopped");
    expect(queueHold("wrapped", true)).toBe("wrapped");
  });
});

// The start prompt: the last fenced block tagged start-prompt in the reply.
describe("extractStartPrompt", () => {
  it("takes the block's text, trimmed", () => {
    const reply = "Handoff written.\n\n```start-prompt\nRead HANDOFF.md, then notes/q5.md. Start with the correction.\n```\n";
    expect(extractStartPrompt(reply)).toBe("Read HANDOFF.md, then notes/q5.md. Start with the correction.");
  });

  it("takes the last block when there are several, and keeps its inner lines", () => {
    const reply = "```start-prompt\nfirst\n```\nthen, revised:\n```start-prompt\nRead A.\nRead B.\n\nDo C.\n```";
    expect(extractStartPrompt(reply)).toBe("Read A.\nRead B.\n\nDo C.");
  });

  it("accepts the tag beside other words on the fence line, and a closing fence without a newline", () => {
    expect(extractStartPrompt("```md start-prompt\nRead X.```")).toBe("Read X.");
    expect(extractStartPrompt("```text start-prompt title\nRead Y.\n```")).toBe("Read Y.");
  });

  it("finds nothing in an untagged block, an empty block, or plain text", () => {
    expect(extractStartPrompt("```\nRead HANDOFF.md\n```")).toBeNull();
    expect(extractStartPrompt("```start-prompt\n\n```")).toBeNull();
    expect(extractStartPrompt("Read HANDOFF.md and continue.")).toBeNull();
    expect(extractStartPrompt("")).toBeNull();
  });
});

describe("lastReplyText", () => {
  const at = "2026-09-16T12:00:00Z";
  const usage = { input_tokens: 1, output_tokens: 1 };
  it("joins the text blocks of the last assistant message and skips tool blocks", () => {
    const events = [
      { event: "user_message", text: "hi", at },
      {
        event: "assistant_message",
        model: "m",
        blocks: [{ type: "text", text: "old" }],
        stop_reason: null,
        usage,
        at,
      },
      { event: "user_message", text: "wrap up", at },
      {
        event: "assistant_message",
        model: "m",
        blocks: [
          { type: "text", text: "Handoff written." },
          { type: "tool_use", id: "t", name: "Write", input: {} },
          { type: "text", text: "```start-prompt\nRead HANDOFF.md.\n```" },
        ],
        stop_reason: null,
        usage,
        at,
      },
    ] as unknown as SessionEvent[];
    expect(lastReplyText(events)).toBe("Handoff written.\n```start-prompt\nRead HANDOFF.md.\n```");
    expect(extractStartPrompt(lastReplyText(events))).toBe("Read HANDOFF.md.");
  });
  it("is empty with no reply", () => {
    expect(lastReplyText([{ event: "user_message", text: "hi", at }] as SessionEvent[])).toBe("");
  });
});

// The stored preference: pass 1's shape (default, perChat) reads back
// unchanged, and pass 2's message fields default to the built-in text.
describe("parseStored", () => {
  it("reads pass 1's shape and fills the message fields", () => {
    const s = parseStored(JSON.stringify({ default: 0.5, perChat: { a: 0.9 } }));
    expect(s.default).toBe(0.5);
    expect(s.perChat).toEqual({ a: 0.9 });
    expect(s.message).toBeNull();
    expect(s.messages).toEqual({});
  });
  it("drops a bad ratio, a blank message and a malformed store", () => {
    const s = parseStored(JSON.stringify({ default: 3, perChat: { a: 0, b: 0.4 }, message: "  ", messages: { c: "", d: "Wrap." } }));
    expect(s.default).toBe(0.7);
    expect(s.perChat).toEqual({ b: 0.4 });
    expect(s.message).toBeNull();
    expect(s.messages).toEqual({ d: "Wrap." });
    expect(parseStored("{not json").default).toBe(0.7);
    expect(parseStored(null).messages).toEqual({});
  });
});

// The readings, end to end against the stores: the crossing while away
// puts the wrap-up in the chat's queue, Stay here takes it back, the
// wrap-up's own turn keeps the start prompt, a raised mark puts the notice
// away. `windowFocused` is false under node (no document), so `awayNow`
// depends on the activity clock alone here.
import {
  abortWrapUp,
  beginWrapUp,
  defaultMessage,
  handoff,
  hasOwnMessage,
  message,
  noteActivity,
  noteAgentTurnEnd,
  noteFill,
  noteRewound,
  reconsider,
  resetHandoff,
  setDefaultMessage,
  setMessage,
  setThreshold,
  stayHere,
  threshold,
} from "./handoff.svelte";
import { readDraft } from "./drafts.svelte";

describe("noteFill and the queue", () => {
  const at = "2026-09-16T12:00:00Z";
  const reply = (text: string): SessionEvent[] =>
    [
      { event: "user_message", text: "wrap up", at },
      { event: "assistant_message", model: "m", blocks: [{ type: "text", text }], stop_reason: null, usage: { input_tokens: 1, output_tokens: 1 }, at },
    ] as unknown as SessionEvent[];

  it("shows only the notice at the crossing when he is present", () => {
    resetHandoff();
    noteFill("chat-p", 75, 100, false);
    expect(handoff.stage).toBe("due");
    expect(handoff.queuedId).toBe(0);
    expect(readDraft("chat-p").queue).toHaveLength(0);
  });

  // ~~queues the wrap-up at the crossing when he is away~~ — item 1224: never without his click.
  it("1224: the crossing while away shows the notice and queues nothing; Stay here puts it away", () => {
    resetHandoff();
    noteFill("chat-a", 60, 100, true);
    expect(handoff.stage).toBe("idle");
    noteFill("chat-a", 72, 100, true);
    expect(handoff.stage).toBe("due");
    expect(readDraft("chat-a").queue).toHaveLength(0);
    expect(handoff.queuedId).toBe(0);
    noteFill("chat-a", 80, 100, true);
    expect(readDraft("chat-a").queue).toHaveLength(0);
    stayHere();
    expect(handoff.stage).toBe("idle");
    expect(handoff.dismissedAt).toBe(0.8);
    expect(readDraft("chat-a").queue).toHaveLength(0);
    // The re-ask crossing, away: the notice only (blocker 121's default).
    noteFill("chat-a", 0.9 * 100, 100, true);
    expect(handoff.stage).toBe("due");
    expect(readDraft("chat-a").queue).toHaveLength(0);
  });

  it("keeps the start prompt out of the wrap-up's reply at its turn's end, and not from a mid-turn reading", () => {
    resetHandoff();
    noteFill("chat-w", 75, 100, false);
    beginWrapUp("chat-w");
    expect(handoff.stage).toBe("wrapping");
    // The reading a usage event triggers while the wrap-up's turn runs.
    noteFill("chat-w", 78, 100, false);
    expect(handoff.stage).toBe("wrapping");
    noteAgentTurnEnd("chat-w", 80, 100, reply("Done.\n```start-prompt\nRead HANDOFF.md, then src/a.ts.\n```"));
    expect(handoff.stage).toBe("wrapped");
    expect(handoff.startPrompt).toBe("Read HANDOFF.md, then src/a.ts.");
  });

  it("keeps a chat's wrapped stage and start prompt across a reading for another chat (backlog 137)", () => {
    resetHandoff();
    noteFill("chat-x", 75, 100, false);
    beginWrapUp("chat-x");
    noteAgentTurnEnd("chat-x", 80, 100, reply("```start-prompt\nRead HANDOFF.md.\n```"));
    expect(handoff.stage).toBe("wrapped");
    // He opens chat Y to check something; its turn ends at a low fill.
    noteAgentTurnEnd("chat-y", 10, 100, reply("fine"));
    expect(handoff.chat).toBe("chat-y");
    expect(handoff.stage).toBe("idle");
    expect(handoff.startPrompt).toBeNull();
    // Back on X: still wrapped, the start prompt still found — no second
    // wrap-up is asked for, and nothing is queued while he is away.
    noteAgentTurnEnd("chat-x", 82, 100, reply("more"));
    expect(handoff.stage).toBe("wrapped");
    expect(handoff.startPrompt).toBe("Read HANDOFF.md.");
    expect(readDraft("chat-x").queue).toHaveLength(0);
    // Stay here on Y is Y's alone.
    noteFill("chat-y", 75, 100, false);
    expect(handoff.stage).toBe("due");
    stayHere();
    expect(handoff.dismissedAt).toBe(0.75);
    noteFill("chat-x", 82, 100, false);
    expect(handoff.stage).toBe("wrapped");
    expect(handoff.dismissedAt).toBe(0);
  });

  it("leaves the start prompt null when the reply has no block, and a failed wrap-up returns to the notice", () => {
    resetHandoff();
    noteFill("chat-n", 75, 100, false);
    beginWrapUp("chat-n");
    noteAgentTurnEnd("chat-n", 80, 100, reply("Handoff written."));
    expect(handoff.stage).toBe("wrapped");
    expect(handoff.startPrompt).toBeNull();
    abortWrapUp("chat-n");
    expect(handoff.stage).toBe("due");
  });

  it("puts the notice away when the chat's mark is raised above the fill, without counting as Stay here", () => {
    resetHandoff();
    noteFill("chat-r", 72, 100, true);
    expect(handoff.stage).toBe("due");
    expect(readDraft("chat-r").queue).toHaveLength(0);
    setThreshold("chat-r", 0.8);
    reconsider("chat-r");
    expect(handoff.stage).toBe("idle");
    expect(handoff.dismissedAt).toBe(0);
    expect(readDraft("chat-r").queue).toHaveLength(0);
    // Past the new mark it asks again; nothing is queued (1224).
    noteFill("chat-r", 81, 100, true);
    expect(handoff.stage).toBe("due");
    expect(readDraft("chat-r").queue).toHaveLength(0);
    setThreshold("chat-r", 0);
    expect(threshold("chat-r")).toBe(threshold(null));
  });

  it("counts a recent keystroke as present", () => {
    resetHandoff();
    noteActivity(Date.now());
    noteAgentTurnEnd("chat-k", 75, 100, reply("x"));
    expect(handoff.stage).toBe("due");
    expect(readDraft("chat-k").queue).toHaveLength(0);
  });
});

describe("the message, global and per chat", () => {
  it("falls back from the chat's own text to the Settings default to the built-in", () => {
    // Item 1007: the practices built-in is a code project's (HANDOFF.md or a backlog/).
    noteCodeProject("chat-m", true);
    noteCodeProject("chat-other", true);
    setDefaultMessage(WRAP_UP);
    expect(defaultMessage()).toBe(WRAP_UP);
    expect(message("chat-m")).toBe(WRAP_UP);
    setDefaultMessage("Wrap it up, my way.");
    expect(message("chat-m")).toBe("Wrap it up, my way.");
    setMessage("chat-m", "This chat's own.");
    expect(hasOwnMessage("chat-m")).toBe(true);
    expect(message("chat-m")).toBe("This chat's own.");
    expect(message("chat-other")).toBe("Wrap it up, my way.");
    // Typing the default back clears the chat's own; the built-in clears Settings'.
    setMessage("chat-m", "Wrap it up, my way.");
    expect(hasOwnMessage("chat-m")).toBe(false);
    setDefaultMessage("");
    expect(defaultMessage()).toBe("");
    setDefaultMessage(WRAP_UP);
    expect(message("chat-m")).toBe(WRAP_UP);
  });

  it("never queues a blank wrap-up", () => {
    resetHandoff();
    setMessage("chat-b", "");
    noteFill("chat-b", 75, 100, true);
    expect(handoff.stage).toBe("due");
    expect(readDraft("chat-b").queue).toHaveLength(0);
    setMessage("chat-b", WRAP_UP);
  });

  it("Reset the message drops the chat's own text rather than blanking it (found 2026-09-25)", () => {
    noteCodeProject("chat-c", true);
    setDefaultMessage(WRAP_UP);
    setMessage("chat-c", "Mine.");
    clearMessage("chat-c");
    expect(hasOwnMessage("chat-c")).toBe(false);
    expect(message("chat-c")).toBe(WRAP_UP);
  });
});

// The read order above the model's start prompt (backlog 193).
import {
  READ_ORDER,
  carryReadOrder,
  clearDefaultReadOrder,
  clearMessage,
  clearReadOrder,
  defaultReadOrder,
  firstMessage,
  hasOwnDefaultReadOrder,
  hasOwnReadOrder,
  readOrder,
  setDefaultReadOrder,
  setReadOrder,
} from "./handoff.svelte";

describe("the read order", () => {
  it("is practices §5's by default (blocker 366, question 11)", () => {
    for (const part of ["STATE AS OF", "HANDOFF.md", "backlog/INDEX.md", "blockers/INDEX.md", "one file per command"]) {
      expect(READ_ORDER).toContain(part);
    }
    expect(READ_ORDER.indexOf("HANDOFF.md")).toBeLessThan(READ_ORDER.indexOf("backlog/INDEX.md"));
    expect(READ_ORDER.indexOf("backlog/INDEX.md")).toBeLessThan(READ_ORDER.indexOf("blockers/INDEX.md"));
  });

  it("the wrap-up asks for a new STATE section, never an overwrite, and a start prompt that carries the read order itself (item 520)", () => {
    expect(WRAP_UP).toContain("## STATE AS OF");
    expect(WRAP_UP).toMatch(/never delete or rewrite/);
    expect(WRAP_UP).not.toMatch(/overwrite it/);
    expect(WRAP_UP).toMatch(/nothing is added above it/);
    expect(WRAP_UP.indexOf("HANDOFF.md section")).toBeLessThan(WRAP_UP.indexOf("blockers/INDEX.md"));
  });

  it("puts the read order above the start prompt, each only when there is one", () => {
    expect(firstMessage("Read A.", "Do B.")).toBe("Read A.\n\nDo B.");
    expect(firstMessage("Read A.", null)).toBe("Read A.");
    expect(firstMessage("  ", "Do B.")).toBe("Do B.");
    expect(firstMessage("", null)).toBe("");
  });

  it("falls back from the chat's own to the Settings default to the built-in; blanks are kept", () => {
    clearDefaultReadOrder();
    expect(defaultReadOrder()).toBe(READ_ORDER);
    expect(hasOwnDefaultReadOrder()).toBe(false);
    setDefaultReadOrder("Read NOTES.md.");
    expect(readOrder("chat-o")).toBe("Read NOTES.md.");
    setReadOrder("chat-o", "Read PLAN.md.");
    expect(hasOwnReadOrder("chat-o")).toBe(true);
    expect(readOrder("chat-o")).toBe("Read PLAN.md.");
    expect(readOrder("chat-other")).toBe("Read NOTES.md.");
    // A blank of the chat's own is kept: this chat wants none.
    setReadOrder("chat-o", "");
    expect(readOrder("chat-o")).toBe("");
    // Typing the default back clears the chat's own; Reset does too.
    setReadOrder("chat-o", "Read NOTES.md.");
    expect(hasOwnReadOrder("chat-o")).toBe(false);
    setReadOrder("chat-o", "x");
    clearReadOrder("chat-o");
    expect(hasOwnReadOrder("chat-o")).toBe(false);
    // The built-in typed back clears Settings'; a blank Settings stays blank.
    setDefaultReadOrder(READ_ORDER);
    expect(hasOwnDefaultReadOrder()).toBe(false);
    setDefaultReadOrder("");
    expect(defaultReadOrder()).toBe("");
    clearDefaultReadOrder();
  });

  it("goes on to the continuing chat only when the chat had its own", () => {
    setReadOrder("chat-p1", "Read P.");
    carryReadOrder("chat-p1", "chat-p2");
    expect(readOrder("chat-p2")).toBe("Read P.");
    carryReadOrder("chat-none", "chat-p3");
    expect(hasOwnReadOrder("chat-p3")).toBe(false);
  });

  it("reads the stored fields back, blank included, and defaults them when absent", () => {
    const s = parseStored(JSON.stringify({ default: 0.5, readOrder: "", readOrders: { a: "", b: "Read B.", c: 3 } }));
    expect(s.readOrder).toBe("");
    expect(s.readOrders).toEqual({ a: "", b: "Read B." });
    const old = parseStored(JSON.stringify({ default: 0.5 }));
    expect(old.readOrder).toBeNull();
    expect(old.readOrders).toEqual({});
  });
});

// Item 390 (his bug, 2026-10-18): a rewind back under the mark.
describe("noteRewound", () => {
  it("puts the notice away and asks afresh at the next crossing (1224: nothing was queued)", () => {
    resetHandoff();
    noteFill("rw390-a", 60, 100, true);
    noteFill("rw390-a", 75, 100, true);
    expect(handoff.stage).toBe("due");
    expect(readDraft("rw390-a").queue).toHaveLength(0);
    noteRewound("rw390-a", 40, 100);
    expect(handoff.stage).toBe("idle");
    expect(handoff.queuedId).toBe(0);
    noteFill("rw390-a", 72, 100, false);
    expect(handoff.stage).toBe("due");
  });

  it("forgets a Stay here once under the mark", () => {
    resetHandoff();
    noteFill("rw390-b", 75, 100, false);
    stayHere();
    expect(handoff.dismissedAt).toBe(0.75);
    noteRewound("rw390-b", 30, 100);
    expect(handoff.dismissedAt).toBe(0);
    noteFill("rw390-b", 71, 100, false);
    expect(handoff.stage).toBe("due");
  });

  it("leaves another chat's notice alone, and a redo past the mark queues nothing", () => {
    resetHandoff();
    noteFill("rw390-c", 75, 100, false);
    noteRewound("rw390-other", 10, 100);
    expect(handoff.chat).toBe("rw390-c");
    expect(handoff.stage).toBe("due");
    noteRewound("rw390-c", 40, 100);
    noteRewound("rw390-c", 80, 100);
    expect(handoff.stage).toBe("due");
    expect(handoff.queuedId).toBe(0);
  });
});

// Backlog 436 (blocker 1569): one stop point for both windows — the
// Settings percent or the 300k cap, whichever comes first; a chat's own
// percent is his explicit choice and is not capped.
import { CODE_CLOSE, DEFAULT_CAP_TOKENS, cap, cappedMark, mark, setCap } from "./handoff.svelte";

describe("the mark: 70% or 300k, whichever comes first", () => {
  it("is 140k on a 200k window and 300k on a 1M one", () => {
    expect(DEFAULT_CAP_TOKENS).toBe(300_000);
    expect(cappedMark(0.7, 300_000, 200_000) * 200_000).toBeCloseTo(140_000);
    expect(cappedMark(0.7, 300_000, 1_000_000) * 1_000_000).toBeCloseTo(300_000);
  });
  it("falls back to the percent with no window or no cap", () => {
    expect(cappedMark(0.7, 300_000, null)).toBe(0.7);
    expect(cappedMark(0.7, 300_000, 0)).toBe(0.7);
    expect(cappedMark(0.7, 0, 1_000_000)).toBe(0.7);
  });
  it("reads the cap back from storage, default 300k, 0 kept, junk dropped", () => {
    expect(parseStored(null).cap).toBe(300_000);
    expect(parseStored(JSON.stringify({ default: 0.7 })).cap).toBe(300_000);
    expect(parseStored(JSON.stringify({ cap: 0 })).cap).toBe(0);
    expect(parseStored(JSON.stringify({ cap: 250_000 })).cap).toBe(250_000);
    expect(parseStored(JSON.stringify({ cap: -5 })).cap).toBe(300_000);
    expect(parseStored(JSON.stringify({ cap: "x" })).cap).toBe(300_000);
  });
  it("asks at 300k on a 1M window and at 140k on a 200k one, end to end", () => {
    setThreshold(null, 0.7);
    setCap(300_000);
    resetHandoff();
    noteFill("cap-1m", 290_000, 1_000_000, false);
    expect(handoff.stage).toBe("idle");
    noteFill("cap-1m", 310_000, 1_000_000, false);
    expect(handoff.stage).toBe("due");
    resetHandoff();
    noteFill("cap-200k", 130_000, 200_000, false);
    expect(handoff.stage).toBe("idle");
    noteFill("cap-200k", 145_000, 200_000, false);
    expect(handoff.stage).toBe("due");
  });
  it("leaves a chat's own percent uncapped, and a raised own mark puts the notice away", () => {
    setThreshold(null, 0.7);
    setCap(300_000);
    resetHandoff();
    noteFill("cap-own", 310_000, 1_000_000, false);
    expect(handoff.stage).toBe("due");
    expect(mark("cap-own", 1_000_000)).toBeCloseTo(0.3);
    setThreshold("cap-own", 0.5);
    expect(mark("cap-own", 1_000_000)).toBe(0.5);
    reconsider("cap-own");
    expect(handoff.stage).toBe("idle");
    setThreshold("cap-own", 0);
  });
  it("a cap of 0 is the percent alone; a negative cap is ignored", () => {
    setCap(0);
    expect(cap()).toBe(0);
    expect(mark("cap-none", 1_000_000)).toBe(0.7);
    setCap(-1);
    expect(cap()).toBe(0);
    setCap(300_000);
    expect(mark("cap-none", 1_000_000)).toBeCloseTo(0.3);
  });
});

// Backlog 431: an unbound chat is a code chat; its wrap-up closes as
// practices §2 does — commit by path, the backlog index, push only where
// the project says so.
describe("the code chat's close", () => {
  it("commits by path, refreshes the index, and pushes only where the project says", () => {
    expect(WRAP_UP).toContain(CODE_CLOSE);
    expect(CODE_CLOSE).toContain("commit by path");
    expect(CODE_CLOSE).toContain("never `git add -A` or `git add .`, never `git stash`");
    expect(CODE_CLOSE).toContain("backlogctl.py index");
    expect(CODE_CLOSE).toContain("the command the project's CLAUDE.md names");
    expect(CODE_CLOSE).toContain("Push only if the project's instructions say to push.");
    expect(CODE_CLOSE).toContain("no AI attribution");
    expect(WRAP_UP).toContain("mdcheck.py");
    expect(WRAP_UP).toContain("do not trim now");
  });
  it("keeps the order: STATE section, close, start prompt, stop", () => {
    const i = (t: string) => WRAP_UP.indexOf(t);
    expect(i("## STATE AS OF")).toBeLessThan(i(CODE_CLOSE));
    expect(i(CODE_CLOSE)).toBeLessThan(i("<handoff>"));
    expect(i("<handoff>")).toBeLessThan(i("Then stop"));
  });
});

// Item 702: no flicker at the line.
import { UNDER_MARGIN as M702 } from "./handoff.svelte";
// test-change: item 1277 (2026-12-14) — no reading raises the hand-off notice by itself any more
// (`autoNotice`, off in the app); these tests cover the notice's machinery, kept for his own Hand off,
// so they turn the old rule back on for themselves.
import { autoNotice as autoNotice1277 } from "./handoff.svelte";
import { afterEach as afterEach1277, beforeEach as beforeEach1277 } from "vitest";
beforeEach1277(() => {
  autoNotice1277.on = true;
});
afterEach1277(() => {
  autoNotice1277.on = false;
});
describe("702: a shown notice keeps up near the mark", () => {
  it("stays due half a margin under the mark", () => {
    expect(nextStage("due", 0.3 - M702 / 2, 0.3, 0)).toBe("due");
  });
  it("goes when a reading falls past the margin", () => {
    expect(nextStage("due", 0.3 - M702 * 1.5, 0.3, 0)).toBe("idle");
  });
  it("a rewind compares at the mark exactly", () => {
    expect(nextStage("due", 0.299, 0.3, 0, true)).toBe("idle");
  });
});

// Item 760: the wrap-up message made optimal — every piece has a reason, the
// stale September parts are gone, and his September copy gives way once.
describe("item 760: the wrap-up message", () => {
  // His Settings text as read from a copy of the installed app's storage on
  // 2026-11-16 (September's default with his one added sentence).
  const SEPT =
    "This chat's context window is nearly full, so let's hand off to a new chat. Before anything else:\n" +
    "1. Finish or save whatever edit is half-done, so every file is in a coherent state.\n" +
    "2. Write a file named HANDOFF.md at the top of the project folder (overwrite it if one exists) for the chat that continues this one: what we were doing, what is done, what is next, the decisions taken and why, and the files that matter — in your own words, complete enough that a fresh session can carry on without this conversation. Update CLAUDE.md or any other MD files that are outdated or have not been updated with the latest state of things.\n" +
    "3. End your reply with a short start prompt for the new chat — which files to read, in which order, and what to do first — in a fenced code block tagged `start-prompt` (a line of three backticks followed by start-prompt, the prompt, then a line of three backticks).";

  it("covers procedures.md's wrap-up: wait for subagents, MD facts, mdcheck, STATE, close, prompt, stop", () => {
    const i = (t: string) => WRAP_UP.indexOf(t);
    for (const t of ["has not reported yet", "CLAUDE.md", "mdcheck.py", "## STATE AS OF", "<handoff>", "Then stop"]) {
      expect(i(t)).toBeGreaterThan(-1);
    }
    expect(i("has not reported yet")).toBeLessThan(i("CLAUDE.md"));
    expect(i("CLAUDE.md")).toBeLessThan(i("mdcheck.py"));
    expect(i("mdcheck.py")).toBeLessThan(i("## STATE AS OF"));
    expect(WRAP_UP).toContain("AM/PM");
    expect(WRAP_UP).toContain("do not trim or restructure");
    expect(WRAP_UP).toContain("what was measured");
    expect(WRAP_UP).toContain("every question still waiting on me");
    expect(WRAP_UP).toContain("which question to ask me first");
  });

  it("does not fight the addendum: the prompt opens with the Goal line, no own-words or file-list ask", () => {
    expect(WRAP_UP).toContain("after its Goal line");
    expect(WRAP_UP).not.toMatch(/so open it with what to read/);
    expect(WRAP_UP).not.toContain("in your own words");
    expect(WRAP_UP).not.toContain(SECTIONS_MARK);
    const sent = wrapUpWithSections(WRAP_UP, "", true);
    for (const s of SECTIONS) expect(sent).toContain(s);
    expect(sent.split(SECTIONS_MARK)).toHaveLength(2);
  });

  it("knows September's stale parts, and the built-in has none", () => {
    expect(isStaleWrapUp(SEPT)).toBe(true);
    expect(isStaleWrapUp("Write HANDOFF.md (overwrite it if one exists).")).toBe(true);
    expect(isStaleWrapUp("Put it in a fenced code block tagged `start-prompt`.")).toBe(true);
    expect(isStaleWrapUp(WRAP_UP)).toBe(false);
    expect(isStaleWrapUp("Wrap it up, my way.")).toBe(false);
  });

  it("replaces his September copy once, keeping it to offer back", () => {
    const s = parseStored(JSON.stringify({ default: 0.7, message: SEPT }));
    expect(replaceStaleWrapUp(s, 123)).toBe(true);
    expect(s.message).toBeNull();
    expect(s.replaced).toEqual({ text: SEPT, at: 123, restored: false });
    // Round trip through storage, then never again — restored or not.
    const back = parseStored(JSON.stringify(s));
    expect(back.replaced).toEqual({ text: SEPT, at: 123, restored: false });
    back.message = SEPT;
    back.replaced = { text: SEPT, at: 123, restored: true };
    expect(replaceStaleWrapUp(back, 456)).toBe(false);
    expect(back.message).toBe(SEPT);
  });

  it("leaves a text of his own without stale parts, and the built-in, alone", () => {
    const own = parseStored(JSON.stringify({ message: "Wrap it up, my way." }));
    expect(replaceStaleWrapUp(own)).toBe(false);
    expect(own.message).toBe("Wrap it up, my way.");
    const none = parseStored(null);
    expect(replaceStaleWrapUp(none)).toBe(false);
    expect(none.replaced).toBeNull();
    expect(parseStored(JSON.stringify({ replaced: { text: "", at: 1, restored: false } })).replaced).toBeNull();
  });
});
