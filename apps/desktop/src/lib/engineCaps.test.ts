import { describe, expect, it } from "vitest";
import { CODEX_ASIDE_COUNCIL, CODEX_ASK_HELPER, CODEX_FORK, CODEX_HOME, actCap, helperEngine, companyOf, engineCaps, engineChipWord, engineLabel, handsOffOn, isCodex, offReason, type EngineCaps } from "./engineCaps";

// Item 1120, usage pass group B: what a ChatGPT (Codex) chat has in this
// build. One row of the pass per test; the string is the hint he reads.

const KEYS: (keyof EngineCaps)[] = ["rewind", "removeOne", "rewindFiles", "fork", "forkChat", "editResend", "asides", "compact", "keepWarm", "cacheChip", "handOff", "subagents", "askHelper", "attachments", "council", "home", "phone", "planGauges", "autoResume"];
// Item 1121: what a ChatGPT chat runs now (the Codex thread follows Nightloom's log), and what stays greyed.
// Item 1121 wave 2 (c): and the hand-off.
// Item 1121 wave 2 (d): Fork from here and the phone (with the Mac reachable).
// Item 1182: and the plan gauges (the ChatGPT plan's own).
// Item 1183: Codex's own helpers show in the subagents panel.
const ON_1121: (keyof EngineCaps)[] = ["rewind", "editResend", "asides", "compact", "attachments", "handOff", "council", "forkChat", "phone", "planGauges", "subagents"];

describe("engineCaps", () => {
  it("Claude Code has everything", () => {
    for (const k of KEYS) expect(engineCaps("claude-code")[k]).toBe(true);
  });
  it("1121: rewind, edit and redo, asides, compaction and attachments run on a ChatGPT chat", () => {
    for (const k of ON_1121) expect(offReason("codex", k), k).toBeNull();
  });
  it("1121: the rest stay greyed, each with one line of words", () => {
    for (const k of KEYS.filter((x) => !ON_1121.includes(x))) {
      const why = offReason("codex", k);
      expect(why, k).toBeTruthy();
      expect(why!.includes("\n"), k).toBe(false);
      expect(why!.length, k).toBeLessThan(110);
    }
  });
  it("removeOne: a middle cut says Rust's sentence", () =>
    expect(offReason("codex", "removeOne")).toBe("Codex's history can only be cut from its end, so one message in the middle cannot be removed."));
  it("rewindFiles: a rewind restores the conversation only", () => expect(offReason("codex", "rewindFiles")).toBe("Rewind on a ChatGPT chat restores the conversation only, not files"));
  // ~~"Helpers fork for subagents, which run on Claude"~~ — item 1183: helpers run; only the fork point is Claude's.
  it("fork (helpers): 1183 — a fork point is Claude's", () => expect(offReason("codex", "fork")).toBe(CODEX_FORK));
  it("keepWarm", () => expect(offReason("codex", "keepWarm")).toBe("Keep-warm is for Claude's prompt cache"));
  it("cacheChip", () => expect(offReason("codex", "cacheChip")).toBe("ChatGPT plan: tokens only, no cache timer or cost"));
  it("handOff: 1121 wave 2 (c) — a ChatGPT chat hands off; the fill is read on Claude Code and ChatGPT only", () => {
    expect(offReason("codex", "handOff")).toBeNull();
    expect([handsOffOn("claude-code"), handsOffOn("codex"), handsOffOn("provider"), handsOffOn(null)]).toEqual([true, true, false, false]);
  });
  // ~~"Subagents run on Claude"~~ — item 1183.
  it("subagents: 1183 — Codex's own helpers show in the panel; asking one stays Claude's", () => {
    expect(offReason("codex", "subagents")).toBeNull();
    expect(offReason("codex", "askHelper")).toBe(CODEX_ASK_HELPER);
    expect(offReason("gemini", "subagents")).toBeNull();
    expect(offReason("gemini", "askHelper")).toBeTruthy();
    expect(offReason("claude-code", "askHelper")).toBeNull();
    expect([helperEngine("ChatGPT helper"), helperEngine("Gemini helper"), helperEngine("general-purpose"), helperEngine(undefined)]).toEqual(["codex", "gemini", null, null]);
  });
  it("council: 1121 wave 2 (c) — runs on a ChatGPT chat; an aside's council says why it is not built there", () => {
    expect(offReason("codex", "council")).toBeNull();
    expect(CODEX_ASIDE_COUNCIL).toMatch(/from the chat's own box/);
  });
  it("home: 1121 wave 2 (c) — says why (his Claude account's connectors)", () => {
    expect(offReason("codex", "home")).toBe(CODEX_HOME);
    expect(CODEX_HOME).toMatch(/through your Claude account/);
  });
  it("phone: 1121 wave 2 (d) — the phone runs a ChatGPT chat through the Mac (Away's refusal is Rust's)", () => {
    expect(offReason("codex", "phone")).toBeNull();
    expect(offReason("codex", "forkChat")).toBeNull();
  });
  it("planGauges: 1182, the ChatGPT and Gemini plans' own", () => {
    expect(offReason("codex", "planGauges")).toBeNull();
    expect(offReason("gemini", "planGauges")).toBeNull();
  });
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
      "editResend", "removeOne", "removeOne", "removeOne", "removeOne", "rewind", "rewind", "forkChat", "fork", "compact", "compact",
    ]);
    expect(["delete", "undelete", "continue", "kind", "budget"].map(actCap)).toEqual([null, null, null, null, null]);
  });
});
