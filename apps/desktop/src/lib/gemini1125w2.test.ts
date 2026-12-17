// Item 1125 wave 2: the window half of the Gemini engine — caps, the picker group, the Accounts row.
import { describe, expect, it } from "vitest";
import { engineCaps, engineLabel, companyOf, isOtherCli, offReason, GEMINI_COMPACT } from "./engineCaps";
import { geminiEffortRows, geminiEngineCard, geminiGroup, GEMINI_DEFAULT_ROW, GEMINI_NOT_INSTALLED, limitLine, pickKind, claudeRowFrom, connectErrorAction } from "./pickerGroups";
import { geminiRow, GEMINI_INSTALL_FIRST, GEMINI_SIGN_OUT_OFF } from "./settings/accountsPane";
import { readEngine } from "./catalog";
import { readChoice, choiceOf, sameChoice } from "./chatChoice";
import type { GeminiModel, GeminiStatus } from "./types";

const notInstalled: GeminiStatus = { installed: false, binary: null, version: null, signed_in: null, install_hint: "Install the Antigravity CLI (antigravity.google/docs/install)." };
const installed: GeminiStatus = { installed: true, binary: "/opt/bin/agy", version: "1.2.0", signed_in: null, install_hint: "x" };
const models: GeminiModel[] = [
  { id: "gemini-3-pro", display_name: "Gemini 3 Pro", efforts: ["low", "high"], is_default: true },
  { id: "gemini-3-flash", display_name: "Gemini 3 Flash", efforts: ["low", "high"], is_default: false },
];
const base = { engine: "gemini" as const, geminiModel: "", hasMessages: false, inHome: false, busy: false };

describe("engineCaps on a Gemini chat", () => {
  // ~~compaction and the rest are greyed with a line~~ — item 1181: Compact, hand-off and council work too.
  it("rewind, edits, remove-one, asides, attachments, compaction, hand-off and council work; the rest are greyed with a line", () => {
    const c = engineCaps("gemini");
    for (const k of ["rewind", "removeOne", "saveEdit", "editResend", "forkChat", "asides", "attachments", "compact", "handOff", "council"] as const) expect(c[k]).toBe(true);
    expect(c.compact).not.toBe(GEMINI_COMPACT);
    // ~~"subagents"~~ greyed — item 1183: Antigravity's helpers show in the subagents panel.
    for (const k of ["keepWarm", "cacheChip", "home", "rewindFiles", "fork"] as const) expect(typeof c[k]).toBe("string");
    expect(c.subagents).toBe(true);
    expect(offReason("gemini", "rewind")).toBeNull();
    expect(isOtherCli("gemini")).toBe(true);
    expect(engineLabel("gemini")).toBe("Gemini");
    expect(companyOf("gemini")).toBe("gemini");
  });
  it("the engine and the choice are read back from storage", () => {
    expect(readEngine("gemini")).toBe("gemini");
    const c = readChoice({ engine: "gemini", provider: "anthropic", model: "", agentModel: "", geminiModel: "gemini-3-pro" });
    expect(c?.geminiModel).toBe("gemini-3-pro");
    expect(sameChoice(c!, { ...c!, geminiModel: "other" })).toBe(false);
    expect(choiceOf({ engine: "gemini", provider: "p", model: "", agentModel: "", codexModel: "", geminiModel: "m" } as never).geminiModel).toBe("m");
  });
});

describe("the Gemini picker group", () => {
  it("not installed: one row that opens Accounts", () => {
    const rows = geminiGroup({ ...base, status: notInstalled, models: [] });
    expect(rows).toHaveLength(1);
    expect(rows[0].label).toBe(GEMINI_NOT_INSTALLED);
    expect(rows[0].accounts).toBe(true);
  });
  it("no list cached yet: Antigravity's default alone, saying the list comes after the first reply", () => {
    const rows = geminiGroup({ ...base, status: installed, models: [] });
    expect(rows.map((r) => r.label)).toEqual([GEMINI_DEFAULT_ROW]);
    expect(rows[0].model).toBe("");
    expect(rows[0].on).toBe(true);
    expect(rows[0].detail).toMatch(/after the first Gemini reply/);
  });
  it("a cached list: one row per model, the default on; from a Claude chat with messages a pick is a linked chat", () => {
    const rows = geminiGroup({ ...base, status: installed, models });
    expect(rows.map((r) => r.label)).toEqual(["Gemini 3 Pro", "Gemini 3 Flash"]);
    expect(rows[0].on).toBe(true);
    const linked = geminiGroup({ ...base, engine: "claude-code", hasMessages: true, status: installed, models });
    expect(linked.every((r) => r.kind === "linked")).toBe(true);
    expect(pickKind({ from: "gemini", to: "codex", hasMessages: true })).toBe("linked");
    expect(pickKind({ from: "gemini", to: "gemini", hasMessages: true })).toBe("same");
    expect(claudeRowFrom({ engine: "gemini", hasMessages: true, busy: false })?.kind).toBe("linked");
  });
  it("thinking levels come from the list only — none guessed before it", () => {
    expect(geminiEffortRows([], "", "").map((r) => r.id)).toEqual(["default"]);
    expect(geminiEffortRows(models, "", "high").map((r) => [r.id, r.on])).toEqual([["default", false], ["low", false], ["high", true]]);
  });
  it("the rail card is greyed with why; the limit line and the connect card name Gemini", () => {
    expect(geminiEngineCard({ status: notInstalled, engine: "claude-code", hasMessages: false, inHome: false }).disabled).toBe("Install the Antigravity CLI first");
    expect(geminiEngineCard({ status: installed, engine: "claude-code", hasMessages: false, inHome: false }).disabled).toBeNull();
    expect(limitLine({ resets_at: null }, Date.now(), "Gemini")).toBe("Gemini plan limit reached.");
    expect(connectErrorAction("gemini", "not installed")?.settings).toBe("accounts");
  });
});

describe("names before a list is cached (shots finding 1)", () => {
  it("a raw Gemini id reads as a name", async () => {
    const { geminiModelLabel } = await import("./geminiState.svelte");
    expect(geminiModelLabel([], "gemini-3-pro")).toBe("Gemini 3 Pro");
    expect(geminiModelLabel([], "")).toBe("Antigravity's default");
    expect(geminiModelLabel(models, "gemini-3-flash")).toBe("Gemini 3 Flash");
  });
});

describe("the Gemini Accounts row", () => {
  const input = { running: false, working: null, error: null, phase: "idle" as const };
  it("not installed: Sign in greyed with the install-first line, the install hint shown", () => {
    const r = geminiRow({ ...input, read: { at: "read", status: notInstalled } });
    expect(r.state).toBe("Not installed");
    expect(r.actions).toEqual([{ id: "sign-in", label: "Sign in", disabled: true, tip: GEMINI_INSTALL_FIRST }]);
    expect(r.hint).toMatch(/does not install it/);
  });
  // Item 1326 (his bug): after signing in, the row still said "Installed" with a lit Sign in, a grey Sign out
  // and "Finish in the terminal tab". On the old code the first test failed (state "Installed · 1.2.0").
  it("signed in: says Signed in, offers Sign out alone, no terminal hint", () => {
    const r = geminiRow({ ...input, phase: "typed", read: { at: "read", status: { ...installed, signed_in: true, can_sign_out: true } } });
    expect(r.state).toBe("Signed in");
    expect(r.tone).toBe("ok");
    expect(r.actions.map((a) => a.id)).toEqual(["sign-out"]);
    expect(r.actions[0].disabled).toBe(false);
    expect(r.hint ?? "").not.toMatch(/terminal/);
  });
  it("signed in, a CLI with no logout: no dead Sign out button, one line saying how instead", () => {
    const r = geminiRow({ ...input, read: { at: "read", status: { ...installed, signed_in: true, can_sign_out: false } } });
    expect(r.state).toBe("Signed in");
    expect(r.actions).toEqual([]);
    expect(r.hint).toBe(GEMINI_SIGN_OUT_OFF);
  });
  it("signed in while a reply runs: Sign out waits for it", () => {
    const r = geminiRow({ ...input, running: true, read: { at: "read", status: { ...installed, signed_in: true, can_sign_out: true } } });
    expect(r.actions[0].disabled).toBe(true);
    expect(r.hint).toMatch(/reply is running/);
  });
  it("signed out: says Signed out, Sign in opens a terminal running the CLI, no Sign out", () => {
    const r = geminiRow({ ...input, read: { at: "read", status: { ...installed, signed_in: false, can_sign_out: true } } });
    expect(r.state).toBe("Signed out");
    expect(r.tone).toBe("warn");
    expect(r.actions.map((a) => a.id)).toEqual(["sign-in"]);
    expect(r.actions[0]).toMatchObject({ disabled: false });
    expect(r.actions[0].tip).toMatch(/agy/);
    const typed = geminiRow({ ...input, phase: "typed", read: { at: "read", status: { ...installed, signed_in: false } } });
    expect(typed.hint).toMatch(/closes by itself once you are signed in/); // item 1325: the terminal is below the row now
  });
  it("could not tell: says Not checked yet, keeps Sign in, never claims either way", () => {
    const r = geminiRow({ ...input, read: { at: "read", status: installed } });
    expect(r.state).toBe("Not checked yet");
    expect(r.actions.map((a) => a.id)).toEqual(["sign-in"]);
    expect(r.hint).toMatch(/Check again/);
    expect(r.state).not.toMatch(/Signed/);
  });
});
