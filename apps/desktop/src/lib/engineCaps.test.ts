import { describe, expect, it } from "vitest";
import { actCap, companyOf, engineCaps, engineChipWord, engineLabel, isCodex, offReason, type EngineCaps } from "./engineCaps";

// Item 1120, usage pass group B: what a ChatGPT (Codex) chat has in this
// build. One row of the pass per test; the string is the hint he reads.

const KEYS: (keyof EngineCaps)[] = ["rewind", "fork", "editResend", "asides", "compact", "keepWarm", "cacheChip", "handOff", "subagents", "attachments", "council", "home", "phone", "planGauges", "autoResume"];

describe("engineCaps", () => {
  it("Claude Code has everything", () => {
    for (const k of KEYS) expect(engineCaps("claude-code")[k]).toBe(true);
  });
  it("a ChatGPT chat greys every cap, each with one line of words", () => {
    for (const k of KEYS) {
      const why = offReason("codex", k);
      expect(why, k).toBeTruthy();
      expect(why!.includes("\n"), k).toBe(false);
      expect(why!.length, k).toBeLessThan(110);
    }
  });
  it("rewind", () => expect(offReason("codex", "rewind")).toBe("Rewind is not built for ChatGPT chats yet (item 1121)"));
  it("fork", () => expect(offReason("codex", "fork")).toBe("Fork is not built for ChatGPT chats yet (item 1121)"));
  it("editResend", () => expect(offReason("codex", "editResend")).toBe("Edit and Redo are not built for ChatGPT chats yet (item 1121)"));
  it("asides", () => expect(offReason("codex", "asides")).toBe("Asides run on Claude. This chat is on ChatGPT."));
  it("compact", () => expect(offReason("codex", "compact")).toMatch(/^Compact is not built for ChatGPT chats yet/));
  it("keepWarm", () => expect(offReason("codex", "keepWarm")).toBe("Keep-warm is for Claude's prompt cache"));
  it("cacheChip", () => expect(offReason("codex", "cacheChip")).toBe("ChatGPT plan: tokens only, no cache timer or cost"));
  it("handOff", () => expect(offReason("codex", "handOff")).toMatch(/Pick a Claude model to move the chat with a brief\.$/));
  it("subagents", () => expect(offReason("codex", "subagents")).toBe("Subagents run on Claude"));
  it("attachments", () => expect(offReason("codex", "attachments")).toBe("ChatGPT chats take text only in this build"));
  it("council", () => expect(offReason("codex", "council")).toBe("The council runs on Claude. This chat is on ChatGPT."));
  it("home", () => expect(offReason("codex", "home")).toBe("Home runs on Claude"));
  it("phone", () => expect(offReason("codex", "phone")).toBe("This chat is on ChatGPT, which runs on the Mac only. Send from the Mac."));
  it("planGauges", () => expect(offReason("codex", "planGauges")).toBeTruthy());
  it("resume: a restart does not resume a ChatGPT reply by itself", () => expect(offReason("codex", "autoResume")).toMatch(/next message continues its thread/));

  it("the API engine keeps what it had: log edits work, Claude-only things say so in the old words", () => {
    const p = engineCaps("provider");
    expect([p.rewind, p.editResend, p.compact, p.attachments]).toEqual([true, true, true, true]);
    expect(p.asides).toBe("Asides run on the Claude Code engine");
    expect(p.council).toBe("The council runs on the Claude Code engine");
    expect(p.fork).toBe("Helpers fork on the Claude Code engine");
    // An unknown or absent engine reads as the API engine's.
    expect(engineCaps(null)).toBe(p);
    expect(engineCaps("nope")).toBe(p);
  });

  it("engineLabel, engineChipWord, companyOf, isCodex", () => {
    expect([engineLabel("claude-code"), engineLabel("codex"), engineLabel("provider"), engineLabel(null)]).toEqual(["Claude Code", "ChatGPT", "Build", "Build"]);
    expect([engineChipWord("claude-code"), engineChipWord("codex"), engineChipWord("provider")]).toEqual(["subscription", "ChatGPT", null]);
    expect([companyOf("claude-code"), companyOf("codex"), companyOf("provider")]).toEqual(["claude", "chatgpt", "api"]);
    expect([isCodex("codex"), isCodex("claude-code"), isCodex(undefined)]).toEqual([true, false, false]);
  });

  it("the phone's log-rewriting ops each name their cap; the rest none", () => {
    expect(["edit", "remove", "restore", "remove_block", "restore_block", "rewind", "unrewind", "fork", "checkpoint", "compact", "uncompact"].map(actCap)).toEqual([
      "editResend", "rewind", "rewind", "rewind", "rewind", "rewind", "rewind", "fork", "fork", "compact", "compact",
    ]);
    expect(["delete", "undelete", "continue", "kind", "budget"].map(actCap)).toEqual([null, null, null, null, null]);
  });
});
